//! Native Win32 input injection (`SendInput`), low-level hooks (`WH_MOUSE_LL`, `WH_KEYBOARD_LL`),
//! clipboard sync, and dynamic DLL helpers (`shell32`, `dwmapi`).

use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering};

use windows_sys::Win32::Foundation::{HMODULE, HWND, POINT};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

static H_SHELL32: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static H_DWMAPI: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

pub static REMOTE_ACTIVE: AtomicBool = AtomicBool::new(false);
pub static HOOK_THREAD_ID: AtomicIsize = AtomicIsize::new(0);

#[inline]
pub fn to_wide(s: &str) -> Vec<u16> {
    let mut v = Vec::with_capacity(s.len() + 1);
    v.extend(s.encode_utf16());
    v.push(0);
    v
}

#[inline]
unsafe fn cached_load(slot: &AtomicPtr<c_void>, dll: &str) -> HMODULE {
    let cur = slot.load(Ordering::Acquire);
    if !cur.is_null() {
        return cur as HMODULE;
    }
    let w = to_wide(dll);
    let h = unsafe { LoadLibraryW(w.as_ptr()) };
    if !h.is_null() {
        slot.store(h as *mut c_void, Ordering::Release);
    }
    h
}

pub unsafe fn shell_notify_icon(msg: u32, nid: &NOTIFYICONDATAW) -> bool {
    type FnNotify = unsafe extern "system" fn(u32, *const NOTIFYICONDATAW) -> i32;
    let h = unsafe { cached_load(&H_SHELL32, "shell32.dll") };
    if h.is_null() { return false; }
    if let Some(p) = unsafe { GetProcAddress(h, b"Shell_NotifyIconW\0".as_ptr()) } {
        let f: FnNotify = unsafe { transmute(p) };
        return unsafe { f(msg, nid) != 0 };
    }
    false
}

pub unsafe fn apply_dark_chrome(hwnd: HWND, border_colorref: u32) {
    type FnDwm = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;
    let h = unsafe { cached_load(&H_DWMAPI, "dwmapi.dll") };
    if h.is_null() { return; }
    if let Some(p) = unsafe { GetProcAddress(h, b"DwmSetWindowAttribute\0".as_ptr()) } {
        let f: FnDwm = unsafe { transmute(p) };
        let dark: u32 = 1;
        let round: u32 = 2;
        let cap: u32 = 0x001F_140F;
        unsafe {
            let _ = f(hwnd, 20, (&dark as *const u32).cast(), 4);
            let _ = f(hwnd, 33, (&round as *const u32).cast(), 4);
            let _ = f(hwnd, 34, (&border_colorref as *const u32).cast(), 4);
            let _ = f(hwnd, 35, (&cap as *const u32).cast(), 4);
        }
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut pt: POINT = unsafe { zeroed() };
    unsafe { GetCursorPos(&mut pt) };
    (pt.x, pt.y)
}

#[inline]
pub fn inject_mouse_rel(dx: i16, dy: i16) {
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: dx as i32,
                dy: dy as i32,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &inp, size_of::<INPUT>() as i32) };
}

#[inline]
pub fn inject_mouse_btn(btn: u8, down: bool) {
    let flag = match (btn, down) {
        (0, true) => MOUSEEVENTF_LEFTDOWN,
        (0, false) => MOUSEEVENTF_LEFTUP,
        (1, true) => MOUSEEVENTF_RIGHTDOWN,
        (1, false) => MOUSEEVENTF_RIGHTUP,
        (2, true) => MOUSEEVENTF_MIDDLEDOWN,
        (2, false) => MOUSEEVENTF_MIDDLEUP,
        _ => return,
    };
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0, dy: 0, mouseData: 0, dwFlags: flag, time: 0, dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &inp, size_of::<INPUT>() as i32) };
}

#[inline]
pub fn inject_mouse_wheel(delta: i16) {
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0, dy: 0, mouseData: delta as i32 as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &inp, size_of::<INPUT>() as i32) };
}

#[inline]
pub fn inject_key(vk: u16, scan: u16, flags: u8) {
    let mut kf = if scan != 0 { KEYEVENTF_SCANCODE } else { 0 };
    if (flags & 1) != 0 { kf |= KEYEVENTF_KEYUP; }
    if (flags & 2) != 0 { kf |= KEYEVENTF_EXTENDEDKEY; }
    let inp = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: if scan != 0 { 0 } else { vk },
                wScan: scan,
                dwFlags: kf,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &inp, size_of::<INPUT>() as i32) };
}

pub fn set_clipboard_text(text: &str) -> bool {
    let wide = to_wide(text);
    let len = wide.len() * 2;
    unsafe {
        if OpenClipboard(null_mut()) == 0 { return false; }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, len);
        if h.is_null() { CloseClipboard(); return false; }
        let p = GlobalLock(h);
        if p.is_null() { CloseClipboard(); return false; }
        copy_nonoverlapping(wide.as_ptr().cast::<u8>(), p.cast::<u8>(), len);
        GlobalUnlock(h);
        let ok = !SetClipboardData(13, h).is_null();
        CloseClipboard();
        ok
    }
}

pub fn get_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(null_mut()) == 0 { return None; }
        let h = GetClipboardData(13);
        if h.is_null() { CloseClipboard(); return None; }
        let p = GlobalLock(h) as *const u16;
        if p.is_null() { CloseClipboard(); return None; }
        let mut len = 0usize;
        while len < 65_536 && *p.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        GlobalUnlock(h);
        CloseClipboard();
        Some(s)
    }
}

pub fn _unused_guard() {
    let _ = null::<u8>();
}
