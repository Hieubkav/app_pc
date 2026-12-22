#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod scanner;

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD,
    FillRect, GetStockObject, HBITMAP, HBRUSH, HDC, HFONT, HPEN, InvalidateRect, LineTo, MoveToEx, NULL_PEN,
    OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GWLP_USERDATA, HICON, IDC_ARROW, IMAGE_ICON,
    KillTimer, LR_DEFAULTSIZE, LR_SHARED, LoadCursorW, LoadImageW, MINMAXINFO,
    MSG, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN,
    SW_SHOW, SendMessageW, SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_APP,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};

use scanner::{
    DiskArena, DriveItem, NO_NODE, ScanCounters, format_bytes, list_drives, to_wide, to_wide_buf,
};

const WINDOW_CLASS: &str = "DiskPulseBareMetalV2";
const WINDOW_TITLE: &str = "DiskPulse v2 — Bare-Metal Disk Analyzer";
const WM_APP_SCAN_DONE: u32 = WM_APP + 10;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_PROGRESS: usize = 301;

#[inline(always)]
const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
const BG_CANVAS: u32 = rgb(11, 15, 23);
const BG_SHELL: u32 = rgb(15, 20, 31);
const BG_CARD: u32 = rgb(21, 28, 42);
const BG_STRIPE: u32 = rgb(17, 23, 35);
const BG_HOVER: u32 = rgb(36, 48, 72);
const BG_TRACK: u32 = rgb(33, 44, 66);
const BORDER: u32 = rgb(34, 46, 68);
const TEXT_PRIMARY: u32 = rgb(241, 245, 249);
const TEXT_SECONDARY: u32 = rgb(156, 173, 198);
const TEXT_MUTED: u32 = rgb(108, 125, 151);
const ACCENT: u32 = rgb(26, 115, 232);
const ACCENT_TINT: u32 = rgb(20, 44, 78);
const ACCENT_SOFT: u32 = rgb(125, 185, 255);
const ROSE_TINT: u32 = rgb(63, 23, 33);
const ROSE_SOFT: u32 = rgb(253, 164, 175);

const CAT_COLORS: [u32; 7] = [
    rgb(26, 115, 232),  // Code
    rgb(219, 68, 55),   // Video
    rgb(217, 155, 6),   // Image
    rgb(16, 163, 106),  // Document
    rgb(138, 63, 210),  // Archive
    rgb(0, 156, 184),   // App
    rgb(92, 106, 128),  // Other
];

#[inline(always)]
fn s(px: i32, dpi: u32) -> i32 { ((px as i64 * dpi as i64) + 48) as i32 / 96 }
#[inline(always)]
fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
#[inline(always)]
fn pt_in(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    ScanDrive(usize),
    CancelScan,
    GoUp,
    Drill(u32),
    OpenNode(u32),
    DeleteNode(u32),
}

struct Hit {
    r: RECT,
    a: Action,
    tip: u32, // node id for treemap hover tooltip
}

struct App {
    hwnd: HWND,
    hinst: HINSTANCE,
    dpi: u32,
    f_brand: HFONT,
    f_heading: HFONT,
    f_body: HFONT,
    f_bold: HFONT,
    f_small: HFONT,
    f_mono: HFONT,
    br_canvas: HBRUSH,
    br_shell: HBRUSH,
    br_card: HBRUSH,
    br_stripe: HBRUSH,
    br_hover: HBRUSH,
    br_track: HBRUSH,
    br_accent: HBRUSH,
    br_accent_tint: HBRUSH,
    br_rose_tint: HBRUSH,
    br_cats: [HBRUSH; 7],
    pen_border: HPEN,
    pen_accent: HPEN,
    pen_white: HPEN,
    bb_dc: HDC,
    bb_bmp: HBITMAP,
    bb_old: HBITMAP,
    bb_w: i32,
    bb_h: i32,
    wide_buf: Vec<u16>,

    drives: Vec<DriveItem>,
    arena: Option<DiskArena>,
    current_node: u32,
    scanning: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
    counters: Arc<ScanCounters>,
    pending_arena: Arc<Mutex<Option<DiskArena>>>,
    scan_start: Instant,
    scroll: i32,
    max_scroll: i32,
    hits: Vec<Hit>,
    hover_action: Action,
    hover_node: u32,
    tracking: bool,
    status_msg: String,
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

#[inline]
unsafe fn get_app(hwnd: HWND) -> Option<&'static mut App> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if p.is_null() { None } else { Some(unsafe { &mut *p }) }
}

/// Simple slice-and-dice / strip treemap layout (O(N), crisp rectangles, zero alloc per node!).
fn layout_treemap(arena: &DiskArena, ids: &[u32], area: RECT, depth: u8, out: &mut Vec<(RECT, u32, u8)>) {
    let w = area.right - area.left;
    let h = area.bottom - area.top;
    if w < 14 || h < 14 || ids.is_empty() {
        return;
    }
    let total: u64 = ids.iter().map(|&id| arena.size[id as usize]).sum();
    if total == 0 {
        return;
    }
    let mut rem_total = total;
    let mut cur = area;
    let horiz = w >= h;
    let limit = ids.len().min(36);
    for (i, &id) in ids.iter().take(limit).enumerate() {
        let sz = arena.size[id as usize];
        if sz == 0 { continue; }
        let ratio = (sz as f64 / rem_total.max(1) as f64).clamp(0.0, 1.0);
        let is_last = i + 1 == limit;
        let box_r = if horiz {
            let bw = if is_last { cur.right - cur.left } else { (((cur.right - cur.left) as f64) * ratio).round() as i32 }.max(1);
            let r = rc(cur.left, cur.top, (cur.left + bw).min(cur.right), cur.bottom);
            cur.left = r.right;
            r
        } else {
            let bh = if is_last { cur.bottom - cur.top } else { (((cur.bottom - cur.top) as f64) * ratio).round() as i32 }.max(1);
            let r = rc(cur.left, cur.top, cur.right, (cur.top + bh).min(cur.bottom));
            cur.top = r.bottom;
            r
        };
        rem_total = rem_total.saturating_sub(sz);
        if box_r.right - box_r.left < 4 || box_r.bottom - box_r.top < 4 {
            continue;
        }
        let cat = arena.cat(id);
        out.push((box_r, id, cat));
        // One level of clean nesting inside large folders
        if depth == 0 && arena.is_dir(id) && box_r.right - box_r.left > 72 && box_r.bottom - box_r.top > 48 {
            let children = arena.children_sorted(id);
            if !children.is_empty() {
                let inner = rc(box_r.left + 2, box_r.top + 16, box_r.right - 2, box_r.bottom - 2);
                layout_treemap(arena, &children, inner, 1, out);
            }
        }
    }
}

fn main() {
    let t_start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--bench") {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
        let cancel = AtomicBool::new(false);
        let c = ScanCounters::new();
        let target = r"E:\stondy\app_PC";
        let arena = scanner::scan_directory(target, &cancel, &c, 250_000);
        let kids = arena.children_sorted(0);
        let mut rects = Vec::with_capacity(64);
        let t0 = Instant::now();
        for _ in 0..10_000 {
            rects.clear();
            layout_treemap(&arena, &kids, rc(0, 0, 1000, 260), 0, &mut rects);
        }
        let tm_us = t0.elapsed().as_nanos() as f64 / 10_000.0 / 1000.0;
        let fps = if arena.elapsed_ms > 0 { (arena.total_files * 1000) / arena.elapsed_ms } else { 0 };
        println!("=== DISKPULSE v2 BARE-METAL BENCHMARK ===");
        println!("Scanned path           : {target}");
        println!("Files / Dirs           : {} files / {} dirs ({} nodes)", arena.total_files, arena.total_dirs, arena.parent.len());
        println!("Total size             : {}", format_bytes(arena.size[0]));
        println!("Scan time              : {} ms (~{} files/sec)", arena.elapsed_ms, fps);
        println!("Treemap layout (10k)   : {:.2} us ({} rects)", tm_us, rects.len());
        return;
    }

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

    let sys_dpi = unsafe { GetDpiForSystem() }.max(96);
    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let w = s(1040, sys_dpi).min((sx - 24).max(800));
    let h = s(720, sys_dpi).min((sy - 48).max(580));
    let hwnd = unsafe {
        CreateWindowExW(
            0, cls_w.as_ptr(), title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            (sx - w) / 2, (sy - h) / 2, w, h,
            null_mut(), null_mut(), hinst, null(),
        )
    };
    if hwnd.is_null() { return; }

    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let mut app = Box::new(App::new(hwnd, hinst, dpi));
    app.drives = list_drives();
    let ptr = Box::into_raw(app);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        (*ptr).ff_us = t_start.elapsed().as_micros() as u64;
        if args.iter().any(|a| a == "--bench-startup") {
            println!("FIRST_FRAME_US={}", (*ptr).ff_us);
        }
        // Deferred icon + dark chrome after First Frame
        let icon = LoadImageW(hinst, 1usize as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED) as HICON;
        if !icon.is_null() {
            SendMessageW(hwnd, 0x0080, 1, icon as isize);
            SendMessageW(hwnd, 0x0080, 0, icon as isize);
        }
        scanner::apply_dark_chrome(hwnd, BORDER);
    }

    let mut msg: MSG = unsafe { zeroed() };
    loop {
        if unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } <= 0 { break; }
        unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
    let _ = unsafe { Box::from_raw(ptr) };
}

impl App {
    fn new(hwnd: HWND, hinst: HINSTANCE, dpi: u32) -> Self {
        unsafe {
            Self {
                hwnd,
                hinst,
                dpi,
                f_brand: mk_font("Segoe UI", s(18, dpi), FW_BOLD as i32),
                f_heading: mk_font("Segoe UI", s(13, dpi), FW_SEMIBOLD as i32),
                f_body: mk_font("Segoe UI", s(12, dpi), FW_NORMAL as i32),
                f_bold: mk_font("Segoe UI", s(12, dpi), FW_SEMIBOLD as i32),
                f_small: mk_font("Segoe UI", s(11, dpi), FW_NORMAL as i32),
                f_mono: mk_font("Consolas", s(12, dpi), FW_NORMAL as i32),
                br_canvas: CreateSolidBrush(BG_CANVAS),
                br_shell: CreateSolidBrush(BG_SHELL),
                br_card: CreateSolidBrush(BG_CARD),
                br_stripe: CreateSolidBrush(BG_STRIPE),
                br_hover: CreateSolidBrush(BG_HOVER),
                br_track: CreateSolidBrush(BG_TRACK),
                br_accent: CreateSolidBrush(ACCENT),
                br_accent_tint: CreateSolidBrush(ACCENT_TINT),
                br_rose_tint: CreateSolidBrush(ROSE_TINT),
                br_cats: [
                    CreateSolidBrush(CAT_COLORS[0]),
                    CreateSolidBrush(CAT_COLORS[1]),
                    CreateSolidBrush(CAT_COLORS[2]),
                    CreateSolidBrush(CAT_COLORS[3]),
                    CreateSolidBrush(CAT_COLORS[4]),
                    CreateSolidBrush(CAT_COLORS[5]),
                    CreateSolidBrush(CAT_COLORS[6]),
                ],
                pen_border: CreatePen(PS_SOLID as i32, 1, BORDER),
                pen_accent: CreatePen(PS_SOLID as i32, 1, ACCENT),
                pen_white: CreatePen(PS_SOLID as i32, 1, rgb(255, 255, 255)),
                bb_dc: null_mut(),
                bb_bmp: null_mut(),
                bb_old: null_mut(),
                bb_w: 0,
                bb_h: 0,
                wide_buf: Vec::with_capacity(256),
                drives: Vec::new(),
                arena: None,
                current_node: 0,
                scanning: Arc::new(AtomicBool::new(false)),
                cancel_flag: Arc::new(AtomicBool::new(false)),
                counters: Arc::new(ScanCounters::new()),
                pending_arena: Arc::new(Mutex::new(None)),
                scan_start: Instant::now(),
                scroll: 0,
                max_scroll: 0,
                hits: Vec::with_capacity(128),
                hover_action: Action::None,
                hover_node: NO_NODE,
                tracking: false,
                status_msg: "Chọn ổ đĩa để quét siêu tốc (FindFirstFileExW Large Fetch)".into(),
                ff_us: 0,
            }
        }
    }

    unsafe fn ensure_bb(&mut self, screen: HDC, w: i32, h: i32) -> HDC {
        if self.bb_dc.is_null() || self.bb_w != w || self.bb_h != h {
            unsafe {
                if !self.bb_dc.is_null() {
                    SelectObject(self.bb_dc, self.bb_old as _);
                    DeleteObject(self.bb_bmp as _);
                    DeleteDC(self.bb_dc);
                }
                self.bb_dc = CreateCompatibleDC(screen);
                self.bb_bmp = CreateCompatibleBitmap(screen, w.max(1), h.max(1));
                self.bb_old = SelectObject(self.bb_dc, self.bb_bmp as _) as HBITMAP;
                self.bb_w = w;
                self.bb_h = h;
            }
        }
        self.bb_dc
    }

    unsafe fn txt(&mut self, hdc: HDC, t: &str, r: &RECT, f: HFONT, col: u32, align: u32) {
        to_wide_buf(t, &mut self.wide_buf);
        let len = self.wide_buf.len().saturating_sub(1) as i32;
        unsafe {
            let of = SelectObject(hdc, f as _);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, col);
            let mut rr = *r;
            DrawTextW(hdc, self.wide_buf.as_ptr(), len, &mut rr, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(hdc, of);
        }
    }

    unsafe fn rbox(&self, hdc: HDC, r: &RECT, rad: i32, br: HBRUSH, pen: Option<HPEN>) {
        unsafe {
            let ob = SelectObject(hdc, br as _);
            let op = SelectObject(hdc, pen.map(|p| p as _).unwrap_or_else(|| GetStockObject(NULL_PEN as i32)));
            RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
            SelectObject(hdc, op);
            SelectObject(hdc, ob);
        }
    }

    fn start_scan(&mut self, path: String) {
        if self.scanning.load(Ordering::Acquire) { return; }
        self.scanning.store(true, Ordering::Release);
        self.cancel_flag.store(false, Ordering::Release);
        self.counters = Arc::new(ScanCounters::new());
        self.scan_start = Instant::now();
        self.status_msg = format!("Đang quét {path}...");

        let cancel = Arc::clone(&self.cancel_flag);
        let cnt = Arc::clone(&self.counters);
        let out = Arc::clone(&self.pending_arena);
        let busy = Arc::clone(&self.scanning);
        let hw = self.hwnd as isize;
        unsafe { SetTimer(self.hwnd, TIMER_PROGRESS, 200, None) };

        thread::spawn(move || {
            let arena = scanner::scan_directory(&path, &cancel, &cnt, 300_000);
            if let Ok(mut slot) = out.lock() {
                *slot = Some(arena);
            }
            busy.store(false, Ordering::Release);
            unsafe { PostMessageW(hw as HWND, WM_APP_SCAN_DONE, 0, 0) };
        });
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn handle_action(&mut self, a: Action) {
        match a {
            Action::None => {}
            Action::ScanDrive(i) => {
                if let Some(d) = self.drives.get(i).cloned() {
                    self.start_scan(d.path);
                }
            }
            Action::CancelScan => {
                self.cancel_flag.store(true, Ordering::Release);
            }
            Action::GoUp => {
                if let Some(ar) = &self.arena {
                    let p = ar.parent[self.current_node as usize];
                    if p != NO_NODE {
                        self.current_node = p;
                        self.scroll = 0;
                    }
                }
            }
            Action::Drill(id) => {
                if let Some(ar) = &self.arena
                    && ar.is_dir(id)
                {
                    self.current_node = id;
                    self.scroll = 0;
                }
            }
            Action::OpenNode(id) => {
                if let Some(ar) = &self.arena {
                    let p = ar.build_path(id);
                    scanner::open_in_explorer(&p, ar.is_dir(id));
                }
            }
            Action::DeleteNode(id) => {
                let path_opt = self.arena.as_ref().map(|a| a.build_path(id));
                if let Some(path) = path_opt {
                    if scanner::move_to_recycle_bin(&path) {
                        if let Some(ar) = self.arena.as_mut() {
                            ar.mark_deleted(id);
                        }
                        self.status_msg = format!("Đã chuyển vào Thùng rác: {path}");
                    } else {
                        self.status_msg = format!("Không xóa được: {path}");
                    }
                }
            }
        }
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    unsafe fn paint(&mut self, screen: HDC) {
        let mut client: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut client) };
        let cw = client.right;
        let ch = client.bottom;
        if cw <= 0 || ch <= 0 { return; }
        let dpi = self.dpi;
        let hdc = unsafe { self.ensure_bb(screen, cw, ch) };
        self.hits.clear();
        let pad = s(16, dpi);
        let hdr_h = s(64, dpi);

        unsafe {
            FillRect(hdc, &client, self.br_canvas);
            FillRect(hdc, &rc(0, 0, cw, hdr_h), self.br_shell);
            let op = SelectObject(hdc, self.pen_border as _);
            MoveToEx(hdc, 0, hdr_h - 1, null_mut());
            LineTo(hdc, cw, hdr_h - 1);
            SelectObject(hdc, op);
            self.txt(hdc, "DiskPulse v2", &rc(pad, 0, pad + s(130, dpi), hdr_h), self.f_brand, TEXT_PRIMARY, DT_LEFT);
        }

        // Drive picker pills
        let mut dx = pad + s(136, dpi);
        let dw = s(162, dpi);
        let is_scanning = self.scanning.load(Ordering::Acquire);
        for (i, d) in self.drives.clone().iter().enumerate() {
            let dr = rc(dx, s(10, dpi), dx + dw, hdr_h - s(10, dpi));
            let pct = ((d.used as f64 / d.total.max(1) as f64) * 100.0) as i32;
            let hov = self.hover_action == Action::ScanDrive(i);
            unsafe {
                self.rbox(hdc, &dr, s(8, dpi), if hov { self.br_hover } else { self.br_card }, Some(self.pen_border));
                let l1 = format!("{}  ({pct}%)", d.letter);
                let l2 = format!("Trống {}", format_bytes(d.free));
                self.txt(hdc, &l1, &rc(dr.left + s(10, dpi), dr.top + s(2, dpi), dr.right - s(10, dpi), dr.top + s(22, dpi)), self.f_bold, TEXT_PRIMARY, DT_LEFT);
                self.txt(hdc, &l2, &rc(dr.left + s(10, dpi), dr.top + s(20, dpi), dr.right - s(10, dpi), dr.bottom - s(8, dpi)), self.f_small, TEXT_MUTED, DT_LEFT);
                let bar = rc(dr.left + s(10, dpi), dr.bottom - s(8, dpi), dr.right - s(10, dpi), dr.bottom - s(4, dpi));
                self.rbox(hdc, &bar, s(4, dpi), self.br_track, None);
                let bw = (((bar.right - bar.left) * pct) / 100).max(4);
                self.rbox(hdc, &rc(bar.left, bar.top, bar.left + bw, bar.bottom), s(4, dpi), self.br_accent, None);
            }
            self.hits.push(Hit { r: dr, a: Action::ScanDrive(i), tip: NO_NODE });
            dx += dw + s(8, dpi);
        }

        if is_scanning {
            let cr = rc(cw - pad - s(92, dpi), s(16, dpi), cw - pad, hdr_h - s(16, dpi));
            unsafe {
                self.rbox(hdc, &cr, s(6, dpi), self.br_rose_tint, None);
                self.txt(hdc, "Hủy quét", &cr, self.f_bold, ROSE_SOFT, DT_CENTER);
            }
            self.hits.push(Hit { r: cr, a: Action::CancelScan, tip: NO_NODE });
        }

        // Breadcrumb / path bar
        let bar_y = hdr_h + s(10, dpi);
        let bar_h = s(28, dpi);
        let up_r = rc(pad, bar_y, pad + s(68, dpi), bar_y + bar_h);
        unsafe {
            self.rbox(hdc, &up_r, s(6, dpi), if self.hover_action == Action::GoUp { self.br_hover } else { self.br_card }, Some(self.pen_border));
            self.txt(hdc, "↑ Lên", &up_r, self.f_bold, TEXT_PRIMARY, DT_CENTER);
        }
        self.hits.push(Hit { r: up_r, a: Action::GoUp, tip: NO_NODE });

        let path_txt = if let Some(ar) = &self.arena {
            format!(
                "{}  ·  {}  ({} files · {} ms)",
                ar.build_path(self.current_node),
                format_bytes(ar.size[self.current_node as usize]),
                ar.file_count[self.current_node as usize],
                ar.elapsed_ms
            )
        } else if is_scanning {
            let f = self.counters.files.load(Ordering::Relaxed);
            let b = self.counters.bytes.load(Ordering::Relaxed);
            let ms = self.scan_start.elapsed().as_millis().max(1) as u64;
            format!("Đang quét: {} files ({} · {} files/s)...", f, format_bytes(b), (f * 1000) / ms)
        } else {
            self.status_msg.clone()
        };
        unsafe {
            self.txt(hdc, &path_txt, &rc(up_r.right + s(12, dpi), bar_y, cw - pad, bar_y + bar_h), self.f_mono, TEXT_SECONDARY, DT_LEFT);
        }

        // Treemap panel
        let tm_y = bar_y + bar_h + s(10, dpi);
        let tm_h = s(230, dpi);
        let tm_r = rc(pad, tm_y, cw - pad, tm_y + tm_h);
        unsafe { self.rbox(hdc, &tm_r, s(8, dpi), self.br_card, Some(self.pen_border)) };

        // Bottom virtualized list panel
        let list_y = tm_r.bottom + s(10, dpi);
        let list_r = rc(pad, list_y, cw - pad, ch - s(32, dpi));
        unsafe { self.rbox(hdc, &list_r, s(8, dpi), self.br_card, Some(self.pen_border)) };

        if let Some(ar) = self.arena.take() {
            let kids = ar.children_sorted(self.current_node);
            // Draw Treemap
            let mut rects = Vec::with_capacity(96);
            layout_treemap(&ar, &kids, rc(tm_r.left + 4, tm_r.top + 4, tm_r.right - 4, tm_r.bottom - 4), 0, &mut rects);
            for (r, id, cat) in rects {
                let hov = self.hover_node == id;
                let pen = if hov { Some(self.pen_white) } else { Some(self.pen_border) };
                unsafe { self.rbox(hdc, &r, s(3, dpi), self.br_cats[(cat as usize).min(6)], pen) };
                if r.right - r.left > s(58, dpi) && r.bottom - r.top > s(18, dpi) {
                    let lbl = format!("{}  {}", ar.names[id as usize], format_bytes(ar.size[id as usize]));
                    unsafe {
                        self.txt(hdc, &lbl, &rc(r.left + s(5, dpi), r.top + s(2, dpi), r.right - s(4, dpi), r.top + s(18, dpi)), self.f_small, TEXT_PRIMARY, DT_LEFT);
                    }
                }
                let act = if ar.is_dir(id) { Action::Drill(id) } else { Action::OpenNode(id) };
                self.hits.push(Hit { r, a: act, tip: id });
            }

            // Draw Virtualized List
            let hdr_y = list_r.top + s(4, dpi);
            let rh = s(28, dpi);
            let c_act = list_r.right - s(130, dpi);
            let c_cnt = c_act - s(76, dpi);
            let c_pct = c_cnt - s(126, dpi);
            let c_sz = c_pct - s(92, dpi);
            unsafe {
                self.txt(hdc, "Tên thư mục / file", &rc(list_r.left + s(12, dpi), hdr_y, c_sz, hdr_y + s(22, dpi)), self.f_small, TEXT_SECONDARY, DT_LEFT);
                self.txt(hdc, "Dung lượng", &rc(c_sz, hdr_y, c_pct, hdr_y + s(22, dpi)), self.f_small, TEXT_SECONDARY, DT_RIGHT);
                self.txt(hdc, "Tỷ lệ", &rc(c_pct + s(10, dpi), hdr_y, c_cnt, hdr_y + s(22, dpi)), self.f_small, TEXT_SECONDARY, DT_LEFT);
                self.txt(hdc, "Files", &rc(c_cnt, hdr_y, c_act, hdr_y + s(22, dpi)), self.f_small, TEXT_SECONDARY, DT_RIGHT);
                self.txt(hdc, "Thao tác", &rc(c_act + s(10, dpi), hdr_y, list_r.right - s(8, dpi), hdr_y + s(22, dpi)), self.f_small, TEXT_SECONDARY, DT_LEFT);
            }
            let tbl_top = hdr_y + s(26, dpi);
            let vis = ((list_r.bottom - s(6, dpi) - tbl_top) / rh).max(1) as usize;
            self.max_scroll = kids.len().saturating_sub(vis) as i32;
            self.scroll = self.scroll.clamp(0, self.max_scroll);
            let parent_sz = ar.size[self.current_node as usize].max(1);

            for (k, &id) in kids.iter().skip(self.scroll as usize).take(vis).enumerate() {
                let y = tbl_top + (k as i32) * rh;
                let row_r = rc(list_r.left + s(4, dpi), y, list_r.right - s(4, dpi), y + rh);
                let is_dir = ar.is_dir(id);
                let sz = ar.size[id as usize];
                let pct = ((sz as f64 / parent_sz as f64) * 100.0).clamp(0.0, 100.0);
                if k % 2 == 1 {
                    unsafe { self.rbox(hdc, &row_r, s(3, dpi), self.br_stripe, None) };
                }
                let prefix = if is_dir { "▸ " } else { "  " };
                let name_lbl = format!("{prefix}{}", ar.names[id as usize]);
                let sz_lbl = format_bytes(sz);
                let cnt_lbl = format!("{}", ar.file_count[id as usize]);
                let act_main = if is_dir { Action::Drill(id) } else { Action::OpenNode(id) };
                unsafe {
                    self.txt(hdc, &name_lbl, &rc(list_r.left + s(10, dpi), y, c_sz - s(6, dpi), y + rh), if is_dir { self.f_bold } else { self.f_body }, if is_dir { ACCENT_SOFT } else { TEXT_PRIMARY }, DT_LEFT);
                    self.txt(hdc, &sz_lbl, &rc(c_sz, y, c_pct, y + rh), self.f_mono, TEXT_PRIMARY, DT_RIGHT);
                    let bar = rc(c_pct + s(10, dpi), y + s(10, dpi), c_cnt - s(10, dpi), y + rh - s(10, dpi));
                    self.rbox(hdc, &bar, s(4, dpi), self.br_track, None);
                    let bw = (((bar.right - bar.left) as f64) * pct / 100.0) as i32;
                    if bw > 0 {
                        self.rbox(hdc, &rc(bar.left, bar.top, bar.left + bw.max(4), bar.bottom), s(4, dpi), self.br_cats[(ar.cat(id) as usize).min(6)], None);
                    }
                    self.txt(hdc, &cnt_lbl, &rc(c_cnt, y, c_act - s(4, dpi), y + rh), self.f_mono, TEXT_SECONDARY, DT_RIGHT);
                }
                self.hits.push(Hit { r: rc(row_r.left, y, c_act, y + rh), a: act_main, tip: id });

                let bo = rc(c_act + s(8, dpi), y + s(4, dpi), c_act + s(58, dpi), y + rh - s(4, dpi));
                let bd = rc(bo.right + s(6, dpi), y + s(4, dpi), bo.right + s(52, dpi), y + rh - s(4, dpi));
                unsafe {
                    self.rbox(hdc, &bo, s(4, dpi), self.br_accent_tint, None);
                    self.txt(hdc, "Mở", &bo, self.f_small, ACCENT_SOFT, DT_CENTER);
                    self.rbox(hdc, &bd, s(4, dpi), self.br_rose_tint, None);
                    self.txt(hdc, "Xóa", &bd, self.f_small, ROSE_SOFT, DT_CENTER);
                }
                self.hits.push(Hit { r: bo, a: Action::OpenNode(id), tip: id });
                self.hits.push(Hit { r: bd, a: Action::DeleteNode(id), tip: id });
            }
            self.arena = Some(ar);
        } else {
            unsafe {
                self.txt(hdc, "Chọn một ổ đĩa ở thanh trên để bắt đầu phân tích dung lượng (0 WebView2).", &tm_r, self.f_heading, TEXT_MUTED, DT_CENTER);
            }
        }

        // Status Footer
        let foot = if self.hover_node != NO_NODE
            && let Some(ar) = &self.arena
        {
            format!("{}  —  {}  ({} files)", ar.build_path(self.hover_node), format_bytes(ar.size[self.hover_node as usize]), ar.file_count[self.hover_node as usize])
        } else {
            format!("Pure Rust + Win32 GDI (0 WebView2) · SoA Arena · First Frame {} µs", self.ff_us)
        };
        unsafe {
            self.txt(hdc, &foot, &rc(pad, ch - s(26, dpi), cw - pad, ch - s(4, dpi)), self.f_small, TEXT_MUTED, DT_LEFT);
            BitBlt(screen, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            if !mmi.is_null() {
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                unsafe { (*mmi).ptMinTrackSize.x = s(860, dpi); (*mmi).ptMinTrackSize.y = s(580, dpi); }
            }
            0
        }
        WM_PAINT => {
            let mut ps: windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT = unsafe { zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if let Some(app) = unsafe { get_app(hwnd) } { unsafe { app.paint(hdc) }; }
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_SIZE => { unsafe { InvalidateRect(hwnd, null(), 0) }; 0 }
        WM_DPICHANGED => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                app.dpi = (wp & 0xFFFF).max(96) as u32;
                let sug = lp as *const RECT;
                if !sug.is_null() {
                    let r = unsafe { *sug };
                    unsafe { MoveWindow(hwnd, r.left, r.top, r.right - r.left, r.bottom - r.top, 1) };
                }
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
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
                let hit = app.hits.iter().rev().find(|h| pt_in(&h.r, x, y));
                let next_a = hit.map(|h| h.a).unwrap_or(Action::None);
                let next_n = hit.map(|h| h.tip).unwrap_or(NO_NODE);
                if next_a != app.hover_action || next_n != app.hover_node {
                    app.hover_action = next_a;
                    app.hover_node = next_n;
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                app.tracking = false;
                app.hover_action = Action::None;
                app.hover_node = NO_NODE;
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if let Some(a) = app.hits.iter().rev().find(|h| pt_in(&h.r, x, y)).map(|h| h.a) {
                    app.handle_action(a);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let d = ((wp >> 16) & 0xFFFF) as i16 as i32;
                let step = if d > 0 { -3 } else { 3 };
                app.scroll = (app.scroll + step).clamp(0, app.max_scroll);
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_TIMER => {
            if wp == TIMER_PROGRESS { unsafe { InvalidateRect(hwnd, null(), 0) }; }
            0
        }
        WM_APP_SCAN_DONE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { KillTimer(hwnd, TIMER_PROGRESS) };
                if let Ok(mut slot) = app.pending_arena.lock()
                    && let Some(ar) = slot.take()
                {
                    app.status_msg = format!("Xong trong {} ms ({} files · {})", ar.elapsed_ms, ar.total_files, format_bytes(ar.size[0]));
                    app.arena = Some(ar);
                    app.current_node = 0;
                    app.scroll = 0;
                }
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_DESTROY => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                app.cancel_flag.store(true, Ordering::Release);
                unsafe {
                    if !app.bb_dc.is_null() {
                        SelectObject(app.bb_dc, app.bb_old as _);
                        DeleteObject(app.bb_bmp as _);
                        DeleteDC(app.bb_dc);
                    }
                    for f in [app.f_brand, app.f_heading, app.f_body, app.f_bold, app.f_small, app.f_mono] { DeleteObject(f as _); }
                    for b in [app.br_canvas, app.br_shell, app.br_card, app.br_stripe, app.br_hover, app.br_track, app.br_accent, app.br_accent_tint, app.br_rose_tint] { DeleteObject(b as _); }
                    for b in app.br_cats { DeleteObject(b as _); }
                    for p in [app.pen_border, app.pen_accent, app.pen_white] { DeleteObject(p as _); }
                }
            }
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
