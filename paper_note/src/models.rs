use crate::json_mini::{parse_json, push_json_str, JsonVal};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_sys::Win32::System::Time::FileTimeToSystemTime;

const WIN_TO_UNIX_EPOCH_100NS: u64 = 116_444_736_000_000_000;

/// Zero-crate Win32 native UTC Unix timestamp in milliseconds.
pub fn now_unix_ms() -> i64 {
    unsafe {
        let mut ft: FILETIME = std::mem::zeroed();
        GetSystemTimeAsFileTime(&mut ft);
        let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
        (ticks.saturating_sub(WIN_TO_UNIX_EPOCH_100NS) / 10_000) as i64
    }
}

/// Zero-crate relative / local clock timestamp formatter using Win32 FileTimeToSystemTime.
pub fn format_relative_time(ms: i64) -> String {
    let now = now_unix_ms();
    let diff = (now - ms).max(0);
    if diff < 60_000 {
        return "Vừa xong".to_string();
    }
    if diff < 3_600_000 {
        return format!("{} phút trước", diff / 60_000);
    }
    if diff < 86_400_000 {
        return format!("{} giờ trước", diff / 3_600_000);
    }
    unsafe {
        let ticks = (ms.max(0) as u64)
            .saturating_mul(10_000)
            .saturating_add(WIN_TO_UNIX_EPOCH_100NS);
        let utc_ft = FILETIME {
            dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut local_ft: FILETIME = std::mem::zeroed();
        let mut st: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToLocalFileTime(&utc_ft, &mut local_ft) != 0
            && FileTimeToSystemTime(&local_ft, &mut st) != 0
        {
            return format!(
                "{:02}/{:02} {:02}:{:02}",
                st.wDay, st.wMonth, st.wHour, st.wMinute
            );
        }
    }
    String::new()
}

#[derive(Debug, Clone)]
pub struct Note {
    pub id: String,
    pub rtf: String,
    pub rtf_loaded: bool,
    pub rtf_hash: u64,
    pub plain_text: String,
    pub title: String,
    pub custom_title: bool,
    pub theme: String,
    pub font_mode: String,
    pub pinned: bool,
    pub is_open: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Note {
    pub fn refresh_title(&mut self) {
        if self.custom_title {
            return;
        }
        let first = self
            .plain_text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        self.title = if first.is_empty() {
            "Ghi chú mới".to_string()
        } else {
            truncate_chars(first, 52)
        };
    }

    pub fn snippet(&self) -> String {
        let mut lines = self
            .plain_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty());
        let first = lines.next().unwrap_or("");
        let rest: String = lines.take(2).collect::<Vec<_>>().join(" · ");
        if !rest.is_empty() {
            truncate_chars(&rest, 95)
        } else if first.chars().count() > 52 {
            truncate_chars(first, 95)
        } else if first.is_empty() {
            "Ghi chú trống — bấm để bắt đầu viết...".to_string()
        } else {
            "Bấm để mở ghi chú...".to_string()
        }
    }

    pub fn char_count(&self) -> usize {
        self.plain_text.trim().chars().count()
    }

    fn from_json_val(v: &JsonVal) -> Option<Self> {
        let id = v.get("id")?.as_str()?.to_string();
        let inline_rtf = v.get("rtf").and_then(JsonVal::as_str);
        Some(Self {
            id,
            rtf: inline_rtf.unwrap_or("").to_string(),
            rtf_loaded: inline_rtf.is_some(),
            rtf_hash: crate::bin_codec::fnv1a_64(inline_rtf.unwrap_or("").as_bytes()),
            plain_text: v.get("plain_text").and_then(JsonVal::as_str).unwrap_or("").to_string(),
            title: v.get("title").and_then(JsonVal::as_str).unwrap_or("Ghi chú mới").to_string(),
            custom_title: v.get("custom_title").and_then(JsonVal::as_bool).unwrap_or(false),
            theme: v.get("theme").and_then(JsonVal::as_str).unwrap_or("paper").to_string(),
            font_mode: v.get("font_mode").and_then(JsonVal::as_str).unwrap_or("sans").to_string(),
            pinned: v.get("pinned").and_then(JsonVal::as_bool).unwrap_or(false),
            is_open: v.get("is_open").and_then(JsonVal::as_bool).unwrap_or(true),
            created_at: v.get("created_at").and_then(JsonVal::as_i64).unwrap_or(0),
            updated_at: v.get("updated_at").and_then(JsonVal::as_i64).unwrap_or(0),
        })
    }

    /// Writes ONLY lightweight metadata to index.json (RTF lives in dedicated O(1) notes/<id>.rtf!).
    fn write_index_json(&self, out: &mut String) {
        out.push_str("{\"id\":");
        push_json_str(out, &self.id);
        out.push_str(",\"plain_text\":");
        push_json_str(out, &self.plain_text);
        out.push_str(",\"title\":");
        push_json_str(out, &self.title);
        out.push_str(",\"custom_title\":");
        out.push_str(if self.custom_title { "true" } else { "false" });
        out.push_str(",\"theme\":");
        push_json_str(out, &self.theme);
        out.push_str(",\"font_mode\":");
        push_json_str(out, &self.font_mode);
        out.push_str(",\"pinned\":");
        out.push_str(if self.pinned { "true" } else { "false" });
        out.push_str(",\"is_open\":");
        out.push_str(if self.is_open { "true" } else { "false" });
        out.push_str(",\"created_at\":");
        out.push_str(&self.created_at.to_string());
        out.push_str(",\"updated_at\":");
        out.push_str(&self.updated_at.to_string());
        out.push('}');
    }
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

#[derive(Debug, Clone)]
pub struct StoreData {
    pub version: u32,
    pub notes: Vec<Note>,
    pub last_active_id: Option<String>,
    pub open_tab_ids: Vec<String>,
    pub default_theme: String,
    pub default_font_mode: String,
    pub win_x: Option<i32>,
    pub win_y: Option<i32>,
    pub win_w: i32,
    pub win_h: i32,
    pub win_pinned: bool,
}

impl Default for StoreData {
    fn default() -> Self {
        Self {
            version: 4,
            notes: Vec::new(),
            last_active_id: None,
            open_tab_ids: Vec::new(),
            default_theme: "paper".to_string(),
            default_font_mode: "sans".to_string(),
            win_x: None,
            win_y: None,
            win_w: 560,
            win_h: 500,
            win_pinned: false,
        }
    }
}

impl StoreData {
    pub fn from_json(raw: &str) -> Option<Self> {
        let root = parse_json(raw)?;
        let mut d = Self::default();
        if let Some(v) = root.get("version").and_then(JsonVal::as_i64) {
            d.version = v as u32;
        }
        if let Some(arr) = root.get("notes").and_then(JsonVal::as_arr) {
            d.notes = arr.iter().filter_map(Note::from_json_val).collect();
        }
        d.last_active_id = root
            .get("last_active_id")
            .and_then(JsonVal::as_str)
            .map(ToString::to_string);
        if let Some(arr) = root.get("open_tab_ids").and_then(JsonVal::as_arr) {
            d.open_tab_ids = arr
                .iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect();
        }
        if let Some(t) = root.get("default_theme").and_then(JsonVal::as_str) {
            d.default_theme = t.to_string();
        }
        if let Some(f) = root.get("default_font_mode").and_then(JsonVal::as_str) {
            d.default_font_mode = f.to_string();
        }
        d.win_x = root.get("win_x").and_then(JsonVal::as_i64).map(|n| n as i32);
        d.win_y = root.get("win_y").and_then(JsonVal::as_i64).map(|n| n as i32);
        if let Some(w) = root.get("win_w").and_then(JsonVal::as_i64) {
            d.win_w = w as i32;
        }
        if let Some(h) = root.get("win_h").and_then(JsonVal::as_i64) {
            d.win_h = h as i32;
        }
        d.win_pinned = root
            .get("win_pinned")
            .and_then(JsonVal::as_bool)
            .unwrap_or(false);
        Some(d)
    }

    pub fn to_index_json(&self) -> String {
        let mut out = String::with_capacity(512 + self.notes.len() * 192);
        out.push_str("{\"version\":4,\"last_active_id\":");
        match &self.last_active_id {
            Some(id) => push_json_str(&mut out, id),
            None => out.push_str("null"),
        }
        out.push_str(",\"open_tab_ids\":[");
        for (i, id) in self.open_tab_ids.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_json_str(&mut out, id);
        }
        out.push_str("],\"default_theme\":");
        push_json_str(&mut out, &self.default_theme);
        out.push_str(",\"default_font_mode\":");
        push_json_str(&mut out, &self.default_font_mode);
        out.push_str(",\"win_x\":");
        match self.win_x {
            Some(v) => out.push_str(&v.to_string()),
            None => out.push_str("null"),
        }
        out.push_str(",\"win_y\":");
        match self.win_y {
            Some(v) => out.push_str(&v.to_string()),
            None => out.push_str("null"),
        }
        out.push_str(",\"win_w\":");
        out.push_str(&self.win_w.to_string());
        out.push_str(",\"win_h\":");
        out.push_str(&self.win_h.to_string());
        out.push_str(",\"win_pinned\":");
        out.push_str(if self.win_pinned { "true" } else { "false" });
        out.push_str(",\"notes\":[");
        for (i, n) in self.notes.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            n.write_index_json(&mut out);
        }
        out.push_str("]}");
        out
    }
}
