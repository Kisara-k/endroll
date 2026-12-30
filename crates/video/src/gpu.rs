//! The graphics chip: which one, and turning the window's picture into what encoders take (NV12, BT.709).
//! The conversion follows displayrecorder's `VideoProcessor` (see NOTICE.md), with the colours set
//! right and a window that may change its size.

use std::collections::HashMap;

use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

use crate::size;

pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub luid: windows::Win32::Foundation::LUID,
    pub name: String,
}

/// Real graphics chips, in the order of Windows: the one that draws the desktop first.
pub fn all() -> Vec<IDXGIAdapter1> {
    let mut found = Vec::new();
    // SAFETY: plain queries of the factory.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return found;
        };
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            if adapter
                .GetDesc1()
                .is_ok_and(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            {
                found.push(adapter);
            }
        }
    }
    found
}

impl Gpu {
    pub fn open(adapter: &IDXGIAdapter1) -> Result<Self> {
        // SAFETY: valid out-pointers; the device outlives nothing it should not.
        unsafe {
            let desc = adapter.GetDesc1()?;
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let (device, context) = (device.unwrap(), context.unwrap());
            // Frames arrive on a thread of Windows, the encoder has threads of its own.
            let _ = context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let end = desc.Description.iter().position(|c| *c == 0).unwrap_or(128);
            Ok(Self {
                device,
                context,
                luid: desc.AdapterLuid,
                name: String::from_utf16_lossy(&desc.Description[..end])
                    .trim()
                    .into(),
            })
        }
    }
}

/// `D3D11_VIDEO_PROCESSOR_COLOR_SPACE`: usage "video processing" (bit 0), RGB range full (bit 1
/// clear), matrix BT.709 (bit 2), nominal range from bit 4 (1 is 16 to 235, 2 is 0 to 255).
const STUDIO_709: u32 = 1 | 1 << 2 | 1 << 4;
const FULL_RGB: u32 = 1 | 1 << 2 | 2 << 4;

/// Converts pictures of one size into frames of the video.
struct Lane {
    from: (u32, u32),
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
    outputs: HashMap<(usize, u32), ID3D11VideoProcessorOutputView>,
}

pub struct Converter {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    to: (u32, u32),
    fps: u32,
    lane: Option<Lane>,
}

impl Converter {
    pub fn new(gpu: &Gpu, to: (u32, u32), fps: u32) -> Result<Self> {
        Ok(Self {
            device: gpu.device.cast()?,
            context: gpu.context.cast()?,
            to,
            fps,
            lane: None,
        })
    }

    /// The source texture changed: its views are made again at the next frame.
    pub fn forget(&mut self) {
        self.lane = None;
    }

    fn open(&self, source: &ID3D11Texture2D, from: (u32, u32)) -> Result<Lane> {
        let rate = DXGI_RATIONAL {
            Numerator: self.fps,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: self.to.0,
            OutputHeight: self.to.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };
        let rect = |r: [i32; 4]| RECT {
            left: r[0],
            top: r[1],
            right: r[2],
            bottom: r[3],
        };
        let taken = size::cut(self.to, from);
        // SAFETY: descriptions are complete; out-pointers are valid.
        unsafe {
            let enumerator = self.device.CreateVideoProcessorEnumerator(&content)?;
            let processor = self.device.CreateVideoProcessor(&enumerator, 0)?;
            let c = &self.context;
            c.VideoProcessorSetStreamColorSpace(
                &processor,
                0,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: FULL_RGB,
                },
            );
            c.VideoProcessorSetOutputColorSpace(
                &processor,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: STUDIO_709,
                },
            );
            // Drivers may "improve" films by themselves; a recording shows what was there.
            c.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            c.VideoProcessorSetStreamSourceRect(
                &processor,
                0,
                true,
                Some(&rect([0, 0, taken.0 as i32, taken.1 as i32])),
            );
            c.VideoProcessorSetStreamDestRect(
                &processor,
                0,
                true,
                Some(&rect(size::place(self.to, taken))),
            );
            let mut input = None;
            self.device.CreateVideoProcessorInputView(
                source,
                &enumerator,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut input),
            )?;
            Ok(Lane {
                from,
                enumerator,
                processor,
                input: input.unwrap(),
                outputs: HashMap::new(),
            })
        }
    }

    pub fn convert(
        &mut self,
        source: &ID3D11Texture2D,
        from: (u32, u32),
        target: &ID3D11Texture2D,
        slice: u32,
    ) -> Result<()> {
        if self.lane.as_ref().is_none_or(|l| l.from != from) {
            self.lane = Some(self.open(source, from)?);
        }
        let lane = self.lane.as_mut().expect("just made");
        let key = (target.as_raw() as usize, slice);
        // SAFETY: as above; the stream structure borrows the view only for the call.
        unsafe {
            if !lane.outputs.contains_key(&key) {
                let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2DArray: D3D11_TEX2D_ARRAY_VPOV {
                            MipSlice: 0,
                            FirstArraySlice: slice,
                            ArraySize: 1,
                        },
                    },
                };
                let single = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                let mut texture = D3D11_TEXTURE2D_DESC::default();
                target.GetDesc(&mut texture);
                let mut view = None;
                self.device.CreateVideoProcessorOutputView(
                    target,
                    &lane.enumerator,
                    if texture.ArraySize > 1 {
                        &desc
                    } else {
                        &single
                    },
                    Some(&mut view),
                )?;
                lane.outputs.insert(key, view.unwrap());
            }
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(lane.input.clone())),
                ..Default::default()
            };
            let done = self.context.VideoProcessorBlt(
                &lane.processor,
                &lane.outputs[&key],
                0,
                std::slice::from_ref(&stream),
            );
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            done
        }
    }
}
