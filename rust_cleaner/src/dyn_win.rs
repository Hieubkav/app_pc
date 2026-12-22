//! Dynamic DLL loader & zero-dep Win32 helpers.
//! Eliminates shell32.dll, advapi32.dll, dwmapi.dll, comdlg32.dll, dnsapi.dll, nvml.dll
//! from the PE Static Import Table for ultra-fast cold start.

use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use windows_sys::Win32::Foundation::{
    ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HANDLE, HMODULE, HWND, LUID, SYSTEMTIME,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;

static H_SHELL32: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static H_ADVAPI32: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static H_DWMAPI: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static H_NTDLL: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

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
unsafe fn cached_module(slot: &AtomicPtr<c_void>, dll_wide: &[u16], load_if_missing: bool) -> HMODULE {
    let cur = slot.load(Ordering::Acquire);
    if !cur.is_null() {
        return cur as HMODULE;
    }
    let h = if load_if_missing {
        unsafe { LoadLibraryW(dll_wide.as_ptr()) }
    } else {
        unsafe { GetModuleHandleW(dll_wide.as_ptr()) }
    };
    if !h.is_null() {
        slot.store(h as *mut c_void, Ordering::Release);
    }
    h
}

pub unsafe fn ntdll() -> HMODULE {
    const NTDLL_W: [u16; 10] = [b'n' as u16, b't' as u16, b'd' as u16, b'l' as u16, b'l' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0];
    unsafe { cached_module(&H_NTDLL, &NTDLL_W, false) }
}

pub unsafe fn advapi32() -> HMODULE {
    const ADV_W: [u16; 13] = [
        b'a' as u16, b'd' as u16, b'v' as u16, b'a' as u16, b'p' as u16, b'i' as u16,
        b'3' as u16, b'2' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    unsafe { cached_module(&H_ADVAPI32, &ADV_W, true) }
}

pub unsafe fn shell32() -> HMODULE {
    const SH_W: [u16; 12] = [
        b's' as u16, b'h' as u16, b'e' as u16, b'l' as u16, b'l' as u16, b'3' as u16,
        b'2' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    unsafe { cached_module(&H_SHELL32, &SH_W, true) }
}

pub unsafe fn dwmapi() -> HMODULE {
    const DWM_W: [u16; 11] = [
        b'd' as u16, b'w' as u16, b'm' as u16, b'a' as u16, b'p' as u16, b'i' as u16,
        b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    unsafe { cached_module(&H_DWMAPI, &DWM_W, true) }
}

// ---------- Local time formatting without chrono ----------

pub fn local_timestamp() -> String {
    let mut st: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

// ---------- Dynamic Shell32 ----------

pub unsafe fn shell_notify_icon(msg: u32, nid: &NOTIFYICONDATAW) -> bool {
    type FnNotify = unsafe extern "system" fn(u32, *const NOTIFYICONDATAW) -> i32;
    let h = unsafe { shell32() };
    if h.is_null() {
        return false;
    }
    if let Some(p) = unsafe { GetProcAddress(h, b"Shell_NotifyIconW\0".as_ptr()) } {
        let f: FnNotify = unsafe { transmute(p) };
        return unsafe { f(msg, nid) != 0 };
    }
    false
}

pub unsafe fn shell_execute_runas(file: &str, params: &str) -> bool {
    type FnShellExec = unsafe extern "system" fn(
        HWND,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        i32,
    ) -> isize;
    let h = unsafe { shell32() };
    if h.is_null() {
        return false;
    }
    let Some(p) = (unsafe { GetProcAddress(h, b"ShellExecuteW\0".as_ptr()) }) else {
        return false;
    };
    let f: FnShellExec = unsafe { transmute(p) };
    let verb = to_wide("runas");
    let file_w = to_wide(file);
    let params_w = to_wide(params);
    let p_ptr = if params.is_empty() { null() } else { params_w.as_ptr() };
    unsafe { f(null_mut(), verb.as_ptr(), file_w.as_ptr(), p_ptr, null(), 1) > 32 }
}

// ---------- Dynamic DWM (Win11 dark titlebar + rounded chrome) ----------

pub unsafe fn apply_dark_window_chrome(hwnd: HWND, border_colorref: u32) {
    type FnDwmSetAttr = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;
    let h = unsafe { dwmapi() };
    if h.is_null() {
        return;
    }
    let Some(p) = (unsafe { GetProcAddress(h, b"DwmSetWindowAttribute\0".as_ptr()) }) else {
        return;
    };
    let f: FnDwmSetAttr = unsafe { transmute(p) };
    let dark: u32 = 1;
    // DWMWA_USE_IMMERSIVE_DARK_MODE = 20
    unsafe {
        let _ = f(hwnd, 20, (&dark as *const u32).cast(), size_of::<u32>() as u32);
        // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2
        let round: u32 = 2;
        let _ = f(hwnd, 33, (&round as *const u32).cast(), size_of::<u32>() as u32);
        // DWMWA_BORDER_COLOR = 34
        let _ = f(
            hwnd,
            34,
            (&border_colorref as *const u32).cast(),
            size_of::<u32>() as u32,
        );
        // DWMWA_CAPTION_COLOR = 35 (#0F141F -> BGR 0x001F140F)
        let caption: u32 = 0x001F_140F;
        let _ = f(hwnd, 35, (&caption as *const u32).cast(), size_of::<u32>() as u32);
    }
}

// ---------- Dynamic Advapi32 (Security tokens + Registry) ----------

#[repr(C)]
struct LuidAndAttributes {
    luid: LUID,
    attributes: u32,
}

#[repr(C)]
struct TokenPrivileges {
    privilege_count: u32,
    privileges: [LuidAndAttributes; 1],
}

#[repr(C)]
struct TokenElevation {
    token_is_elevated: u32,
}

pub unsafe fn is_process_elevated(proc_handle: HANDLE) -> bool {
    type FnOpenToken = unsafe extern "system" fn(HANDLE, u32, *mut HANDLE) -> i32;
    type FnGetTokenInfo = unsafe extern "system" fn(HANDLE, i32, *mut c_void, u32, *mut u32) -> i32;

    let h = unsafe { advapi32() };
    if h.is_null() {
        return false;
    }
    let (Some(p_open), Some(p_info)) = (
        unsafe { GetProcAddress(h, b"OpenProcessToken\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"GetTokenInformation\0".as_ptr()) },
    ) else {
        return false;
    };
    let open_token: FnOpenToken = unsafe { transmute(p_open) };
    let get_info: FnGetTokenInfo = unsafe { transmute(p_info) };

    let mut token: HANDLE = null_mut();
    // TOKEN_QUERY = 0x0008
    if unsafe { open_token(proc_handle, 0x0008, &mut token) } == 0 {
        return false;
    }
    let mut elev: TokenElevation = TokenElevation { token_is_elevated: 0 };
    let mut ret_len: u32 = 0;
    // TokenElevation = 20
    let ok = unsafe {
        get_info(
            token,
            20,
            (&mut elev as *mut TokenElevation).cast(),
            size_of::<TokenElevation>() as u32,
            &mut ret_len,
        )
    };
    unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
    ok != 0 && elev.token_is_elevated != 0
}

pub unsafe fn enable_privilege_dyn(proc_handle: HANDLE, name: &str) -> bool {
    type FnOpenToken = unsafe extern "system" fn(HANDLE, u32, *mut HANDLE) -> i32;
    type FnLookupPriv = unsafe extern "system" fn(*const u16, *const u16, *mut LUID) -> i32;
    type FnAdjustPriv =
        unsafe extern "system" fn(HANDLE, i32, *const TokenPrivileges, u32, *mut c_void, *mut u32) -> i32;

    let h = unsafe { advapi32() };
    if h.is_null() {
        return false;
    }
    let (Some(p_open), Some(p_lookup), Some(p_adjust)) = (
        unsafe { GetProcAddress(h, b"OpenProcessToken\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"LookupPrivilegeValueW\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"AdjustTokenPrivileges\0".as_ptr()) },
    ) else {
        return false;
    };
    let open_token: FnOpenToken = unsafe { transmute(p_open) };
    let lookup_priv: FnLookupPriv = unsafe { transmute(p_lookup) };
    let adjust_priv: FnAdjustPriv = unsafe { transmute(p_adjust) };

    let mut token: HANDLE = null_mut();
    // TOKEN_ADJUST_PRIVILEGES (0x20) | TOKEN_QUERY (0x08)
    if unsafe { open_token(proc_handle, 0x0028, &mut token) } == 0 {
        return false;
    }
    let mut luid: LUID = unsafe { zeroed() };
    let wide = to_wide(name);
    if unsafe { lookup_priv(null(), wide.as_ptr(), &mut luid) } == 0 {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
        return false;
    }
    let tp = TokenPrivileges {
        privilege_count: 1,
        privileges: [LuidAndAttributes {
            luid,
            attributes: 0x0000_0002, // SE_PRIVILEGE_ENABLED
        }],
    };
    let ok = unsafe { adjust_priv(token, 0, &tp, 0, null_mut(), null_mut()) != 0 };
    unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
    ok
}

// Dynamic Registry helpers for GPU routing (ZERO static advapi32 import)

pub const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const REG_SZ: u32 = 1;

pub unsafe fn reg_enum_sz_values(root: isize, subkey: &str) -> Vec<(String, String)> {
    type FnOpen = unsafe extern "system" fn(isize, *const u16, u32, u32, *mut isize) -> u32;
    type FnEnum = unsafe extern "system" fn(
        isize,
        u32,
        *mut u16,
        *mut u32,
        *mut u32,
        *mut u32,
        *mut u8,
        *mut u32,
    ) -> u32;
    type FnClose = unsafe extern "system" fn(isize) -> u32;

    let mut out = Vec::new();
    let h = unsafe { advapi32() };
    if h.is_null() {
        return out;
    }
    let (Some(p_open), Some(p_enum), Some(p_close)) = (
        unsafe { GetProcAddress(h, b"RegOpenKeyExW\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"RegEnumValueW\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"RegCloseKey\0".as_ptr()) },
    ) else {
        return out;
    };
    let reg_open: FnOpen = unsafe { transmute(p_open) };
    let reg_enum: FnEnum = unsafe { transmute(p_enum) };
    let reg_close: FnClose = unsafe { transmute(p_close) };

    let mut hkey: isize = 0;
    let sub_w = to_wide(subkey);
    if unsafe { reg_open(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return out;
    }

    let mut idx = 0u32;
    let mut name_buf = [0u16; 1024];
    let mut data_buf = [0u8; 512];
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut reg_type = 0u32;
        let rc = unsafe {
            reg_enum(
                hkey,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null_mut(),
                &mut reg_type,
                data_buf.as_mut_ptr(),
                &mut data_len,
            )
        };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if rc != ERROR_SUCCESS || name_len == 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let u16_len = (data_len as usize) / 2;
        let u16_slice = unsafe { std::slice::from_raw_parts(data_buf.as_ptr().cast::<u16>(), u16_len) };
        let val_len = u16_slice.iter().position(|&c| c == 0).unwrap_or(u16_slice.len());
        let val = String::from_utf16_lossy(&u16_slice[..val_len]);
        out.push((name, val));
    }
    unsafe { reg_close(hkey) };
    out
}

pub unsafe fn reg_set_or_delete_sz(root: isize, subkey: &str, value_name: &str, value: Option<&str>) -> bool {
    type FnCreate = unsafe extern "system" fn(
        isize,
        *const u16,
        u32,
        *const u16,
        u32,
        u32,
        *const c_void,
        *mut isize,
        *mut u32,
    ) -> u32;
    type FnSet = unsafe extern "system" fn(isize, *const u16, u32, u32, *const u8, u32) -> u32;
    type FnDel = unsafe extern "system" fn(isize, *const u16) -> u32;
    type FnClose = unsafe extern "system" fn(isize) -> u32;

    let h = unsafe { advapi32() };
    if h.is_null() {
        return false;
    }
    let (Some(p_create), Some(p_set), Some(p_del), Some(p_close)) = (
        unsafe { GetProcAddress(h, b"RegCreateKeyExW\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"RegSetValueExW\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"RegDeleteValueW\0".as_ptr()) },
        unsafe { GetProcAddress(h, b"RegCloseKey\0".as_ptr()) },
    ) else {
        return false;
    };
    let reg_create: FnCreate = unsafe { transmute(p_create) };
    let reg_set: FnSet = unsafe { transmute(p_set) };
    let reg_del: FnDel = unsafe { transmute(p_del) };
    let reg_close: FnClose = unsafe { transmute(p_close) };

    let mut hkey: isize = 0;
    let sub_w = to_wide(subkey);
    if unsafe {
        reg_create(
            root,
            sub_w.as_ptr(),
            0,
            null(),
            0,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        )
    } != ERROR_SUCCESS
    {
        return false;
    }
    let name_w = to_wide(value_name);
    let ok = match value {
        Some(v) => {
            let val_w = to_wide(v);
            let byte_len = (val_w.len() * 2) as u32;
            unsafe {
                reg_set(
                    hkey,
                    name_w.as_ptr(),
                    0,
                    REG_SZ,
                    val_w.as_ptr().cast::<u8>(),
                    byte_len,
                ) == ERROR_SUCCESS
            }
        }
        None => {
            let rc = unsafe { reg_del(hkey, name_w.as_ptr()) };
            rc == ERROR_SUCCESS || rc == 2
        }
    };
    unsafe { reg_close(hkey) };
    ok
}
