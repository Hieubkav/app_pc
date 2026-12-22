#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod input;
mod net;
mod proto;

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use windows_sys::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM,
    LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, FillRect, GetStockObject, HBRUSH, HDC, HFONT, HPEN, NULL_PEN,
    OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, TrackMouseEvent, TRACKMOUSEEVENT,
    TME_LEAVE, UnregisterHotKey, VK_HOME,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, FindWindowW, GetClientRect,
    GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, GWLP_USERDATA, HHOOK, IDC_ARROW, KBDLLHOOKSTRUCT, LoadCursorW, MF_SEPARATOR,
    MF_STRING, MSG, MSLLHOOKSTRUCT, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowTextW, SetWindowsHookExW, ShowWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND,
    WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use input::to_wide;
use net::KvmRuntime;
use proto::KvmEvent;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(lp_attr: *const core::ffi::c_void, b_owner: i32, lp_name: *const u16) -> HANDLE;
}

const WINDOW_CLASS: &str = "RustKVMBareMetalV1";
const WINDOW_TITLE: &str = "RustKVM — Bare-Metal LAN Mouse/Keyboard";
const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_WAKE: u32 = WM_APP + 2;
const WM_APP_STATUS: u32 = WM_APP + 3;
const WM_SETFONT: u32 = 0x0030;
const WM_MOUSELEAVE: u32 = 0x02A3;
const HOTKEY_PANIC_RELEASE: i32 = 1;
const TIMER_PING: usize = 501;

const IDC_IP: usize = 5001;
const IDC_PIN: usize = 5002;
const TRAY_SHOW: usize = 6001;
const TRAY_QUIT: usize = 6002;

static RUNTIME: OnceLock<Arc<KvmRuntime>> = OnceLock::new();
static mut LAST_CURSOR: (i32, i32) = (0, 0);

#[inline(always)]
const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
const BG_CANVAS: u32 = rgb(11, 15, 23);
const BG_SHELL: u32 = rgb(15, 20, 31);
const BG_CARD: u32 = rgb(21, 28, 42);
const BG_HOVER: u32 = rgb(36, 48, 72);
const BORDER: u32 = rgb(34, 46, 68);
const TEXT_PRIMARY: u32 = rgb(241, 245, 249);
const TEXT_SECONDARY: u32 = rgb(156, 173, 198);
const TEXT_MUTED: u32 = rgb(108, 125, 151);
const ACCENT: u32 = rgb(14, 165, 233);
const ACCENT_TINT: u32 = rgb(16, 46, 68);
const EMERALD_SOFT: u32 = rgb(52, 211, 153);
const ROSE_TINT: u32 = rgb(63, 23, 33);
const ROSE_SOFT: u32 = rgb(253, 164, 175);

#[inline(always)]
fn s(px: i32, dpi: u32) -> i32 {
    ((px as i64 * dpi as i64) + 48) as i32 / 96
}
#[inline(always)]
fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}
#[inline(always)]
fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Btn {
    None,
    StartServer,
    ConnectHost,
    DiscoverLan,
    ToggleRemote,
    SyncClip,
    Disconnect,
    HideTray,
}

struct App {
    hwnd: HWND,
    rt: Arc<KvmRuntime>,
    dpi: u32,
    f_title: HFONT,
    f_body: HFONT,
    f_bold: HFONT,
    f_small: HFONT,
    br_bg: HBRUSH,
    br_shell: HBRUSH,
    br_card: HBRUSH,
    br_hover: HBRUSH,
    br_accent: HBRUSH,
    br_accent_tint: HBRUSH,
    br_rose_tint: HBRUSH,
    pen_border: HPEN,
    pen_accent: HPEN,
    ed_ip: HWND,
    ed_pin: HWND,
    tray_nid: NOTIFYICONDATAW,
    tray_added: bool,
    quit_flag: bool,
    hh_mouse: HHOOK,
    hh_kbd: HHOOK,
    hits: Vec<(RECT, Btn)>,
    hover: Btn,
    tracking: bool,
    t_start: Instant,
    ff_us: u64,
}

unsafe fn mk_font(face: &str, px: i32, w: i32) -> HFONT {
    let fw = to_wide(face);
    unsafe {
        CreateFontW(
            -px, 0, 0, 0, w, 0, 0, 0, DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, fw.as_ptr(),
        )
    }
}

unsafe fn draw_txt(hdc: HDC, txt: &str, r: &RECT, font: HFONT, col: u32, align: u32) {
    let w = to_wide(txt);
    unsafe {
        let of = SelectObject(hdc, font as _);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, col);
        let mut rr = *r;
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rr, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(hdc, of);
    }
}

unsafe fn round_box(hdc: HDC, r: &RECT, rad: i32, br: HBRUSH, pen: Option<HPEN>) {
    unsafe {
        let ob = SelectObject(hdc, br as _);
        let op = SelectObject(hdc, pen.map(|p| p as _).unwrap_or_else(|| GetStockObject(NULL_PEN as i32)));
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
    }
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && input::REMOTE_ACTIVE.load(Ordering::Acquire) {
        if let Some(rt) = RUNTIME.get() {
            let info = unsafe { &*(lp as *const MSLLHOOKSTRUCT) };
            match wp as u32 {
                WM_MOUSEMOVE => {
                    let (lx, ly) = unsafe { LAST_CURSOR };
                    let dx = (info.pt.x - lx).clamp(-1000, 1000) as i16;
                    let dy = (info.pt.y - ly).clamp(-1000, 1000) as i16;
                    if dx != 0 || dy != 0 {
                        rt.send_event(KvmEvent::MouseRel { dx, dy });
                    }
                    return 1;
                }
                WM_LBUTTONDOWN => { rt.send_event(KvmEvent::MouseBtn { btn: 0, down: true }); return 1; }
                WM_LBUTTONUP => { rt.send_event(KvmEvent::MouseBtn { btn: 0, down: false }); return 1; }
                WM_RBUTTONDOWN => { rt.send_event(KvmEvent::MouseBtn { btn: 1, down: true }); return 1; }
                WM_RBUTTONUP => { rt.send_event(KvmEvent::MouseBtn { btn: 1, down: false }); return 1; }
                WM_MBUTTONDOWN => { rt.send_event(KvmEvent::MouseBtn { btn: 2, down: true }); return 1; }
                WM_MBUTTONUP => { rt.send_event(KvmEvent::MouseBtn { btn: 2, down: false }); return 1; }
                WM_MOUSEWHEEL => {
                    let delta = ((info.mouseData >> 16) & 0xFFFF) as i16;
                    rt.send_event(KvmEvent::MouseWheel { delta });
                    return 1;
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

unsafe extern "system" fn kbd_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && input::REMOTE_ACTIVE.load(Ordering::Acquire) {
        if let Some(rt) = RUNTIME.get() {
            let info = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
            // Never swallow Ctrl+Alt+Home panic release!
            if info.vkCode == VK_HOME as u32 {
                return unsafe { CallNextHookEx(null_mut(), code, wp, lp) };
            }
            let up = matches!(wp as u32, WM_KEYUP | WM_SYSKEYUP);
            let ext = (info.flags & 1) != 0;
            let flags = u8::from(up) | (u8::from(ext) << 1);
            rt.send_event(KvmEvent::Key {
                vk: info.vkCode as u16,
                scan: info.scanCode as u16,
                flags,
            });
            if matches!(wp as u32, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP) {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

#[inline]
unsafe fn get_app(hwnd: HWND) -> Option<&'static mut App> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if p.is_null() { None } else { Some(unsafe { &mut *p }) }
}

fn read_edit(h: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(h) };
    if len <= 0 { return String::new(); }
    let mut b = vec![0u16; (len as usize) + 1];
    let n = unsafe { GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn main() {
    let t_start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--bench") {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
        net::bench_loopback_rtt();
        return;
    }

    let _mutex = unsafe {
        let name = to_wide("Local\\RustKVMSingleInstance_v1");
        let h = CreateMutexW(null(), 0, name.as_ptr());
        if h.is_null() { return; }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            let cls = to_wide(WINDOW_CLASS);
            let hw = FindWindowW(cls.as_ptr(), null());
            if !hw.is_null() { let _ = PostMessageW(hw, WM_APP_WAKE, 0, 0); }
            return;
        }
        h
    };

    let rt = Arc::new(KvmRuntime::new());
    let _ = RUNTIME.set(Arc::clone(&rt));

    let hinst = unsafe { GetModuleHandleW(null()) };
    let cls_w = to_wide(WINDOW_CLASS);
    let title_w = to_wide(WINDOW_TITLE);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_w.as_ptr(),
        hIconSm: null_mut(),
    };
    unsafe { RegisterClassExW(&wc) };

    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let w = s(520, dpi);
    let h = s(370, dpi);
    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let hwnd = unsafe {
        CreateWindowExW(
            0, cls_w.as_ptr(), title_w.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            (sx - w) / 2, (sy - h) / 2, w, h,
            null_mut(), null_mut(), hinst, null(),
        )
    };
    if hwnd.is_null() { return; }

    let win_dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let edit_cls = to_wide("EDIT");
    let ed_ip = unsafe {
        CreateWindowExW(WS_EX_CLIENTEDGE, edit_cls.as_ptr(), null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, 0, 0, 10, 10, hwnd, IDC_IP as _, hinst, null())
    };
    let ed_pin = unsafe {
        CreateWindowExW(WS_EX_CLIENTEDGE, edit_cls.as_ptr(), null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, 0, 0, 10, 10, hwnd, IDC_PIN as _, hinst, null())
    };

    let app = Box::new(App {
        hwnd,
        rt,
        dpi: win_dpi,
        f_title: unsafe { mk_font("Segoe UI", s(17, win_dpi), FW_BOLD as i32) },
        f_body: unsafe { mk_font("Segoe UI", s(13, win_dpi), FW_NORMAL as i32) },
        f_bold: unsafe { mk_font("Segoe UI", s(12, win_dpi), FW_SEMIBOLD as i32) },
        f_small: unsafe { mk_font("Segoe UI", s(11, win_dpi), FW_NORMAL as i32) },
        br_bg: unsafe { CreateSolidBrush(BG_CANVAS) },
        br_shell: unsafe { CreateSolidBrush(BG_SHELL) },
        br_card: unsafe { CreateSolidBrush(BG_CARD) },
        br_hover: unsafe { CreateSolidBrush(BG_HOVER) },
        br_accent: unsafe { CreateSolidBrush(ACCENT) },
        br_accent_tint: unsafe { CreateSolidBrush(ACCENT_TINT) },
        br_rose_tint: unsafe { CreateSolidBrush(ROSE_TINT) },
        pen_border: unsafe { CreatePen(PS_SOLID as i32, 1, BORDER) },
        pen_accent: unsafe { CreatePen(PS_SOLID as i32, 1, ACCENT) },
        ed_ip,
        ed_pin,
        tray_nid: unsafe { zeroed() },
        tray_added: false,
        quit_flag: false,
        hh_mouse: null_mut(),
        hh_kbd: null_mut(),
        hits: Vec::with_capacity(12),
        hover: Btn::None,
        tracking: false,
        t_start,
        ff_us: 0,
    });

    unsafe {
        SendMessageW(ed_ip, WM_SETFONT, app.f_body as usize, 1);
        SendMessageW(ed_pin, WM_SETFONT, app.f_body as usize, 1);
        let cue = to_wide("IP máy phụ (VD: 192.168.1.25)");
        SendMessageW(ed_ip, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
        let def_pin = to_wide("246810");
        SetWindowTextW(ed_pin, def_pin.as_ptr());
        MoveWindow(ed_ip, s(28, win_dpi), s(112, win_dpi), s(268, win_dpi), s(28, win_dpi), 1);
        MoveWindow(ed_pin, s(308, win_dpi), s(112, win_dpi), s(170, win_dpi), s(28, win_dpi), 1);
    }

    let ptr = Box::into_raw(app);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        if !args.iter().any(|a| a == "--minimized" || a == "-m") {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }
        (*ptr).ff_us = t_start.elapsed().as_micros() as u64;
        if args.iter().any(|a| a == "--bench-startup") {
            println!("FIRST_FRAME_US={}", (*ptr).ff_us);
        }
        input::apply_dark_chrome(hwnd, BORDER);

        // Register Panic Release Hotkey Ctrl+Alt+Home
        let _ = RegisterHotKey(hwnd, HOTKEY_PANIC_RELEASE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_HOME as u32);

        // Add Native Tray
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        for (i, ch) in "RustKVM — Chia sẻ chuột/phím LAN".encode_utf16().take(127).enumerate() {
            nid.szTip[i] = ch;
        }
        if input::shell_notify_icon(NIM_ADD, &nid) {
            (*ptr).tray_nid = nid;
            (*ptr).tray_added = true;
        }
        windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, TIMER_PING, 2000, None);
    }

    let mut msg: MSG = unsafe { zeroed() };
    loop {
        if unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = unsafe { Box::from_raw(ptr) };
}

impl App {
    fn notify_fn(&self) -> impl Fn() + Send + Sync + 'static {
        let hw = self.hwnd as isize;
        move || unsafe { let _ = PostMessageW(hw as HWND, WM_APP_STATUS, 0, 0); }
    }

    fn set_hooks(&mut self, enable: bool) {
        if enable {
            if self.hh_mouse.is_null() {
                unsafe {
                    LAST_CURSOR = input::cursor_pos();
                    let hmod = GetModuleHandleW(null());
                    self.hh_mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), hmod, 0);
                    self.hh_kbd = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_hook), hmod, 0);
                }
            }
            input::REMOTE_ACTIVE.store(true, Ordering::Release);
        } else {
            input::REMOTE_ACTIVE.store(false, Ordering::Release);
            unsafe {
                if !self.hh_mouse.is_null() { let _ = UnhookWindowsHookEx(self.hh_mouse); self.hh_mouse = null_mut(); }
                if !self.hh_kbd.is_null() { let _ = UnhookWindowsHookEx(self.hh_kbd); self.hh_kbd = null_mut(); }
            }
        }
    }

    unsafe fn paint(&mut self, hdc: HDC) {
        let mut client: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut client) };
        let cw = client.right;
        let ch = client.bottom;
        let dpi = self.dpi;
        self.hits.clear();

        unsafe {
            FillRect(hdc, &client, self.br_bg);
            FillRect(hdc, &rc(0, 0, cw, s(56, dpi)), self.br_shell);
            draw_txt(hdc, "RustKVM", &rc(s(20, dpi), 0, s(180, dpi), s(56, dpi)), self.f_title, TEXT_PRIMARY, DT_LEFT);
            draw_txt(hdc, "Thay PowerToys MWB · ~2 MB RAM", &rc(s(120, dpi), 0, cw - s(100, dpi), s(56, dpi)), self.f_small, TEXT_MUTED, DT_LEFT);
        }

        let hide_r = rc(cw - s(92, dpi), s(14, dpi), cw - s(16, dpi), s(42, dpi));
        unsafe {
            round_box(hdc, &hide_r, s(6, dpi), if self.hover == Btn::HideTray { self.br_hover } else { self.br_card }, Some(self.pen_border));
            draw_txt(hdc, "Ẩn khay", &hide_r, self.f_bold, TEXT_SECONDARY, DT_CENTER);
        }
        self.hits.push((hide_r, Btn::HideTray));

        // Card container
        let card = rc(s(16, dpi), s(70, dpi), cw - s(16, dpi), s(280, dpi));
        unsafe {
            round_box(hdc, &card, s(10, dpi), self.br_card, Some(self.pen_border));
            draw_txt(hdc, "IP máy phụ (khi là Máy chính)", &rc(s(28, dpi), s(84, dpi), s(296, dpi), s(106, dpi)), self.f_small, TEXT_SECONDARY, DT_LEFT);
            draw_txt(hdc, "Mã PIN chung (6 số)", &rc(s(308, dpi), s(84, dpi), s(478, dpi), s(106, dpi)), self.f_small, TEXT_SECONDARY, DT_LEFT);
        }

        let st = self.rt.status.lock().unwrap().clone();
        let remote_on = input::REMOTE_ACTIVE.load(Ordering::Acquire);

        // Action row 1
        let b1 = rc(s(28, dpi), s(154, dpi), s(174, dpi), s(190, dpi));
        let b2 = rc(s(182, dpi), s(154, dpi), s(332, dpi), s(190, dpi));
        let b3 = rc(s(340, dpi), s(154, dpi), s(478, dpi), s(190, dpi));
        unsafe {
            round_box(hdc, &b1, s(6, dpi), if st.role == 2 { self.br_accent_tint } else { self.br_bg }, Some(if st.role == 2 { self.pen_accent } else { self.pen_border }));
            draw_txt(hdc, "Bật Máy phụ", &b1, self.f_bold, TEXT_PRIMARY, DT_CENTER);

            round_box(hdc, &b2, s(6, dpi), self.br_accent, None);
            draw_txt(hdc, "Kết nối Máy phụ", &b2, self.f_bold, TEXT_PRIMARY, DT_CENTER);

            round_box(hdc, &b3, s(6, dpi), if self.hover == Btn::DiscoverLan { self.br_hover } else { self.br_bg }, Some(self.pen_border));
            draw_txt(hdc, "Dò mạng LAN", &b3, self.f_bold, TEXT_PRIMARY, DT_CENTER);
        }
        self.hits.push((b1, Btn::StartServer));
        self.hits.push((b2, Btn::ConnectHost));
        self.hits.push((b3, Btn::DiscoverLan));

        // Action row 2
        let r1 = rc(s(28, dpi), s(202, dpi), s(232, dpi), s(238, dpi));
        let r2 = rc(s(240, dpi), s(202, dpi), s(372, dpi), s(238, dpi));
        let r3 = rc(s(380, dpi), s(202, dpi), s(478, dpi), s(238, dpi));
        unsafe {
            round_box(hdc, &r1, s(6, dpi), if remote_on { self.br_accent_tint } else { self.br_bg }, Some(if remote_on { self.pen_accent } else { self.pen_border }));
            draw_txt(hdc, if remote_on { "Thả chuột (Ctrl+Alt+Home)" } else { "Điều khiển máy kia" }, &r1, self.f_bold, if remote_on { EMERALD_SOFT } else { TEXT_PRIMARY }, DT_CENTER);

            round_box(hdc, &r2, s(6, dpi), if self.hover == Btn::SyncClip { self.br_hover } else { self.br_bg }, Some(self.pen_border));
            draw_txt(hdc, "Gửi Clipboard", &r2, self.f_bold, TEXT_PRIMARY, DT_CENTER);

            round_box(hdc, &r3, s(6, dpi), self.br_rose_tint, None);
            draw_txt(hdc, "Ngắt", &r3, self.f_bold, ROSE_SOFT, DT_CENTER);
        }
        self.hits.push((r1, Btn::ToggleRemote));
        self.hits.push((r2, Btn::SyncClip));
        self.hits.push((r3, Btn::Disconnect));

        // Status line inside card
        let info = if st.rtt_us > 0 {
            format!("{}  |  RTT: {} µs", st.status_text, st.rtt_us)
        } else {
            st.status_text
        };
        unsafe {
            draw_txt(hdc, &info, &rc(s(28, dpi), s(248, dpi), cw - s(28, dpi), s(274, dpi)), self.f_small, if st.connected { EMERALD_SOFT } else { TEXT_SECONDARY }, DT_LEFT);
            let foot = format!("Cổng TCP 15100 · Auth FNV-1a PIN · First Frame {} µs", self.ff_us);
            draw_txt(hdc, &foot, &rc(s(16, dpi), ch - s(36, dpi), cw - s(16, dpi), ch - s(10, dpi)), self.f_small, TEXT_MUTED, DT_LEFT);
        }
    }

    fn handle_btn(&mut self, b: Btn) {
        let ip = read_edit(self.ed_ip).trim().to_string();
        let pin = read_edit(self.ed_pin).trim().to_string();
        match b {
            Btn::None => {}
            Btn::StartServer => {
                self.set_hooks(false);
                self.rt.start_client_server(pin, self.notify_fn());
            }
            Btn::ConnectHost => {
                if !ip.is_empty() {
                    self.rt.connect_host(ip, pin, self.notify_fn());
                } else {
                    if let Ok(mut st) = self.rt.status.lock() {
                        st.status_text = "Hãy nhập IP máy phụ hoặc bấm 'Dò mạng LAN'.".into();
                    }
                }
            }
            Btn::DiscoverLan => {
                self.rt.discover_lan(self.notify_fn());
            }
            Btn::ToggleRemote => {
                let connected = self.rt.status.lock().map(|s| s.connected && s.role == 1).unwrap_or(false);
                if connected {
                    let on = !input::REMOTE_ACTIVE.load(Ordering::Acquire);
                    self.set_hooks(on);
                } else {
                    self.set_hooks(false);
                }
            }
            Btn::SyncClip => {
                if let Some(txt) = input::get_clipboard_text() {
                    self.rt.send_clipboard(&txt);
                }
            }
            Btn::Disconnect => {
                self.set_hooks(false);
                self.rt.disconnect();
            }
            Btn::HideTray => unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            },
        }
        unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, null(), 0) };
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT = unsafe { zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { app.paint(hdc) };
            }
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_CTLCOLOREDIT => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let hdc = wp as HDC;
                unsafe {
                    SetTextColor(hdc, TEXT_PRIMARY);
                    SetBkColor(hdc, BG_CANVAS as COLORREF);
                }
                return app.br_bg as LRESULT;
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_MOUSEMOVE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if !app.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    unsafe { TrackMouseEvent(&mut tme) };
                    app.tracking = true;
                }
                let next = app.hits.iter().rev().find(|(r, _)| pt_in(r, x, y)).map(|(_, b)| *b).unwrap_or(Btn::None);
                if next != app.hover {
                    app.hover = next;
                    unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0) };
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                app.tracking = false;
                app.hover = Btn::None;
                unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if let Some((_, b)) = app.hits.iter().rev().find(|(r, _)| pt_in(r, x, y)).copied() {
                    app.handle_btn(b);
                }
            }
            0
        }
        WM_TIMER => {
            if wp == TIMER_PING && let Some(app) = unsafe { get_app(hwnd) } {
                let connected_host = app.rt.status.lock().map(|s| s.connected && s.role == 1).unwrap_or(false);
                if connected_host {
                    let t = app.rt.t_epoch.elapsed().as_micros() as u64;
                    app.rt.send_event(KvmEvent::Ping(t));
                }
            }
            0
        }
        WM_HOTKEY => {
            if wp as i32 == HOTKEY_PANIC_RELEASE && let Some(app) = unsafe { get_app(hwnd) } {
                app.set_hooks(false);
                unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_APP_STATUS => {
            unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_APP_WAKE => {
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
            0
        }
        WM_APP_TRAY => {
            if let Some(_app) = unsafe { get_app(hwnd) } {
                match (lp & 0xFFFF) as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => unsafe {
                        ShowWindow(hwnd, SW_RESTORE);
                        ShowWindow(hwnd, SW_SHOW);
                        SetForegroundWindow(hwnd);
                    },
                    WM_RBUTTONUP => {
                        let m = unsafe { CreatePopupMenu() };
                        if !m.is_null() {
                            let s1 = to_wide("Mở RustKVM");
                            let s2 = to_wide("Thoát hẳn");
                            unsafe {
                                AppendMenuW(m, MF_STRING, TRAY_SHOW, s1.as_ptr());
                                AppendMenuW(m, MF_SEPARATOR, 0, null());
                                AppendMenuW(m, MF_STRING, TRAY_QUIT, s2.as_ptr());
                                let mut pt: POINT = zeroed();
                                GetCursorPos(&mut pt);
                                SetForegroundWindow(hwnd);
                                TrackPopupMenu(m, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null());
                                DestroyMenu(m);
                            }
                        }
                    }
                    _ => {}
                }
            }
            0
        }
        WM_COMMAND => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                match (wp & 0xFFFF) as usize {
                    TRAY_SHOW => unsafe { ShowWindow(hwnd, SW_RESTORE); ShowWindow(hwnd, SW_SHOW); SetForegroundWindow(hwnd); },
                    TRAY_QUIT => { app.quit_flag = true; unsafe { DestroyWindow(hwnd) }; }
                    _ => {}
                }
            }
            0
        }
        WM_CLOSE => {
            if let Some(app) = unsafe { get_app(hwnd) } && !app.quit_flag {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                }
                return 0;
            }
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                app.set_hooks(false);
                app.rt.disconnect();
                unsafe {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_PANIC_RELEASE);
                    if app.tray_added {
                        let _ = input::shell_notify_icon(NIM_DELETE, &app.tray_nid);
                    }
                    for f in [app.f_title, app.f_body, app.f_bold, app.f_small] { DeleteObject(f as _); }
                    for b in [app.br_bg, app.br_shell, app.br_card, app.br_hover, app.br_accent, app.br_accent_tint, app.br_rose_tint] { DeleteObject(b as _); }
                    for p in [app.pen_border, app.pen_accent] { DeleteObject(p as _); }
                }
            }
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
