use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreatePatternBrush, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBRUSH,
};

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub const fn unpack_rgb(c: u32) -> (u8, u8, u8) {
    ((c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8)
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct PaperTheme {
    pub id: &'static str,
    pub label: &'static str,
    pub bg: u32,
    pub header: u32,
    pub elevated: u32,
    pub hover: u32,
    pub pill_bg: u32,
    pub border: u32,
    pub divider: u32,
    pub ink: u32,
    pub ink_muted: u32,
    pub ink_subtle: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub danger: u32,
    pub danger_bg: u32,
    pub card_accent: u32,
    pub save_ok: u32,
    pub save_busy: u32,
}

pub const THEMES: &[PaperTheme] = &[
    // 0: Kindle Paperwhite Warm Matte Paper (Default)
    PaperTheme {
        id: "paper",
        label: "Giấy Kindle",
        bg: rgb(0xF5, 0xF1, 0xE8),
        header: rgb(0xEE, 0xE8, 0xDB),
        elevated: rgb(0xFA, 0xF7, 0xF1),
        hover: rgb(0xE4, 0xDD, 0xCE),
        pill_bg: rgb(0xE6, 0xDF, 0xD0),
        border: rgb(0xD6, 0xCE, 0xBE),
        divider: rgb(0xE1, 0xDA, 0xCB),
        ink: rgb(0x26, 0x23, 0x1F),
        ink_muted: rgb(0x63, 0x5B, 0x50),
        ink_subtle: rgb(0x82, 0x79, 0x6C),
        accent: rgb(0x3A, 0x34, 0x2C),
        accent_text: rgb(0xFA, 0xF7, 0xF1),
        danger: rgb(0xA6, 0x3A, 0x2B),
        danger_bg: rgb(0xF2, 0xDC, 0xD7),
        card_accent: rgb(0xC8, 0xBA, 0xA0),
        save_ok: rgb(0x46, 0x82, 0x5D),
        save_busy: rgb(0xB5, 0x80, 0x2C),
    },
    // 1: Warm Sepia Parchment
    PaperTheme {
        id: "sepia",
        label: "Giấy Ngà",
        bg: rgb(0xF3, 0xEB, 0xD8),
        header: rgb(0xE9, 0xDF, 0xC7),
        elevated: rgb(0xF8, 0xF2, 0xE4),
        hover: rgb(0xDF, 0xD3, 0xB8),
        pill_bg: rgb(0xE1, 0xD5, 0xBA),
        border: rgb(0xD2, 0xC4, 0xA6),
        divider: rgb(0xDD, 0xD1, 0xB6),
        ink: rgb(0x2B, 0x24, 0x1B),
        ink_muted: rgb(0x6A, 0x5D, 0x49),
        ink_subtle: rgb(0x88, 0x79, 0x63),
        accent: rgb(0x46, 0x37, 0x24),
        accent_text: rgb(0xFA, 0xF5, 0xE9),
        danger: rgb(0xA6, 0x3A, 0x2B),
        danger_bg: rgb(0xF0, 0xD6, 0xCE),
        card_accent: rgb(0xCF, 0xB4, 0x85),
        save_ok: rgb(0x46, 0x82, 0x5D),
        save_busy: rgb(0xB5, 0x80, 0x2C),
    },
    // 2: Soft Sage Paper (Upgraded from user screenshot's green note!)
    PaperTheme {
        id: "sage",
        label: "Xanh Dịu",
        bg: rgb(0xEA, 0xF0, 0xE6),
        header: rgb(0xDF, 0xE8, 0xD9),
        elevated: rgb(0xF3, 0xF7, 0xF0),
        hover: rgb(0xD3, 0xDF, 0xCC),
        pill_bg: rgb(0xD6, 0xE2, 0xCF),
        border: rgb(0xC2, 0xD1, 0xBA),
        divider: rgb(0xD1, 0xDD, 0xCA),
        ink: rgb(0x1F, 0x2A, 0x21),
        ink_muted: rgb(0x52, 0x63, 0x55),
        ink_subtle: rgb(0x70, 0x81, 0x73),
        accent: rgb(0x2C, 0x40, 0x30),
        accent_text: rgb(0xF4, 0xF8, 0xF1),
        danger: rgb(0xA6, 0x3A, 0x2B),
        danger_bg: rgb(0xEC, 0xD9, 0xD4),
        card_accent: rgb(0x94, 0xB3, 0x8F),
        save_ok: rgb(0x3B, 0x7B, 0x54),
        save_busy: rgb(0xB5, 0x80, 0x2C),
    },
    // 3: E-Ink Mist Slate
    PaperTheme {
        id: "mist",
        label: "Xám Sương",
        bg: rgb(0xEF, 0xF1, 0xF2),
        header: rgb(0xE4, 0xE7, 0xE9),
        elevated: rgb(0xF7, 0xF8, 0xF9),
        hover: rgb(0xD8, 0xDD, 0xE0),
        pill_bg: rgb(0xDB, 0xDF, 0xE2),
        border: rgb(0xC8, 0xCE, 0xD3),
        divider: rgb(0xD6, 0xDB, 0xDF),
        ink: rgb(0x22, 0x26, 0x2A),
        ink_muted: rgb(0x58, 0x60, 0x68),
        ink_subtle: rgb(0x76, 0x7F, 0x88),
        accent: rgb(0x2E, 0x36, 0x3E),
        accent_text: rgb(0xF7, 0xF8, 0xF9),
        danger: rgb(0xA6, 0x3A, 0x2B),
        danger_bg: rgb(0xF0, 0xDA, 0xD8),
        card_accent: rgb(0xA2, 0xAF, 0xBA),
        save_ok: rgb(0x46, 0x82, 0x5D),
        save_busy: rgb(0xB5, 0x80, 0x2C),
    },
    // 4: Warm Blush Paper
    PaperTheme {
        id: "blush",
        label: "Hồng Đất",
        bg: rgb(0xF5, 0xEC, 0xEA),
        header: rgb(0xEC, 0xE0, 0xDD),
        elevated: rgb(0xFA, 0xF4, 0xF2),
        hover: rgb(0xE2, 0xD2, 0xCE),
        pill_bg: rgb(0xE4, 0xD5, 0xD1),
        border: rgb(0xD5, 0xC2, 0xBD),
        divider: rgb(0xE0, 0xD0, 0xCC),
        ink: rgb(0x2D, 0x22, 0x21),
        ink_muted: rgb(0x6E, 0x5B, 0x58),
        ink_subtle: rgb(0x8C, 0x77, 0x74),
        accent: rgb(0x4A, 0x35, 0x33),
        accent_text: rgb(0xFA, 0xF4, 0xF2),
        danger: rgb(0xA6, 0x3A, 0x2B),
        danger_bg: rgb(0xF1, 0xD6, 0xD1),
        card_accent: rgb(0xCD, 0xA0, 0x99),
        save_ok: rgb(0x46, 0x82, 0x5D),
        save_busy: rgb(0xB5, 0x80, 0x2C),
    },
];

pub fn theme_by_id(id: &str) -> &'static PaperTheme {
    THEMES.iter().find(|t| t.id == id).unwrap_or(&THEMES[0])
}

#[derive(Debug, Clone, Copy)]
pub struct InkColor {
    pub name: &'static str,
    pub color: u32,
}

pub const INK_COLORS: &[InkColor] = &[
    InkColor { name: "Mặc định", color: rgb(0x26, 0x23, 0x1F) },
    InkColor { name: "Nâu mực", color: rgb(0x6E, 0x4B, 0x2A) },
    InkColor { name: "Đỏ gạch", color: rgb(0xA6, 0x3A, 0x2B) },
    InkColor { name: "Xanh lá", color: rgb(0x26, 0x5C, 0x42) },
    InkColor { name: "Xanh mực", color: rgb(0x24, 0x4F, 0x7A) },
    InkColor { name: "Tím mận", color: rgb(0x6B, 0x36, 0x69) },
];

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct HighlightColor {
    pub name: &'static str,
    pub color: Option<u32>,
}

pub const HIGHLIGHT_COLORS: &[HighlightColor] = &[
    HighlightColor { name: "Bỏ tô nền", color: None },
    HighlightColor { name: "Vàng ấm", color: Some(rgb(0xF4, 0xE0, 0x96)) },
    HighlightColor { name: "Xanh lá dịu", color: Some(rgb(0xCD, 0xE5, 0xC4)) },
    HighlightColor { name: "Hồng phấn", color: Some(rgb(0xF4, 0xCE, 0xC9)) },
    HighlightColor { name: "Xanh lam dịu", color: Some(rgb(0xCB, 0xE0, 0xF4)) },
];

#[derive(Debug, Clone, Copy)]
pub struct FontSizePreset {
    pub label: &'static str,
    pub px: i32,
    pub twips: i32, // 1 pt = 20 twips
}

pub const FONT_SIZES: &[FontSizePreset] = &[
    FontSizePreset { label: "Chữ nhỏ", px: 13, twips: 200 },      // 10pt
    FontSizePreset { label: "Vừa đọc", px: 15, twips: 230 },      // 11.5pt (Default)
    FontSizePreset { label: "Chữ lớn", px: 18, twips: 270 },      // 13.5pt
    FontSizePreset { label: "Tiêu đề nhỏ", px: 22, twips: 330 },  // 16.5pt
    FontSizePreset { label: "Tiêu đề lớn", px: 26, twips: 390 },  // 19.5pt
];

/// Generates a cached procedural 96x96 matte Kindle paper-grain GDI Pattern Brush.
/// Subtle warm paper fiber noise (±4 RGB) gives real tactile texture at 0% idle CPU.
pub unsafe fn create_paper_grain_brush(base_color: u32, strength: i32) -> HBRUSH {
    const SIZE: i32 = 64;
    let (br, bg, bb) = unpack_rgb(base_color);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [std::mem::zeroed()],
    };

    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let hdc = CreateCompatibleDC(std::ptr::null_mut());
    let hbmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);

    if !hbmp.is_null() && !bits.is_null() {
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                // Deterministic low-contrast organic paper fiber hash
                let mut h = ((x as u32).wrapping_mul(374761393))
                    .wrapping_add((y as u32).wrapping_mul(668265263));
                h = (h ^ (h >> 13)).wrapping_mul(1274126177);
                let n = ((h >> 24) as i32 % (strength * 2 + 1)) - strength;

                // Very subtle horizontal paper fiber micro-streak
                let fiber = if ((y.wrapping_mul(17) ^ x.wrapping_mul(3)) & 31) == 0 {
                    -2
                } else {
                    0
                };
                let delta = n + fiber;
                let r = (br as i32 + delta).clamp(0, 255) as u32;
                let g = (bg as i32 + delta).clamp(0, 255) as u32;
                let b = (bb as i32 + delta).clamp(0, 255) as u32;
                // DIB 32-bit is 0x00RRGGBB in little-endian memory (B, G, R, A)
                pixels[(y * SIZE + x) as usize] = (r << 16) | (g << 8) | b;
            }
        }
    }

    let brush = CreatePatternBrush(hbmp);
    if !hbmp.is_null() {
        DeleteObject(hbmp as _);
    }
    if !hdc.is_null() {
        DeleteDC(hdc);
    }
    brush
}
