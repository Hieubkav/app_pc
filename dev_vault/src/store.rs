//! Sharded Bit-Packed Binary Vault (`index.dvb` + `shards/<bucket>/<id>.dv`)
//! + 64-bit FNV-1a dirty-check + Async Coalescing Background Writer (0ms UI block, atomic replace, sync_all on exit)
//! + One-time automatic migration from `E:\mini-app\dev_vault.db` via dynamic `winsqlite3.dll` (ZERO bundled SQLite!).

use std::ffi::{CStr, c_char, c_int, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::mem::transmute;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::win_clip::{local_timestamp, local_unix_like_id, to_wide};

pub const LEGACY_SQLITE_PATH: &str = r"E:\mini-app\dev_vault.db";
pub const VAULT_DIR: &str = r"E:\mini-app\dev_vault_bin";
const INDEX_MAGIC: &[u8; 4] = b"DVB2";
const SHARD_MAGIC: &[u8; 4] = b"DVS2";
const FORMAT_VER: u8 = 1;

// Bit-packed u8 flags per item:
// bit 0: is_prompt (0 = Command, 1 = Prompt)
// bit 1: is_favorite
// bit 2: has_variables (<var> or [var])
pub const FLAG_PROMPT: u8 = 0;
pub const FLAG_FAVORITE: u8 = 1;
pub const FLAG_HAS_VARS: u8 = 2;

#[inline(always)]
pub const fn get_bit(mask: u8, bit: u8) -> bool {
    ((mask >> bit) & 1) != 0
}

#[inline(always)]
pub const fn set_bit(mask: u8, bit: u8, val: bool) -> u8 {
    if val {
        mask | (1u8 << bit)
    } else {
        mask & !(1u8 << bit)
    }
}

#[inline]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[derive(Debug, Clone)]
pub struct VaultEntry {
    pub id: String,
    pub flags: u8,
    pub content_hash: u64,
    pub title: String,
    pub category: String,
    pub description: String,
    pub preview: String,
    pub updated_at: String,
    pub created_at: String,
    pub search_lower: String,
    /// Loaded lazily from shard file (cached in memory once opened/edited).
    pub body: Option<String>,
}

impl VaultEntry {
    #[inline]
    pub const fn is_prompt(&self) -> bool {
        get_bit(self.flags, FLAG_PROMPT)
    }
    #[inline]
    pub const fn is_favorite(&self) -> bool {
        get_bit(self.flags, FLAG_FAVORITE)
    }
    #[inline]
    pub const fn has_vars(&self) -> bool {
        get_bit(self.flags, FLAG_HAS_VARS)
    }
    #[inline]
    pub fn toggle_favorite(&mut self) {
        self.flags ^= 1u8 << FLAG_FAVORITE;
    }
    pub fn rebuild_search_and_preview(&mut self, body_text: &str) {
        let mut s = String::with_capacity(self.title.len() + self.category.len() + self.description.len() + 64);
        s.push_str(&self.title);
        s.push(' ');
        s.push_str(&self.category);
        s.push(' ');
        s.push_str(&self.description);
        s.push(' ');
        // Index first 200 chars of body for ultra-fast search without loading shards
        for ch in body_text.chars().take(200) {
            s.push(ch);
        }
        self.search_lower = s.to_ascii_lowercase();
        let single_line: String = body_text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .chars()
            .take(96)
            .collect();
        self.preview = single_line;
        self.flags = set_bit(self.flags, FLAG_HAS_VARS, !extract_variables(body_text).is_empty());
        self.content_hash = fnv1a_64(body_text.as_bytes());
    }
}

pub fn extract_variables(text: &str) -> Vec<String> {
    let mut vars = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        if open == '<' || open == '[' {
            let close = if open == '<' { '>' } else { ']' };
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let name: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let trimmed = name.trim();
                if !trimmed.is_empty()
                    && trimmed.len() <= 40
                    && !trimmed.contains('\n')
                    && !vars.iter().any(|v| v == trimmed)
                {
                    vars.push(trimmed.to_string());
                }
                i += rel_end + 2;
                continue;
            }
        }
        i += 1;
    }
    vars
}

pub fn resolve_variables(raw: &str, pairs: &[(String, String)]) -> String {
    let mut out = raw.to_string();
    for (k, v) in pairs {
        let rep = if v.trim().is_empty() {
            format!("<{k}>")
        } else {
            v.clone()
        };
        out = out
            .replace(&format!("<{k}>"), &rep)
            .replace(&format!("[{k}]"), &rep);
    }
    out
}

pub fn vault_dir() -> PathBuf {
    PathBuf::from(VAULT_DIR)
}

pub fn index_path() -> PathBuf {
    vault_dir().join("index.dvb")
}

fn shard_path_for(id: &str) -> PathBuf {
    let h = fnv1a_64(id.as_bytes());
    let bucket = format!("{:02x}", (h & 0xFF) as u8);
    let safe_id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    vault_dir().join("shards").join(bucket).join(format!("{safe_id}.dv"))
}

// ---------- Bit-Packed Binary Codec ----------

#[inline]
fn push_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(b);
}

#[inline]
fn read_u8(src: &[u8], pos: &mut usize) -> Option<u8> {
    let v = *src.get(*pos)?;
    *pos += 1;
    Some(v)
}

#[inline]
fn read_u32(src: &[u8], pos: &mut usize) -> Option<u32> {
    let end = pos.checked_add(4)?;
    let s = src.get(*pos..end)?;
    *pos = end;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn read_u64(src: &[u8], pos: &mut usize) -> Option<u64> {
    let end = pos.checked_add(8)?;
    let s = src.get(*pos..end)?;
    *pos = end;
    Some(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

#[inline]
fn read_str(src: &[u8], pos: &mut usize) -> Option<String> {
    let len = read_u32(src, pos)? as usize;
    let end = pos.checked_add(len)?;
    let s = src.get(*pos..end)?;
    *pos = end;
    std::str::from_utf8(s).ok().map(ToString::to_string)
}

pub fn encode_index(entries: &[VaultEntry], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(32 + entries.len() * 140);
    out.extend_from_slice(INDEX_MAGIC);
    out.push(FORMAT_VER);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        out.push(e.flags);
        out.extend_from_slice(&e.content_hash.to_le_bytes());
        push_str(out, &e.id);
        push_str(out, &e.title);
        push_str(out, &e.category);
        push_str(out, &e.description);
        push_str(out, &e.preview);
        push_str(out, &e.created_at);
        push_str(out, &e.updated_at);
        push_str(out, &e.search_lower);
    }
}

pub fn decode_index(src: &[u8]) -> Option<Vec<VaultEntry>> {
    if src.len() < 9 || &src[0..4] != INDEX_MAGIC || src[4] != FORMAT_VER {
        return None;
    }
    let mut pos = 5;
    let count = read_u32(src, &mut pos)? as usize;
    if count > 200_000 {
        return None;
    }
    let mut list = Vec::with_capacity(count);
    for _ in 0..count {
        let flags = read_u8(src, &mut pos)?;
        let content_hash = read_u64(src, &mut pos)?;
        let id = read_str(src, &mut pos)?;
        let title = read_str(src, &mut pos)?;
        let category = read_str(src, &mut pos)?;
        let description = read_str(src, &mut pos)?;
        let preview = read_str(src, &mut pos)?;
        let created_at = read_str(src, &mut pos)?;
        let updated_at = read_str(src, &mut pos)?;
        let search_lower = read_str(src, &mut pos)?;
        list.push(VaultEntry {
            id,
            flags,
            content_hash,
            title,
            category,
            description,
            preview,
            updated_at,
            created_at,
            search_lower,
            body: None,
        });
    }
    Some(list)
}

fn encode_shard(hash: u64, body: &str) -> Vec<u8> {
    let b = body.as_bytes();
    let mut out = Vec::with_capacity(17 + b.len());
    out.extend_from_slice(SHARD_MAGIC);
    out.push(FORMAT_VER);
    out.extend_from_slice(&hash.to_le_bytes());
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(b);
    out
}

fn decode_shard(src: &[u8]) -> Option<String> {
    if src.len() < 17 || &src[0..4] != SHARD_MAGIC || src[4] != FORMAT_VER {
        return None;
    }
    let len = u32::from_le_bytes([src[13], src[14], src[15], src[16]]) as usize;
    let slice = src.get(17..17 + len)?;
    std::str::from_utf8(slice).ok().map(ToString::to_string)
}

fn atomic_replace(target: &Path, bytes: &[u8], sync_disk: bool) {
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = target.with_extension("tmp");
    if let Ok(mut f) = File::create(&tmp)
        && f.write_all(bytes).is_ok()
    {
        if sync_disk {
            let _ = f.sync_all();
        }
        drop(f);
        let src_w = to_wide(&tmp.to_string_lossy());
        let dst_w = to_wide(&target.to_string_lossy());
        unsafe {
            let _ = MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_REPLACE_EXISTING);
        }
    }
}

pub fn load_body_lazy(entry: &mut VaultEntry) -> &str {
    if entry.body.is_none() {
        let p = shard_path_for(&entry.id);
        let text = fs::read(p)
            .ok()
            .and_then(|b| decode_shard(&b))
            .unwrap_or_else(|| entry.preview.clone());
        entry.body = Some(text);
    }
    entry.body.as_deref().unwrap_or("")
}

pub fn sort_entries(entries: &mut [VaultEntry]) {
    entries.sort_unstable_by(|a, b| {
        b.is_favorite()
            .cmp(&a.is_favorite())
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{:x}", local_unix_like_id())
}

pub fn load_or_migrate_vault() -> (Vec<VaultEntry>, u64) {
    let idx = index_path();
    if let Ok(raw) = fs::read(&idx)
        && let Some(mut entries) = decode_index(&raw)
    {
        sort_entries(&mut entries);
        return (entries, fnv1a_64(&raw));
    }

    // One-time seamless migration from legacy SQLite via Windows built-in winsqlite3.dll!
    let mut migrated = migrate_from_winsqlite(Path::new(LEGACY_SQLITE_PATH));
    if migrated.is_empty() {
        // Seed one helpful starter item if no DB exists
        let mut e = VaultEntry {
            id: new_id("cmd"),
            flags: 0,
            content_hash: 0,
            title: "Kiểm tra RAM & CPU tiến trình".into(),
            category: "System".into(),
            description: "Liệt kê Top 15 tiến trình ăn Private RAM cao nhất".into(),
            preview: String::new(),
            updated_at: local_timestamp(),
            created_at: local_timestamp(),
            search_lower: String::new(),
            body: Some("Get-Process | Sort-Object PrivateMemorySize64 -Descending | Select-Object -First <top> Name, Id, @{N='Priv_MB';E={[math]::Round($_.PrivateMemorySize64/1MB,1)}}".into()),
        };
        let b = e.body.clone().unwrap_or_default();
        e.rebuild_search_and_preview(&b);
        migrated.push(e);
    }

    sort_entries(&mut migrated);
    let _ = fs::create_dir_all(vault_dir());
    for e in &migrated {
        if let Some(body) = &e.body {
            let sp = shard_path_for(&e.id);
            atomic_replace(&sp, &encode_shard(e.content_hash, body), false);
        }
    }
    let mut buf = Vec::with_capacity(migrated.len() * 140 + 32);
    encode_index(&migrated, &mut buf);
    atomic_replace(&idx, &buf, true);
    (migrated, fnv1a_64(&buf))
}

// ---------- Dynamic winsqlite3.dll One-Time Reader (0 bundled SQLite!) ----------

fn migrate_from_winsqlite(db_path: &Path) -> Vec<VaultEntry> {
    let mut out = Vec::new();
    if !db_path.exists() {
        return out;
    }
    type FnOpenV2 = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
    type FnClose = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnPrepareV2 =
        unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
    type FnStep = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnFinalize = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnColText = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char;
    type FnColInt = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

    const SQLITE_OPEN_READONLY: c_int = 1;
    const SQLITE_ROW: c_int = 100;

    unsafe fn col_str(col_text: FnColText, stmt: *mut c_void, i: c_int) -> String {
        let p = unsafe { col_text(stmt, i) };
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    }

    unsafe {
        let lib = LoadLibraryW(to_wide("winsqlite3.dll").as_ptr());
        if lib.is_null() {
            return out;
        }
        let (Some(p_open), Some(p_close), Some(p_prep), Some(p_step), Some(p_fin), Some(p_txt), Some(p_int)) = (
            GetProcAddress(lib, b"sqlite3_open_v2\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_close\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_prepare_v2\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_step\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_finalize\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_column_text\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_column_int\0".as_ptr()),
        ) else {
            FreeLibrary(lib);
            return out;
        };

        let open: FnOpenV2 = transmute(p_open);
        let close: FnClose = transmute(p_close);
        let prepare: FnPrepareV2 = transmute(p_prep);
        let step: FnStep = transmute(p_step);
        let finalize: FnFinalize = transmute(p_fin);
        let col_text: FnColText = transmute(p_txt);
        let col_int: FnColInt = transmute(p_int);

        let path_c = format!("{}\0", db_path.to_string_lossy());
        let mut db: *mut c_void = null_mut();
        if open(path_c.as_ptr().cast(), &mut db, SQLITE_OPEN_READONLY, null()) == 0 && !db.is_null() {
            // 1. Commands
            let sql_cmd = b"SELECT id, title, command, category, description, is_favorite, created_at, updated_at FROM commands\0";
            let mut stmt: *mut c_void = null_mut();
            if prepare(db, sql_cmd.as_ptr().cast(), -1, &mut stmt, null_mut()) == 0 && !stmt.is_null() {
                while step(stmt) == SQLITE_ROW {
                    let id = col_str(col_text, stmt, 0);
                    let title = col_str(col_text, stmt, 1);
                    let body = col_str(col_text, stmt, 2);
                    let category = col_str(col_text, stmt, 3);
                    let description = col_str(col_text, stmt, 4);
                    let fav = col_int(stmt, 5) != 0;
                    let created_at = col_str(col_text, stmt, 6);
                    let updated_at = col_str(col_text, stmt, 7);
                    let mut e = VaultEntry {
                        id,
                        flags: set_bit(0, FLAG_FAVORITE, fav),
                        content_hash: 0,
                        title,
                        category: if category.is_empty() { "Custom".into() } else { category },
                        description,
                        preview: String::new(),
                        updated_at,
                        created_at,
                        search_lower: String::new(),
                        body: Some(body.clone()),
                    };
                    e.rebuild_search_and_preview(&body);
                    out.push(e);
                }
                finalize(stmt);
            }

            // 2. Prompts
            let sql_prm = b"SELECT id, key_name, detail_content, is_favorite, created_at, updated_at FROM prompts\0";
            let mut stmt2: *mut c_void = null_mut();
            if prepare(db, sql_prm.as_ptr().cast(), -1, &mut stmt2, null_mut()) == 0 && !stmt2.is_null() {
                while step(stmt2) == SQLITE_ROW {
                    let id = col_str(col_text, stmt2, 0);
                    let title = col_str(col_text, stmt2, 1);
                    let body = col_str(col_text, stmt2, 2);
                    let fav = col_int(stmt2, 3) != 0;
                    let created_at = col_str(col_text, stmt2, 4);
                    let updated_at = col_str(col_text, stmt2, 5);
                    let mut f = set_bit(0, FLAG_PROMPT, true);
                    f = set_bit(f, FLAG_FAVORITE, fav);
                    let mut e = VaultEntry {
                        id,
                        flags: f,
                        content_hash: 0,
                        title,
                        category: "Prompt".into(),
                        description: String::new(),
                        preview: String::new(),
                        updated_at,
                        created_at,
                        search_lower: String::new(),
                        body: Some(body.clone()),
                    };
                    e.rebuild_search_and_preview(&body);
                    out.push(e);
                }
                finalize(stmt2);
            }
            close(db);
        }
        FreeLibrary(lib);
    }
    out
}

// ---------- Async Coalescing Background Writer (O(1) dirty-checked, 0ms UI block) ----------

enum ShardOp {
    Write { id: String, hash: u64, body: String },
    Delete { id: String },
}

struct WriterState {
    pending_index: Option<(Vec<u8>, u64)>,
    last_index_hash: u64,
    shard_ops: Vec<ShardOp>,
    shutdown: bool,
}

struct AsyncWriter {
    state: Mutex<WriterState>,
    cv: Condvar,
    handle: Mutex<Option<JoinHandle<()>>>,
}

static WRITER: OnceLock<AsyncWriter> = OnceLock::new();

fn writer() -> &'static AsyncWriter {
    WRITER.get_or_init(|| AsyncWriter {
        state: Mutex::new(WriterState {
            pending_index: None,
            last_index_hash: 0,
            shard_ops: Vec::new(),
            shutdown: false,
        }),
        cv: Condvar::new(),
        handle: Mutex::new(None),
    })
}

pub fn init_writer(initial_hash: u64) {
    let w = writer();
    if let Ok(mut st) = w.state.lock() {
        st.last_index_hash = initial_hash;
    }
    if let Ok(mut h) = w.handle.lock()
        && h.is_none()
    {
        let j = thread::spawn(move || {
            let w = writer();
            let idx_target = index_path();
            loop {
                let (idx_job, ops, is_exit) = {
                    let mut st = w.state.lock().unwrap();
                    while st.pending_index.is_none() && st.shard_ops.is_empty() && !st.shutdown {
                        st = w.cv.wait(st).unwrap();
                    }
                    if !st.shutdown {
                        let (nst, _) = w
                            .cv
                            .wait_timeout(st, Duration::from_millis(120))
                            .unwrap();
                        st = nst;
                    }
                    let idx_job = st
                        .pending_index
                        .take()
                        .filter(|(_, h)| *h != st.last_index_hash);
                    if let Some((_, h)) = &idx_job {
                        st.last_index_hash = *h;
                    }
                    let ops = std::mem::take(&mut st.shard_ops);
                    (idx_job, ops, st.shutdown)
                };

                for op in ops {
                    match op {
                        ShardOp::Write { id, hash, body } => {
                            let sp = shard_path_for(&id);
                            atomic_replace(&sp, &encode_shard(hash, &body), is_exit);
                        }
                        ShardOp::Delete { id } => {
                            let sp = shard_path_for(&id);
                            let _ = fs::remove_file(sp);
                        }
                    }
                }
                if let Some((bytes, _)) = idx_job {
                    atomic_replace(&idx_target, &bytes, is_exit);
                }
                if is_exit {
                    if let Ok(f) = OpenOptions::new().write(true).open(&idx_target) {
                        let _ = f.sync_all();
                    }
                    break;
                }
            }
        });
        *h = Some(j);
    }
}

pub fn save_index_async(entries: &[VaultEntry]) {
    let mut buf = Vec::with_capacity(entries.len() * 140 + 32);
    encode_index(entries, &mut buf);
    let h = fnv1a_64(&buf);
    let w = writer();
    if let Ok(mut st) = w.state.lock() {
        if h == st.last_index_hash && st.pending_index.as_ref().map(|(_, x)| *x) == Some(h) {
            return;
        }
        st.pending_index = Some((buf, h));
        w.cv.notify_one();
    }
}

pub fn write_shard_async(id: String, hash: u64, body: String) {
    let w = writer();
    if let Ok(mut st) = w.state.lock() {
        // Coalesce repeated edits to the same item!
        st.shard_ops.retain(|op| match op {
            ShardOp::Write { id: oid, .. } | ShardOp::Delete { id: oid } => oid != &id,
        });
        st.shard_ops.push(ShardOp::Write { id, hash, body });
        w.cv.notify_one();
    }
}

pub fn delete_shard_async(id: String) {
    let w = writer();
    if let Ok(mut st) = w.state.lock() {
        st.shard_ops.retain(|op| match op {
            ShardOp::Write { id: oid, .. } | ShardOp::Delete { id: oid } => oid != &id,
        });
        st.shard_ops.push(ShardOp::Delete { id });
        w.cv.notify_one();
    }
}

pub fn shutdown_writer() {
    let Some(w) = WRITER.get() else {
        return;
    };
    if let Ok(mut st) = w.state.lock() {
        st.shutdown = true;
        w.cv.notify_one();
    }
    if let Ok(mut h) = w.handle.lock()
        && let Some(j) = h.take()
    {
        let _ = j.join();
    }
}
