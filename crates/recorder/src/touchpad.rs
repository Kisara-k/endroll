//! Precision Touchpad gestures through Raw Input.
//!
//! Taps arrive as ordinary clicks in the mouse hook, and in many applications two-finger
//! scrolling arrives there as wheel events. Applications that take touchpad input directly
//! (pointer input, DirectManipulation) may get no wheel event at all, so this thread also
//! reads the touchpad's HID reports: two or more contacts that move count as scrolling.
//! One-finger movement is pointer movement and is ignored.
//!
//! Runs on its own thread with a message-only window, so HID parsing can never delay the
//! low-level hooks.

use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering};

use aa_core::Event;
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidP_GetCaps, HidP_GetUsageValue,
    HidP_GetUsages, HidP_GetValueCaps, HidP_Input,
};
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_INPUT, RIDEV_INPUTSINK, RIDI_PREPARSEDDATA, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, WM_CLOSE, WM_DESTROY, WM_INPUT, WNDCLASSW,
};

use crate::log::log;
use crate::shared::{Msg, Shared, bump};
use crate::win::wide;

const PAGE_GENERIC: u16 = 0x01;
const PAGE_DIGITIZER: u16 = 0x0D;
const USAGE_TOUCHPAD: u16 = 0x05;
const USAGE_X: u16 = 0x30;
const USAGE_Y: u16 = 0x31;
const USAGE_TIP_SWITCH: u16 = 0x42;
const USAGE_CONTACT_ID: u16 = 0x51;
/// A contact not reported for this long is gone.
const CONTACT_TIMEOUT_MS: u64 = 150;
/// Combined finger travel, as a fraction of the pad width, that counts as scrolling.
const MOVE_FRACTION: i64 = 40;
/// Scroll events are sent at most this often; the scheduler throttles captures anyway.
const EMIT_INTERVAL_MS: u64 = 50;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// Parsed description of one touchpad device.
struct Device {
    /// Preparsed HID data; u64 storage keeps it aligned.
    preparsed: Vec<u64>,
    /// Link collections that describe one finger each.
    fingers: Vec<u16>,
    threshold: i64,
}

#[derive(Clone, Copy)]
struct Contact {
    x: i64,
    y: i64,
    /// Position when the current gesture step started.
    anchor_x: i64,
    anchor_y: i64,
    seen: u64,
}

#[derive(Default)]
struct State {
    devices: HashMap<isize, Option<Device>>,
    contacts: HashMap<u32, Contact>,
    last_emit: u64,
    buffer: Vec<u64>,
}

thread_local! {
    static STATE: std::cell::RefCell<State> = std::cell::RefCell::new(State::default());
}

fn load_device(handle: HANDLE) -> Option<Device> {
    // SAFETY: sizes are queried first; buffers are sized as reported.
    unsafe {
        let mut size = 0u32;
        GetRawInputDeviceInfoW(handle, RIDI_PREPARSEDDATA, null_mut(), &mut size);
        if size == 0 {
            return None;
        }
        let mut preparsed = vec![0u64; (size as usize).div_ceil(8)];
        if GetRawInputDeviceInfoW(
            handle,
            RIDI_PREPARSEDDATA,
            preparsed.as_mut_ptr().cast(),
            &mut size,
        ) as i32
            <= 0
        {
            return None;
        }
        let pp = preparsed.as_ptr() as isize;
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        if HidP_GetCaps(pp, &mut caps) != HIDP_STATUS_SUCCESS {
            return None;
        }
        let mut count = caps.NumberInputValueCaps;
        let mut values: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); count as usize];
        if count == 0
            || HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut count, pp)
                != HIDP_STATUS_SUCCESS
        {
            return None;
        }
        let mut fingers = Vec::new();
        let mut x_max = 0i64;
        for v in &values[..count as usize] {
            if v.IsRange != 0 {
                continue;
            }
            let usage = v.Anonymous.NotRange.Usage;
            if v.UsagePage == PAGE_DIGITIZER && usage == USAGE_CONTACT_ID {
                fingers.push(v.LinkCollection);
            } else if v.UsagePage == PAGE_GENERIC && usage == USAGE_X {
                x_max = x_max.max(v.LogicalMax as i64);
            }
        }
        if fingers.is_empty() {
            return None;
        }
        fingers.sort_unstable();
        fingers.dedup();
        Some(Device {
            preparsed,
            fingers,
            threshold: (x_max / MOVE_FRACTION).max(8),
        })
    }
}

/// Update the contact table from one HID report. Returns true when two or more fingers moved.
fn process_report(
    device: &Device,
    contacts: &mut HashMap<u32, Contact>,
    report: &[u8],
    now: u64,
) -> bool {
    let pp = device.preparsed.as_ptr() as isize;
    let value = |page: u16, link: u16, usage: u16| -> Option<i64> {
        let mut v = 0u32;
        // SAFETY: report and preparsed data belong to the same device and are valid slices.
        let status = unsafe {
            HidP_GetUsageValue(
                HidP_Input,
                page,
                link,
                usage,
                &mut v,
                pp,
                report.as_ptr() as *mut _,
                report.len() as u32,
            )
        };
        (status == HIDP_STATUS_SUCCESS).then_some(v as i64)
    };
    for &link in &device.fingers {
        let (Some(id), Some(x), Some(y)) = (
            value(PAGE_DIGITIZER, link, USAGE_CONTACT_ID),
            value(PAGE_GENERIC, link, USAGE_X),
            value(PAGE_GENERIC, link, USAGE_Y),
        ) else {
            continue;
        };
        let mut usages = [0u16; 8];
        let mut len = usages.len() as u32;
        // SAFETY: as above; `len` is the capacity of `usages`.
        let status = unsafe {
            HidP_GetUsages(
                HidP_Input,
                PAGE_DIGITIZER,
                link,
                usages.as_mut_ptr(),
                &mut len,
                pp,
                report.as_ptr() as *mut _,
                report.len() as u32,
            )
        };
        let tip =
            status == HIDP_STATUS_SUCCESS && usages[..len as usize].contains(&USAGE_TIP_SWITCH);
        let id = id as u32;
        if tip {
            contacts
                .entry(id)
                .and_modify(|c| {
                    c.x = x;
                    c.y = y;
                    c.seen = now;
                })
                .or_insert(Contact {
                    x,
                    y,
                    anchor_x: x,
                    anchor_y: y,
                    seen: now,
                });
        } else {
            contacts.remove(&id);
        }
    }
    contacts.retain(|_, c| now.saturating_sub(c.seen) <= CONTACT_TIMEOUT_MS);
    if contacts.len() < 2 {
        // A new finger starts a new gesture.
        for c in contacts.values_mut() {
            c.anchor_x = c.x;
            c.anchor_y = c.y;
        }
        return false;
    }
    let travel: i64 = contacts
        .values()
        .map(|c| (c.x - c.anchor_x).abs() + (c.y - c.anchor_y).abs())
        .sum();
    if travel < device.threshold {
        return false;
    }
    for c in contacts.values_mut() {
        c.anchor_x = c.x;
        c.anchor_y = c.y;
    }
    true
}

fn on_input(handle: HRAWINPUT) {
    let Some(shared) = SHARED.get() else { return };
    STATE.with_borrow_mut(|state| {
        let State {
            devices,
            contacts,
            last_emit,
            buffer,
        } = state;
        // SAFETY: the buffer is grown to the size the API reports, and is u64-aligned as
        // RAWINPUT requires; HID payload bounds are checked before slicing.
        unsafe {
            let header = size_of::<RAWINPUTHEADER>() as u32;
            let mut size = 0u32;
            GetRawInputData(handle, RID_INPUT, null_mut(), &mut size, header);
            if size == 0 || size > 64 * 1024 {
                return;
            }
            buffer.resize((size as usize).div_ceil(8), 0);
            let read = GetRawInputData(
                handle,
                RID_INPUT,
                buffer.as_mut_ptr().cast(),
                &mut size,
                header,
            );
            if read != size {
                return;
            }
            let raw = &*(buffer.as_ptr() as *const RAWINPUT);
            if raw.header.dwType != RIM_TYPEHID {
                return;
            }
            bump(&shared.counters.touchpad_reports);
            let hid = &raw.data.hid;
            let (report_size, count) = (hid.dwSizeHid as usize, hid.dwCount as usize);
            let data_offset = (hid.bRawData.as_ptr() as usize) - (buffer.as_ptr() as usize);
            if report_size == 0 || data_offset + report_size * count > size as usize {
                return;
            }
            let device = devices
                .entry(raw.header.hDevice as isize)
                .or_insert_with(|| load_device(raw.header.hDevice));
            let Some(device) = device else { return };
            let data = std::slice::from_raw_parts(hid.bRawData.as_ptr(), report_size * count);
            let now = GetTickCount64();
            let mut moved = false;
            for report in data.chunks_exact(report_size) {
                moved |= process_report(device, contacts, report, now);
            }
            if moved && now.saturating_sub(*last_emit) >= EMIT_INTERVAL_MS {
                *last_emit = now;
                bump(&shared.counters.touchpad_scrolls);
                shared.send(Msg::Input(Event::Scroll));
            }
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            on_input(lparam as HRAWINPUT);
            // SAFETY: default processing releases the raw input data.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            // SAFETY: destroying our own window.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: forwarding unchanged arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Ask the touchpad thread to end.
pub fn request_stop() {
    let hwnd = WINDOW.load(Ordering::Relaxed);
    if hwnd != 0 {
        // SAFETY: posting to a window handle; a stale handle is rejected by Windows.
        unsafe {
            PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }
}

/// Body of the touchpad thread.
pub fn run(shared: Arc<Shared>) {
    let _ = SHARED.set(shared);
    // SAFETY: standard window class, message-only window and message loop.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("ActivityArchiveTouchpad");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            log("touchpad: could not create the input window");
            return;
        }
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        let device = RAWINPUTDEVICE {
            usUsagePage: PAGE_DIGITIZER,
            usUsage: USAGE_TOUCHPAD,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        if RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            log("touchpad: Raw Input registration failed; relying on wheel events only");
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}
