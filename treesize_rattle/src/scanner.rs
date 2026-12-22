//! Data-Oriented Structure-of-Arrays (SoA) Disk Scanner using Win32 FindFirstFileExW
//! with FindExInfoBasic + FIND_FIRST_EX_LARGE_FETCH for maximum NTFS throughput.

use std::ffi::c_void;
use std::mem::{transmute, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::time::Instant;

use windows_sys::Win32::Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, WIN32_FIND_DATAW,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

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
unsafe fn cached_load(slot: &AtomicPtr<c_void>, dll: &str) -> *mut c_void {
    let cur = slot.load(Ordering::Acquire);
    if !cur.is_null() { return cur; }
    let w = to_wide(dll);
    let h = unsafe { LoadLibraryW(w.as_ptr()) };
    if !h.is_null() { slot.store(h as *mut c_void, Ordering::Release); }
    h as *mut c_void
}

pub unsafe fn apply_dark_chrome(hwnd: HWND, border_colorref: u32) {
    type FnDwm = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;
    let h = unsafe { cached_load(&H_DWMAPI, "dwmapi.dll") };
    if h.is_null() { return; }
    if let Some(p) = unsafe { GetProcAddress(h as _, b"DwmSetWindowAttribute\0".as_ptr()) } {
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

pub fn move_to_recycle_bin(path: &str) -> bool {
    #[repr(C)]
    struct ShFileOpW {
        hwnd: HWND,
        w_func: u32,
        p_from: *const u16,
        p_to: *const u16,
        f_flags: u16,
        f_any_aborted: i32,
        h_name_mappings: *mut c_void,
        lpsz_progress_title: *const u16,
    }
    type FnOp = unsafe extern "system" fn(*mut ShFileOpW) -> i32;
    let h = unsafe { cached_load(&H_SHELL32, "shell32.dll") };
    if h.is_null() { return false; }
    let Some(p) = (unsafe { GetProcAddress(h as _, b"SHFileOperationW\0".as_ptr()) }) else { return false };
    let f: FnOp = unsafe { transmute(p) };
    let mut from: Vec<u16> = path.encode_utf16().collect();
    from.push(0);
    from.push(0); // double-null terminated!
    let mut op = ShFileOpW {
        hwnd: null_mut(),
        w_func: 3, // FO_DELETE
        p_from: from.as_ptr(),
        p_to: std::ptr::null(),
        f_flags: 0x0040 | 0x0010 | 0x0400, // FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI
        f_any_aborted: 0,
        h_name_mappings: null_mut(),
        lpsz_progress_title: std::ptr::null(),
    };
    unsafe { f(&mut op) == 0 && op.f_any_aborted == 0 }
}

pub fn open_in_explorer(path: &str, is_dir: bool) {
    let arg = if is_dir { path.to_string() } else { format!("/select,{path}") };
    let _ = std::process::Command::new("explorer.exe").arg(arg).spawn();
}

// ---------- Category (3-bit packed into flags u8!) ----------
// bit 0: is_dir | bits 1..3: category (0..6) | bit 4: deleted
pub const CAT_CODE: u8 = 0;
pub const CAT_VIDEO: u8 = 1;
pub const CAT_IMAGE: u8 = 2;
pub const CAT_DOC: u8 = 3;
pub const CAT_ARCHIVE: u8 = 4;
pub const CAT_APP: u8 = 5;
pub const CAT_OTHER: u8 = 6;

#[inline]
pub fn cat_from_name(name: &str) -> u8 {
    let ext = name.rsplit('.').next().unwrap_or("");
    if ext.len() == name.len() {
        return CAT_OTHER;
    }
    let e = ext.to_ascii_lowercase();
    match e.as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "php" | "c" | "cpp" | "h"
        | "java" | "cs" | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "sql"
        | "md" | "lock" | "wasm" | "rlib" | "ps1" | "bat" => CAT_CODE,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "mp3" | "wav" | "flac" | "m4a" | "ogg" => CAT_VIDEO,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" | "psd" => CAT_IMAGE,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "csv" | "log" => CAT_DOC,
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "vhdx" | "vhd" | "jar" | "pack" => CAT_ARCHIVE,
        "exe" | "dll" | "msi" | "sys" | "pdb" | "lib" | "obj" | "bin" | "dat" | "pak"
        | "asar" | "db" | "sqlite" => CAT_APP,
        _ => CAT_OTHER,
    }
}

#[derive(Clone)]
pub struct DriveItem {
    pub path: String,
    pub letter: String,
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

pub fn list_drives() -> Vec<DriveItem> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 { continue; }
        let ch = (b'A' + i as u8) as char;
        let path = format!("{ch}:\\");
        let w = to_wide(&path);
        let dt = unsafe { GetDriveTypeW(w.as_ptr()) };
        if dt != 2 && dt != 3 && dt != 4 && dt != 6 { continue; }
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) } == 0 || total == 0 {
            continue;
        }
        out.push(DriveItem {
            path,
            letter: format!("{ch}:"),
            total,
            used: total.saturating_sub(free),
            free,
        });
    }
    out
}

/// Data-Oriented SoA Arena — compact, cache-friendly, zero HashMap.
pub struct DiskArena {
    pub root_path: String,
    pub parent: Vec<u32>,
    pub size: Vec<u64>,
    pub file_count: Vec<u32>,
    pub flags: Vec<u8>,
    pub names: Vec<String>,
    pub first_child: Vec<u32>, // linked-list of siblings (ZERO Vec<Vec<usize>> heap overhead!)
    pub next_sibling: Vec<u32>,
    pub elapsed_ms: u64,
    pub total_files: u64,
    pub total_dirs: u64,
}

pub const NO_NODE: u32 = u32::MAX;

impl DiskArena {
    pub fn new(root: &str) -> Self {
        let mut a = Self {
            root_path: root.to_string(),
            parent: Vec::with_capacity(4096),
            size: Vec::with_capacity(4096),
            file_count: Vec::with_capacity(4096),
            flags: Vec::with_capacity(4096),
            names: Vec::with_capacity(4096),
            first_child: Vec::with_capacity(4096),
            next_sibling: Vec::with_capacity(4096),
            elapsed_ms: 0,
            total_files: 0,
            total_dirs: 0,
        };
        a.push_node(NO_NODE, root.to_string(), true, CAT_OTHER, 0);
        a
    }

    #[inline]
    pub fn push_node(&mut self, parent: u32, name: String, is_dir: bool, cat: u8, sz: u64) -> u32 {
        let id = self.parent.len() as u32;
        let f = u8::from(is_dir) | ((cat & 0b111) << 1);
        self.parent.push(parent);
        self.size.push(sz);
        self.file_count.push(u32::from(!is_dir));
        self.flags.push(f);
        self.names.push(name);
        self.first_child.push(NO_NODE);
        self.next_sibling.push(NO_NODE);
        if parent != NO_NODE {
            let prev = self.first_child[parent as usize];
            self.next_sibling[id as usize] = prev;
            self.first_child[parent as usize] = id;
        }
        id
    }

    #[inline(always)]
    pub fn is_dir(&self, id: u32) -> bool { (self.flags[id as usize] & 1) != 0 }
    #[inline(always)]
    pub fn cat(&self, id: u32) -> u8 { (self.flags[id as usize] >> 1) & 0b111 }
    #[inline(always)]
    pub fn is_deleted(&self, id: u32) -> bool { (self.flags[id as usize] & 16) != 0 }

    pub fn children_sorted(&self, id: u32) -> Vec<u32> {
        let mut list = Vec::new();
        let mut cur = self.first_child[id as usize];
        while cur != NO_NODE {
            if !self.is_deleted(cur) {
                list.push(cur);
            }
            cur = self.next_sibling[cur as usize];
        }
        list.sort_unstable_by(|&a, &b| self.size[b as usize].cmp(&self.size[a as usize]));
        list
    }

    pub fn build_path(&self, id: u32) -> String {
        if id == 0 {
            return self.root_path.clone();
        }
        let mut segs = Vec::new();
        let mut cur = id;
        while cur != 0 && cur != NO_NODE {
            segs.push(self.names[cur as usize].as_str());
            cur = self.parent[cur as usize];
        }
        segs.reverse();
        let mut full = self.root_path.clone();
        for s in segs {
            if !full.ends_with('\\') && !full.ends_with('/') {
                full.push('\\');
            }
            full.push_str(s);
        }
        full
    }

    pub fn mark_deleted(&mut self, id: u32) {
        if id == 0 || id as usize >= self.flags.len() || self.is_deleted(id) {
            return;
        }
        let freed_sz = self.size[id as usize];
        let freed_files = self.file_count[id as usize];
        self.flags[id as usize] |= 16;
        let mut cur = self.parent[id as usize];
        while cur != NO_NODE {
            self.size[cur as usize] = self.size[cur as usize].saturating_sub(freed_sz);
            self.file_count[cur as usize] = self.file_count[cur as usize].saturating_sub(freed_files);
            cur = self.parent[cur as usize];
        }
    }
}

pub fn format_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = b as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else if f >= KB {
        format!("{:.0} KB", f / KB)
    } else {
        format!("{b} B")
    }
}

pub struct ScanCounters {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
}

impl ScanCounters {
    pub fn new() -> Self {
        Self { files: AtomicU64::new(0), dirs: AtomicU64::new(0), bytes: AtomicU64::new(0) }
    }
}

/// Fast iterative NTFS scan using FindFirstFileExW(FindExInfoBasic, FIND_FIRST_EX_LARGE_FETCH).
/// Skips reparse points/symlinks to prevent infinite loops.
pub fn scan_directory(root: &str, cancel: &AtomicBool, counters: &ScanCounters, max_nodes: usize) -> DiskArena {
    let t0 = Instant::now();
    let mut arena = DiskArena::new(root);
    let mut stack: Vec<(u32, String)> = vec![(0, root.to_string())];
    let mut pattern_buf = Vec::with_capacity(512);

    while let Some((dir_id, dir_path)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || arena.parent.len() >= max_nodes {
            break;
        }
        let mut pat = dir_path.clone();
        if !pat.ends_with('\\') { pat.push('\\'); }
        pat.push('*');
        to_wide_buf(&pat, &mut pattern_buf);

        let mut fdata: WIN32_FIND_DATAW = unsafe { zeroed() };
        let h: HANDLE = unsafe {
            FindFirstFileExW(
                pattern_buf.as_ptr(),
                FindExInfoBasic,
                (&mut fdata as *mut WIN32_FIND_DATAW).cast(),
                FindExSearchNameMatch,
                null_mut(),
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        if h == INVALID_HANDLE_VALUE {
            continue;
        }

        let mut dir_bytes = 0u64;
        let mut dir_files = 0u32;

        loop {
            let name_len = fdata.cFileName.iter().position(|&c| c == 0).unwrap_or(0);
            let slice = &fdata.cFileName[..name_len];
            let is_dot = name_len == 1 && slice[0] == b'.' as u16;
            let is_dotdot = name_len == 2 && slice[0] == b'.' as u16 && slice[1] == b'.' as u16;
            if !is_dot && !is_dotdot && name_len > 0 {
                let attrs = fdata.dwFileAttributes;
                if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
                    let name = String::from_utf16_lossy(slice);
                    if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                        let cid = arena.push_node(dir_id, name.clone(), true, CAT_OTHER, 0);
                        let mut sub = dir_path.clone();
                        if !sub.ends_with('\\') { sub.push('\\'); }
                        sub.push_str(&name);
                        stack.push((cid, sub));
                        counters.dirs.fetch_add(1, Ordering::Relaxed);
                        arena.total_dirs += 1;
                    } else {
                        let sz = ((fdata.nFileSizeHigh as u64) << 32) | (fdata.nFileSizeLow as u64);
                        let cat = cat_from_name(&name);
                        // Keep arena lean: store all files >= 64 KB or when arena < 60% full
                        if sz >= 65_536 || arena.parent.len() < (max_nodes * 3) / 5 {
                            arena.push_node(dir_id, name, false, cat, sz);
                        }
                        dir_bytes = dir_bytes.saturating_add(sz);
                        dir_files = dir_files.saturating_add(1);
                        counters.files.fetch_add(1, Ordering::Relaxed);
                        counters.bytes.fetch_add(sz, Ordering::Relaxed);
                        arena.total_files += 1;
                    }
                }
            }
            if unsafe { FindNextFileW(h, &mut fdata) } == 0 {
                break;
            }
        }
        unsafe { FindClose(h) };

        // Propagate direct files size/count upward immediately (O(depth))
        if dir_bytes > 0 || dir_files > 0 {
            let mut cur = dir_id;
            while cur != NO_NODE {
                arena.size[cur as usize] = arena.size[cur as usize].saturating_add(dir_bytes);
                arena.file_count[cur as usize] = arena.file_count[cur as usize].saturating_add(dir_files);
                cur = arena.parent[cur as usize];
            }
        }
    }

    arena.elapsed_ms = t0.elapsed().as_millis() as u64;
    arena
}
