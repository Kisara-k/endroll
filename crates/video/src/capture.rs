//! Pictures of the window from Windows Graphics Capture, as OBS Studio and wcap take them: every new
//! one is copied at once on the thread it arrives on, so that Windows never runs out of buffers and
//! the newest is always at hand.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{IInspectable, Interface, Result};

use crate::gpu::Gpu;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 2;

/// The newest picture.
#[derive(Default)]
pub struct Latest {
    pub texture: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
    /// Counts the textures: another number means another texture.
    pub made: u64,
    /// When the first picture came, on the clock of Windows' frames.
    pub first: Option<i64>,
}

// SAFETY: Direct3D 11 objects may move between threads, and `Gpu::open` had their calls protected.
unsafe impl Send for Latest {}

/// The chip, for the thread the pictures come on.
struct Drawing {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// The same device as the frame pool wants it.
    surface: IDirect3DDevice,
}
// SAFETY: as above.
unsafe impl Send for Drawing {}
// SAFETY: as above.
unsafe impl Sync for Drawing {}

#[derive(Default)]
struct Slot {
    latest: Mutex<Latest>,
    arrived: Condvar,
    closed: AtomicBool,
}

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Latest> {
        self.latest.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct Capture {
    slot: Arc<Slot>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    item: GraphicsCaptureItem,
}

impl Capture {
    pub fn start(gpu: &Gpu, hwnd: isize, fps: u32, cursor: bool) -> Result<Self> {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: a stale window handle makes the call fail.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(HWND(hwnd as _))? };
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        // SAFETY: a live device.
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let pool =
            Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, item.Size()?)?;
        let session = pool.CreateCaptureSession(&item)?;
        // Each of these came with some release of Windows; without it the default is good enough.
        let _ = session.SetIsCursorCaptureEnabled(cursor);
        // No yellow frame around the window. Some releases refuse and do it all the same.
        let _ = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
            .and_then(|asked| asked.join());
        let _ = session.SetIsBorderRequired(false);
        // Half a frame: the whole one would miss every other picture (windows-capture issue 190).
        let _ = session.SetMinUpdateInterval(TimeSpan {
            Duration: 5_000_000 / i64::from(fps),
        });
        // Its menus and dialogs, from Windows 11 24H2 on.
        let _ = session.SetIncludeSecondaryWindows(true);

        let slot = Arc::new(Slot::default());
        pool.FrameArrived(&TypedEventHandler::<_, IInspectable>::new({
            let slot = slot.clone();
            let drawing = Drawing {
                device: gpu.device.clone(),
                context: gpu.context.clone(),
                surface: device,
            };
            let size = Mutex::new(item.Size()?);
            move |pool: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                let Some(pool) = pool.as_ref() else {
                    return Ok(());
                };
                let frame = pool.TryGetNextFrame()?;
                let now = frame.ContentSize()?;
                take(&frame, &slot, &drawing)?;
                frame.Close()?;
                let mut size = size.lock().unwrap_or_else(|e| e.into_inner());
                if now != *size && now.Width > 0 && now.Height > 0 {
                    *size = now;
                    pool.Recreate(&drawing.surface, FORMAT, BUFFERS, now)?;
                }
                Ok(())
            }
        }))?;
        item.Closed(&TypedEventHandler::<_, IInspectable>::new({
            let slot = slot.clone();
            move |_, _| {
                slot.closed.store(true, Ordering::Relaxed);
                slot.arrived.notify_all();
                Ok(())
            }
        }))?;
        session.StartCapture()?;
        Ok(Self {
            slot,
            pool,
            session,
            item,
        })
    }

    /// The first picture: its size, and its time.
    pub fn first(&self, patience: Duration) -> Option<((u32, u32), i64)> {
        let (latest, _) = self
            .slot
            .arrived
            .wait_timeout_while(self.slot.lock(), patience, |l| {
                l.first.is_none() && !self.slot.closed.load(Ordering::Relaxed)
            })
            .unwrap_or_else(|e| e.into_inner());
        latest.first.map(|t| (latest.size, t))
    }

    /// Held while its texture is read, so that no newer picture is written into it meanwhile.
    pub fn latest(&self) -> MutexGuard<'_, Latest> {
        self.slot.lock()
    }

    pub fn closed(&self) -> bool {
        self.slot.closed.load(Ordering::Relaxed)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        let _ = &self.item;
    }
}

fn take(frame: &Direct3D11CaptureFrame, slot: &Slot, drawing: &Drawing) -> Result<()> {
    let content = frame.ContentSize()?;
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    // SAFETY: complete descriptions, valid out-pointers, a box inside both textures.
    unsafe {
        let source: ID3D11Texture2D = access.GetInterface()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        source.GetDesc(&mut desc);
        // After a change of size the picture and its texture differ for a moment.
        let size = (
            desc.Width.min(content.Width.max(0) as u32),
            desc.Height.min(content.Height.max(0) as u32),
        );
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        let mut latest = slot.lock();
        if latest.texture.is_none() || latest.size != size {
            let mut texture = None;
            drawing.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: size.0,
                    Height: size.1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
            latest.texture = texture;
            latest.size = size;
            latest.made += 1;
        }
        drawing.context.CopySubresourceRegion(
            latest.texture.as_ref().expect("made above"),
            0,
            0,
            0,
            0,
            &source,
            0,
            Some(&D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: size.0,
                bottom: size.1,
                back: 1,
            }),
        );
        if latest.first.is_none() {
            latest.first = Some(frame.SystemRelativeTime()?.Duration);
            slot.arrived.notify_all();
        }
    }
    Ok(())
}
