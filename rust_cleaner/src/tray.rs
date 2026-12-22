//! Pure Win32 Native System Tray (Shell_NotifyIconW dynamic + native popup menu).
//! ZERO tray-icon crate, ZERO polling loop, 0% idle CPU.

use std::mem::{size_of, zeroed};
use std::ptr::null;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu,
    WM_APP,
};

use crate::dyn_win::{shell_notify_icon, to_wide};

pub const WM_APP_TRAY: u32 = WM_APP + 1;

pub const TRAY_CMD_SHOW: usize = 9001;
pub const TRAY_CMD_CLEAN: usize = 9002;
pub const TRAY_CMD_ECO: usize = 9003;
pub const TRAY_CMD_TOGGLE_GUARD: usize = 9004;
pub const TRAY_CMD_QUIT: usize = 9005;

pub struct NativeTray {
    nid: NOTIFYICONDATAW,
    added: bool,
}

impl NativeTray {
    pub fn new() -> Self {
        Self {
            nid: unsafe { zeroed() },
            added: false,
        }
    }

    pub unsafe fn add(&mut self, hwnd: HWND, icon: HICON, tip: &str) {
        if self.added {
            return;
        }
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = icon;
        write_tip(&mut nid.szTip, tip);
        if unsafe { shell_notify_icon(NIM_ADD, &nid) } {
            self.nid = nid;
            self.added = true;
        }
    }

    pub unsafe fn set_tooltip(&mut self, tip: &str) {
        if !self.added {
            return;
        }
        self.nid.uFlags = NIF_TIP;
        write_tip(&mut self.nid.szTip, tip);
        let _ = unsafe { shell_notify_icon(NIM_MODIFY, &self.nid) };
    }

    pub unsafe fn remove(&mut self) {
        if self.added {
            let _ = unsafe { shell_notify_icon(NIM_DELETE, &self.nid) };
            self.added = false;
        }
    }

    pub unsafe fn show_context_menu(hwnd: HWND, guard_enabled: bool) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }
        let s_show = to_wide("Mở Rust Cleaner  (Ctrl+Alt+R)");
        let s_clean = to_wide("Giựt RAM && Hãm CPU ngay");
        let s_eco = to_wide("Bật EcoQoS cho app nền");
        let s_guard = to_wide("Auto-Guard tự xả RAM");
        let s_quit = to_wide("Thoát hẳn");

        unsafe {
            AppendMenuW(menu, MF_STRING, TRAY_CMD_SHOW, s_show.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, TRAY_CMD_CLEAN, s_clean.as_ptr());
            AppendMenuW(menu, MF_STRING, TRAY_CMD_ECO, s_eco.as_ptr());
            AppendMenuW(
                menu,
                MF_STRING | if guard_enabled { MF_CHECKED } else { MF_UNCHECKED },
                TRAY_CMD_TOGGLE_GUARD,
                s_guard.as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, TRAY_CMD_QUIT, s_quit.as_ptr());

            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                null(),
            );
            DestroyMenu(menu);
        }
    }
}

#[inline]
fn write_tip(dst: &mut [u16; 128], tip: &str) {
    dst.fill(0);
    for (i, ch) in tip.encode_utf16().take(127).enumerate() {
        dst[i] = ch;
    }
}
