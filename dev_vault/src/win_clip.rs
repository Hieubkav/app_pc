//! Dynamic DLL loaders + Win32 Clipboard + Single-Instance Mutex (0 static shell32/dwmapi/advapi32/sqlite).

use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HMODULE, HWND, SYSTEMTIME,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(lp_attr: *const c_void, b_owner: i32, lp_name: *const u16) -> HANDLE;
}

pub const WINDOW_CLASS: &str = "DevVaultBareMetalV2";
pub const WINDOW_TITLE: &str = "DevVault — Prompt & Command Manager";
pub const WM_APP_WAKE: u32 = WM_APP + 2;

static H_SHELL32: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static H_DWMAPI: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[inline]
pub fn to_wide(s: &str) -> Vec<u16> {
    let mut v = Vec::with_capacity(s.len() + 1);
    v.extend(s.encode_utf16());
    v.push(0);
    v
}

#[inline]
pub fn to_wide_buf(s: &str, out: &mut Vec<u16>) {
    out.clear();
    out.extend(s.encode_utf16());
    out.push(0);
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

pub fn local_timestamp() -> String {
    let mut st: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

pub fn local_unix_like_id() -> u64 {
    let mut st: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut st) };
    let v = ((st.wYear as u64) << 40)
        | ((st.wMonth as u64) << 36)
        | ((st.wDay as u64) << 31)
        | ((st.wHour as u64) << 26)
        | ((st.wMinute as u64) << 20)
        | ((st.wSecond as u64) << 14)
        | (st.wMilliseconds as u64);
    v
}

pub fn copy_text_to_clipboard(text: &str) -> bool {
    let wide = to_wide(text);
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(hmem);
        if dst.is_null() {
            CloseClipboard();
            return false;
        }
        copy_nonoverlapping(wide.as_ptr().cast::<u8>(), dst.cast::<u8>(), byte_len);
        GlobalUnlock(hmem);
        let ok = !SetClipboardData(13, hmem).is_null(); // CF_UNICODETEXT = 13
        CloseClipboard();
        ok
    }
}

pub fn check_single_instance() -> Option<HANDLE> {
    unsafe {
        let name = to_wide("Local\\DevVaultSingleInstanceMutex_v2");
        let h = CreateMutexW(null(), 0, name.as_ptr());
        if h.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            let cls = to_wide(WINDOW_CLASS);
            let hwnd = FindWindowW(cls.as_ptr(), null());
            if !hwnd.is_null() {
                let _ = PostMessageW(hwnd, WM_APP_WAKE, 0, 0);
            }
            return None;
        }
        Some(h)
    }
}

pub unsafe fn shell_notify_icon(msg: u32, nid: &NOTIFYICONDATAW) -> bool {
    type FnNotify = unsafe extern "system" fn(u32, *const NOTIFYICONDATAW) -> i32;
    let h = unsafe { cached_load(&H_SHELL32, "shell32.dll") };
    if h.is_null() {
        return false;
    }
    if let Some(p) = unsafe { GetProcAddress(h, b"Shell_NotifyIconW\0".as_ptr()) } {
        let f: FnNotify = unsafe { transmute(p) };
        return unsafe { f(msg, nid) != 0 };
    }
    false
}

pub unsafe fn apply_dark_window_chrome(hwnd: HWND, border_colorref: u32) {
    type FnDwmSetAttr = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;
    let h = unsafe { cached_load(&H_DWMAPI, "dwmapi.dll") };
    if h.is_null() {
        return;
    }
    let Some(p) = (unsafe { GetProcAddress(h, b"DwmSetWindowAttribute\0".as_ptr()) }) else {
        return;
    };
    let f: FnDwmSetAttr = unsafe { transmute(p) };
    let dark: u32 = 1;
    let round: u32 = 2;
    let caption: u32 = 0x001F_140F; // BGR #0F141F
    unsafe {
        let _ = f(hwnd, 20, (&dark as *const u32).cast(), size_of::<u32>() as u32);
        let _ = f(hwnd, 33, (&round as *const u32).cast(), size_of::<u32>() as u32);
        let _ = f(hwnd, 34, (&border_colorref as *const u32).cast(), size_of::<u32>() as u32);
        let _ = f(hwnd, 35, (&caption as *const u32).cast(), size_of::<u32>() as u32);
    }
}
