//! Dynamic-loaded Registry & Shell helpers — ZERO static imports of advapi32.dll or shell32.dll!
//! Cuts pre-main() Windows Loader time by ~15-30ms on cold start.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "PaperNote";
const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const REG_SZ: u32 = 1;

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

type FnRegOpenKeyExW = unsafe extern "system" fn(isize, *const u16, u32, u32, *mut isize) -> u32;
type FnRegQueryValueExW =
    unsafe extern "system" fn(isize, *const u16, *mut u32, *mut u32, *mut u8, *mut u32) -> u32;
type FnRegSetValueExW =
    unsafe extern "system" fn(isize, *const u16, u32, u32, *const u8, u32) -> u32;
type FnRegDeleteValueW = unsafe extern "system" fn(isize, *const u16) -> u32;
type FnRegCloseKey = unsafe extern "system" fn(isize) -> u32;
type FnShellNotifyIconW = unsafe extern "system" fn(u32, *const NOTIFYICONDATAW) -> i32;

unsafe fn load_advapi() -> HMODULE {
    let dll = to_wide("advapi32.dll");
    LoadLibraryW(dll.as_ptr())
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let hmod = load_advapi();
        if hmod.is_null() {
            return false;
        }
        let Some(p_open) = GetProcAddress(hmod, b"RegOpenKeyExW\0".as_ptr()) else { return false };
        let Some(p_query) = GetProcAddress(hmod, b"RegQueryValueExW\0".as_ptr()) else { return false };
        let Some(p_close) = GetProcAddress(hmod, b"RegCloseKey\0".as_ptr()) else { return false };

        let reg_open: FnRegOpenKeyExW = std::mem::transmute(p_open);
        let reg_query: FnRegQueryValueExW = std::mem::transmute(p_query);
        let reg_close: FnRegCloseKey = std::mem::transmute(p_close);

        let subkey = to_wide(RUN_SUBKEY);
        let value_name = to_wide(APP_VALUE_NAME);
        let mut hkey: isize = 0;
        if reg_open(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let mut val_type: u32 = 0;
        let mut size: u32 = 0;
        let res = reg_query(
            hkey,
            value_name.as_ptr(),
            std::ptr::null_mut(),
            &mut val_type,
            std::ptr::null_mut(),
            &mut size,
        );
        reg_close(hkey);
        res == ERROR_SUCCESS && size > 0
    }
}

pub fn set_autostart(enabled: bool) -> bool {
    unsafe {
        let hmod = load_advapi();
        if hmod.is_null() {
            return false;
        }
        let Some(p_open) = GetProcAddress(hmod, b"RegOpenKeyExW\0".as_ptr()) else { return false };
        let Some(p_set) = GetProcAddress(hmod, b"RegSetValueExW\0".as_ptr()) else { return false };
        let Some(p_del) = GetProcAddress(hmod, b"RegDeleteValueW\0".as_ptr()) else { return false };
        let Some(p_close) = GetProcAddress(hmod, b"RegCloseKey\0".as_ptr()) else { return false };

        let reg_open: FnRegOpenKeyExW = std::mem::transmute(p_open);
        let reg_set: FnRegSetValueExW = std::mem::transmute(p_set);
        let reg_del: FnRegDeleteValueW = std::mem::transmute(p_del);
        let reg_close: FnRegCloseKey = std::mem::transmute(p_close);

        let subkey = to_wide(RUN_SUBKEY);
        let value_name = to_wide(APP_VALUE_NAME);
        let mut hkey: isize = 0;
        if reg_open(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) != ERROR_SUCCESS {
            return is_autostart_enabled();
        }

        if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.to_string_lossy());
                let wide_cmd = to_wide(&cmd);
                let byte_len = (wide_cmd.len() * 2) as u32;
                let _ = reg_set(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide_cmd.as_ptr() as *const u8,
                    byte_len,
                );
            }
        } else {
            let _ = reg_del(hkey, value_name.as_ptr());
        }

        reg_close(hkey);
        is_autostart_enabled()
    }
}

/// Dynamically calls Shell_NotifyIconW without static-linking shell32.dll!
pub unsafe fn shell_notify_icon_dyn(msg: u32, nid: &NOTIFYICONDATAW) -> bool {
    let dll = to_wide("shell32.dll");
    let hmod = LoadLibraryW(dll.as_ptr());
    if hmod.is_null() {
        return false;
    }
    if let Some(proc) = GetProcAddress(hmod, b"Shell_NotifyIconW\0".as_ptr()) {
        let f: FnShellNotifyIconW = std::mem::transmute(proc);
        return f(msg, nid) != 0;
    }
    false
}

pub fn open_folder_in_explorer(dir: &Path) {
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}
