use crate::startup::to_wide;
use crate::theme::{PaperTheme, FONT_SIZES};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, GetWindowLongPtrW, PostMessageW, SendMessageW,
    SetWindowLongPtrW, SetWindowTextW, ES_AUTOVSCROLL, ES_MULTILINE, ES_NOHIDESEL, ES_WANTRETURN,
    GWLP_USERDATA, GWLP_WNDPROC, WM_APP, WM_GETTEXT, WM_GETTEXTLENGTH, WM_KEYDOWN, WM_NCDESTROY,
    WM_USER, WS_CHILD, WS_VISIBLE, WS_VSCROLL,
};

// Official Microsoft Richedit.h constants & 4-byte packed ABI structs (pshpack4.h)
const EM_SETRECT: u32 = 0x00B3;
const EM_GETCHARFORMAT: u32 = WM_USER + 58;
const EM_GETPARAFORMAT: u32 = WM_USER + 61;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const EM_SETCHARFORMAT: u32 = WM_USER + 68;
const EM_SETEVENTMASK: u32 = WM_USER + 69;
const EM_SETPARAFORMAT: u32 = WM_USER + 71;
const EM_STREAMIN: u32 = WM_USER + 73;
const EM_STREAMOUT: u32 = WM_USER + 74;
const EM_SETUNDOLIMIT: u32 = WM_USER + 82;
const EM_SETTEXTMODE: u32 = WM_USER + 89;

pub const ENM_CHANGE: u32 = 0x0000_0001;
pub const ENM_SELCHANGE: u32 = 0x0008_0000;
pub const EN_SELCHANGE: u32 = 0x0702;

const TM_RICHTEXT: usize = 2;
const TM_MULTILEVELUNDO: usize = 4;

const SCF_SELECTION: usize = 0x0001;
const SCF_ALL: usize = 0x0004;
const SCF_DEFAULT: usize = 0x0000;
const SF_RTF: usize = 0x0002;

pub const CFM_BOLD: u32 = 0x0000_0001;
pub const CFM_ITALIC: u32 = 0x0000_0002;
pub const CFM_UNDERLINE: u32 = 0x0000_0004;
pub const CFM_STRIKEOUT: u32 = 0x0000_0008;
pub const CFM_SIZE: u32 = 0x8000_0000;
pub const CFM_COLOR: u32 = 0x4000_0000;
pub const CFM_FACE: u32 = 0x2000_0000;
pub const CFM_BACKCOLOR: u32 = 0x0400_0000;

pub const CFE_BOLD: u32 = 0x0001;
pub const CFE_ITALIC: u32 = 0x0002;
pub const CFE_UNDERLINE: u32 = 0x0004;
pub const CFE_STRIKEOUT: u32 = 0x0008;
pub const CFE_AUTOCOLOR: u32 = 0x4000_0000;
pub const CFE_AUTOBACKCOLOR: u32 = 0x0400_0000;

const PFM_NUMBERING: u32 = 0x0000_0020;
const PFM_SPACEAFTER: u32 = 0x0000_0080;
const PFM_LINESPACING: u32 = 0x0000_0100;
const PFN_BULLET: u16 = 0x0001;

#[repr(C, packed(4))]
struct CharFormat2W {
    cb_size: u32,
    dw_mask: u32,
    dw_effects: u32,
    y_height: i32,
    y_offset: i32,
    cr_text_color: u32,
    b_char_set: u8,
    b_pitch_and_family: u8,
    sz_face_name: [u16; 32],
    w_weight: u16,
    s_spacing: i16,
    cr_back_color: u32,
    lcid: u32,
    dw_reserved: u32,
    s_style: i16,
    w_kerning: u16,
    b_underline_type: u8,
    b_animation: u8,
    b_rev_author: u8,
    b_underline_color: u8,
}

#[repr(C, packed(4))]
struct ParaFormat2 {
    cb_size: u32,
    dw_mask: u32,
    w_numbering: u16,
    w_effects: u16,
    dx_start_indent: i32,
    dx_right_indent: i32,
    dx_offset: i32,
    w_alignment: u16,
    c_tab_count: i16,
    rgx_tabs: [i32; 32],
    dy_space_before: i32,
    dy_space_after: i32,
    dy_line_spacing: i32,
    s_style: i16,
    b_line_spacing_rule: u8,
    b_outline_level: u8,
    w_shading_weight: u16,
    w_shading_style: u16,
    w_numbering_start: u16,
    w_numbering_style: u16,
    w_numbering_tab: u16,
    w_border_space: u16,
    w_border_width: u16,
    w_borders: u16,
}

#[repr(C, packed(4))]
struct EditStream {
    dw_cookie: usize,
    dw_error: u32,
    pfn_callback: Option<unsafe extern "system" fn(usize, *mut u8, i32, *mut i32) -> u32>,
}

// Compile-time ABI size assertions against Richedit.h
const _: () = assert!(std::mem::size_of::<CharFormat2W>() == 116);
const _: () = assert!(std::mem::size_of::<ParaFormat2>() == 188);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<EditStream>() == 20);

// Custom messages posted from RichEdit subclass to parent Sticky window
pub const WM_APP_SHORTCUT_NEW: u32 = WM_APP + 20;
pub const WM_APP_SHORTCUT_LIST: u32 = WM_APP + 21;
pub const WM_APP_SHORTCUT_PIN: u32 = WM_APP + 22;
pub const WM_APP_SHORTCUT_SAVE: u32 = WM_APP + 23;
pub const WM_APP_FMT_CHANGED: u32 = WM_APP + 24;
pub const WM_APP_SHORTCUT_CLOSE_TAB: u32 = WM_APP + 25;
pub const WM_APP_SHORTCUT_CYCLE_TAB: u32 = WM_APP + 26; // wParam: 1 = next, 0 = prev

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default)]
pub struct SelectionFormat {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub bullet: bool,
    pub color: u32,
    pub size_px: i32,
}

pub unsafe fn load_richedit_library() {
    let dll = to_wide("Msftedit.dll");
    let _ = LoadLibraryW(dll.as_ptr());
}

struct SubclassData {
    orig_proc: isize,
    parent: HWND,
}

pub unsafe fn create_richedit(parent: HWND, ctrl_id: isize, x: i32, y: i32, w: i32, h: i32) -> HWND {
    let cls = to_wide("RICHEDIT50W");
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        std::ptr::null(),
        WS_CHILD
            | WS_VISIBLE
            | WS_VSCROLL
            | (ES_MULTILINE as u32)
            | (ES_AUTOVSCROLL as u32)
            | (ES_WANTRETURN as u32)
            | (ES_NOHIDESEL as u32),
        x,
        y,
        w,
        h,
        parent,
        ctrl_id as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );

    SendMessageW(
        hwnd,
        EM_SETTEXTMODE,
        TM_RICHTEXT | TM_MULTILEVELUNDO,
        0,
    );
    SendMessageW(hwnd, EM_SETUNDOLIMIT, 120, 0);
    SendMessageW(
        hwnd,
        EM_SETEVENTMASK,
        0,
        (ENM_CHANGE | ENM_SELCHANGE) as LPARAM,
    );

    let orig = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
    let data = Box::new(SubclassData {
        orig_proc: orig,
        parent,
    });
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(data) as isize);
    SetWindowLongPtrW(
        hwnd,
        GWLP_WNDPROC,
        richedit_subclass_proc as *const () as isize,
    );

    hwnd
}

unsafe extern "system" fn richedit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SubclassData;
    if ptr.is_null() {
        return 0;
    }
    let data = &*ptr;

    if msg == WM_KEYDOWN {
        let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
        let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
        let vk = wparam as u32;

        if ctrl {
            match vk {
                0x42 => {
                    toggle_effect(hwnd, CFM_BOLD, CFE_BOLD);
                    PostMessageW(data.parent, WM_APP_FMT_CHANGED, 0, 0);
                    return 0;
                }
                0x49 => {
                    toggle_effect(hwnd, CFM_ITALIC, CFE_ITALIC);
                    PostMessageW(data.parent, WM_APP_FMT_CHANGED, 0, 0);
                    return 0;
                }
                0x55 => {
                    toggle_effect(hwnd, CFM_UNDERLINE, CFE_UNDERLINE);
                    PostMessageW(data.parent, WM_APP_FMT_CHANGED, 0, 0);
                    return 0;
                }
                0x58 if shift => {
                    toggle_effect(hwnd, CFM_STRIKEOUT, CFE_STRIKEOUT);
                    PostMessageW(data.parent, WM_APP_FMT_CHANGED, 0, 0);
                    return 0;
                }
                0xDB => {
                    step_font_size(hwnd, -1);
                    PostMessageW(data.parent, WM_APP_FMT_CHANGED, 0, 0);
                    return 0;
                }
                0xDD => {
                    step_font_size(hwnd, 1);
                    PostMessageW(data.parent, WM_APP_FMT_CHANGED, 0, 0);
                    return 0;
                }
                0x4E | 0x54 => {
                    // Ctrl+N or Ctrl+T -> New Tab
                    PostMessageW(data.parent, WM_APP_SHORTCUT_NEW, 0, 0);
                    return 0;
                }
                0x57 => {
                    // Ctrl+W -> Close current Tab
                    PostMessageW(data.parent, WM_APP_SHORTCUT_CLOSE_TAB, 0, 0);
                    return 0;
                }
                0x09 => {
                    // Ctrl+Tab / Ctrl+Shift+Tab -> Cycle tabs
                    PostMessageW(
                        data.parent,
                        WM_APP_SHORTCUT_CYCLE_TAB,
                        if shift { 0 } else { 1 },
                        0,
                    );
                    return 0;
                }
                0x4C => {
                    PostMessageW(data.parent, WM_APP_SHORTCUT_LIST, 0, 0);
                    return 0;
                }
                0x50 => {
                    PostMessageW(data.parent, WM_APP_SHORTCUT_PIN, 0, 0);
                    return 0;
                }
                0x53 => {
                    PostMessageW(data.parent, WM_APP_SHORTCUT_SAVE, 0, 0);
                    return 0;
                }
                _ => {}
            }
        }
    }

    let orig: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(data.orig_proc);

    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let res = CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam);
        drop(Box::from_raw(ptr));
        return res;
    }

    CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam)
}

pub unsafe fn set_editor_margins(hwnd: HWND, width: i32, height: i32, pad_x: i32, pad_y: i32) {
    let rc = RECT {
        left: pad_x,
        top: pad_y,
        right: (width - pad_x).max(pad_x + 40),
        bottom: (height - pad_y).max(pad_y + 40),
    };
    SendMessageW(hwnd, EM_SETRECT, 0, &rc as *const RECT as LPARAM);
}

pub unsafe fn apply_paper_style(hwnd: HWND, theme: &PaperTheme, font_mode: &str, apply_face_all: bool) {
    SendMessageW(hwnd, EM_SETBKGNDCOLOR, 0, theme.bg as LPARAM);

    let face = if font_mode == "serif" {
        "Georgia"
    } else {
        "Segoe UI"
    };

    let mut cf: CharFormat2W = std::mem::zeroed();
    cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    cf.dw_mask = CFM_FACE | CFM_SIZE | CFM_COLOR;
    cf.y_height = 230;
    cf.cr_text_color = theme.ink;
    cf.dw_effects = 0;
    let mut name_buf = [0u16; 32];
    copy_face_name(&mut name_buf, face);
    cf.sz_face_name = name_buf;

    SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_DEFAULT, &cf as *const _ as LPARAM);

    if apply_face_all {
        let mut cf_face: CharFormat2W = std::mem::zeroed();
        cf_face.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
        cf_face.dw_mask = CFM_FACE;
        cf_face.sz_face_name = name_buf;
        SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_ALL, &cf_face as *const _ as LPARAM);
    }

    let mut pf: ParaFormat2 = std::mem::zeroed();
    pf.cb_size = std::mem::size_of::<ParaFormat2>() as u32;
    pf.dw_mask = PFM_LINESPACING | PFM_SPACEAFTER;
    pf.b_line_spacing_rule = 5;
    pf.dy_line_spacing = 27;
    pf.dy_space_after = 60;
    SendMessageW(hwnd, EM_SETPARAFORMAT, 0, &pf as *const _ as LPARAM);
}

fn copy_face_name(dst: &mut [u16; 32], face: &str) {
    dst.fill(0);
    for (i, ch) in face.encode_utf16().take(31).enumerate() {
        dst[i] = ch;
    }
}

pub unsafe fn toggle_effect(hwnd: HWND, mask: u32, effect: u32) {
    let mut cur: CharFormat2W = std::mem::zeroed();
    cur.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    SendMessageW(hwnd, EM_GETCHARFORMAT, SCF_SELECTION, &mut cur as *mut _ as LPARAM);

    let is_on = (cur.dw_mask & mask) != 0 && (cur.dw_effects & effect) != 0;

    let mut next: CharFormat2W = std::mem::zeroed();
    next.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    next.dw_mask = mask;
    next.dw_effects = if is_on { 0 } else { effect };
    SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_SELECTION, &next as *const _ as LPARAM);
}

pub unsafe fn set_selection_color(hwnd: HWND, color: u32) {
    let mut cf: CharFormat2W = std::mem::zeroed();
    cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    cf.dw_mask = CFM_COLOR;
    cf.dw_effects = 0;
    cf.cr_text_color = color;
    SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as LPARAM);
}

pub unsafe fn set_selection_highlight(hwnd: HWND, color: Option<u32>) {
    let mut cf: CharFormat2W = std::mem::zeroed();
    cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    cf.dw_mask = CFM_BACKCOLOR;
    match color {
        Some(c) => {
            cf.dw_effects = 0;
            cf.cr_back_color = c;
        }
        None => {
            cf.dw_effects = CFE_AUTOBACKCOLOR;
        }
    }
    SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as LPARAM);
}

pub unsafe fn set_selection_size_twips(hwnd: HWND, twips: i32) {
    let mut cf: CharFormat2W = std::mem::zeroed();
    cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    cf.dw_mask = CFM_SIZE;
    cf.y_height = twips;
    SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as LPARAM);
}

pub unsafe fn step_font_size(hwnd: HWND, delta: i32) {
    let cur = query_selection_format(hwnd, 0);
    let idx = FONT_SIZES
        .iter()
        .position(|p| p.px >= cur.size_px)
        .unwrap_or(1) as i32;
    let next_idx = (idx + delta).clamp(0, (FONT_SIZES.len() - 1) as i32) as usize;
    set_selection_size_twips(hwnd, FONT_SIZES[next_idx].twips);
}

pub unsafe fn toggle_bullet_list(hwnd: HWND) {
    let mut pf: ParaFormat2 = std::mem::zeroed();
    pf.cb_size = std::mem::size_of::<ParaFormat2>() as u32;
    SendMessageW(hwnd, EM_GETPARAFORMAT, 0, &mut pf as *mut _ as LPARAM);

    let is_bullet = pf.w_numbering == PFN_BULLET;
    let mut next: ParaFormat2 = std::mem::zeroed();
    next.cb_size = std::mem::size_of::<ParaFormat2>() as u32;
    next.dw_mask = PFM_NUMBERING;
    next.w_numbering = if is_bullet { 0 } else { PFN_BULLET };
    SendMessageW(hwnd, EM_SETPARAFORMAT, 0, &next as *const _ as LPARAM);
}

pub unsafe fn clear_selection_formatting(hwnd: HWND, default_ink: u32) {
    let mut cf: CharFormat2W = std::mem::zeroed();
    cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    cf.dw_mask = CFM_BOLD
        | CFM_ITALIC
        | CFM_UNDERLINE
        | CFM_STRIKEOUT
        | CFM_COLOR
        | CFM_BACKCOLOR
        | CFM_SIZE;
    cf.dw_effects = CFE_AUTOBACKCOLOR;
    cf.cr_text_color = default_ink;
    cf.y_height = 230;
    SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as LPARAM);
}

pub unsafe fn query_selection_format(hwnd: HWND, fallback_ink: u32) -> SelectionFormat {
    let mut cf: CharFormat2W = std::mem::zeroed();
    cf.cb_size = std::mem::size_of::<CharFormat2W>() as u32;
    SendMessageW(hwnd, EM_GETCHARFORMAT, SCF_SELECTION, &mut cf as *mut _ as LPARAM);

    let mut pf: ParaFormat2 = std::mem::zeroed();
    pf.cb_size = std::mem::size_of::<ParaFormat2>() as u32;
    SendMessageW(hwnd, EM_GETPARAFORMAT, 0, &mut pf as *mut _ as LPARAM);

    let y_h = cf.y_height;
    let approx_px = ((y_h as f32 / 20.0) * (96.0 / 72.0)).round() as i32;
    let snapped_px = FONT_SIZES
        .iter()
        .min_by_key(|p| (p.px - approx_px).abs())
        .map(|p| p.px)
        .unwrap_or(15);

    let mask = cf.dw_mask;
    let eff = cf.dw_effects;
    let color = if (eff & CFE_AUTOCOLOR) != 0 {
        fallback_ink
    } else {
        cf.cr_text_color
    };

    SelectionFormat {
        bold: (mask & CFM_BOLD) != 0 && (eff & CFE_BOLD) != 0,
        italic: (mask & CFM_ITALIC) != 0 && (eff & CFE_ITALIC) != 0,
        underline: (mask & CFM_UNDERLINE) != 0 && (eff & CFE_UNDERLINE) != 0,
        strike: (mask & CFM_STRIKEOUT) != 0 && (eff & CFE_STRIKEOUT) != 0,
        bullet: pf.w_numbering == PFN_BULLET,
        color,
        size_px: if y_h > 0 { snapped_px } else { 15 },
    }
}

pub unsafe fn set_plain_text(hwnd: HWND, text: &str) {
    let wide = to_wide(text);
    SetWindowTextW(hwnd, wide.as_ptr());
}

pub unsafe fn get_plain_text(hwnd: HWND) -> String {
    let len = SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0) as usize;
    if len == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len + 2];
    let copied = SendMessageW(hwnd, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as LPARAM) as usize;
    String::from_utf16_lossy(&buf[..copied.min(buf.len())])
}

unsafe extern "system" fn stream_out_cb(
    cookie: usize,
    pb_buff: *mut u8,
    cb: i32,
    pcb: *mut i32,
) -> u32 {
    if cookie == 0 || pb_buff.is_null() || cb <= 0 {
        if !pcb.is_null() {
            *pcb = 0;
        }
        return 0;
    }
    let out = &mut *(cookie as *mut Vec<u8>);
    let slice = std::slice::from_raw_parts(pb_buff, cb as usize);
    out.extend_from_slice(slice);
    if !pcb.is_null() {
        *pcb = cb;
    }
    0
}

pub unsafe fn stream_out_rtf(hwnd: HWND) -> String {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut es = EditStream {
        dw_cookie: (&mut buf as *mut Vec<u8>) as usize,
        dw_error: 0,
        pfn_callback: Some(stream_out_cb),
    };
    SendMessageW(hwnd, EM_STREAMOUT, SF_RTF, &mut es as *mut _ as LPARAM);
    String::from_utf8_lossy(&buf).into_owned()
}

struct StreamInState<'a> {
    data: &'a [u8],
    offset: usize,
}

unsafe extern "system" fn stream_in_cb(
    cookie: usize,
    pb_buff: *mut u8,
    cb: i32,
    pcb: *mut i32,
) -> u32 {
    if cookie == 0 || pb_buff.is_null() || cb <= 0 {
        if !pcb.is_null() {
            *pcb = 0;
        }
        return 0;
    }
    let st = &mut *(cookie as *mut StreamInState);
    let remain = st.data.len().saturating_sub(st.offset);
    let to_copy = remain.min(cb as usize);
    if to_copy > 0 {
        std::ptr::copy_nonoverlapping(st.data.as_ptr().add(st.offset), pb_buff, to_copy);
        st.offset += to_copy;
    }
    if !pcb.is_null() {
        *pcb = to_copy as i32;
    }
    0
}

pub unsafe fn stream_in_rtf(hwnd: HWND, rtf: &str) {
    let mut st = StreamInState {
        data: rtf.as_bytes(),
        offset: 0,
    };
    let mut es = EditStream {
        dw_cookie: (&mut st as *mut StreamInState) as usize,
        dw_error: 0,
        pfn_callback: Some(stream_in_cb),
    };
    SendMessageW(hwnd, EM_STREAMIN, SF_RTF, &mut es as *mut _ as LPARAM);
}
