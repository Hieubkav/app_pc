use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FreeLibrary};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, RegSetValueExW,
};

const GPU_PREF_SUBKEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuPref {
    Auto,
    IntelPowerSaving, // GpuPreference=1; -> Intel UHD 620 (iGPU, tiết kiệm điện, QuickSync)
    NvidiaHighPerf,   // GpuPreference=2; -> NVIDIA MX130 (2GB VRAM riêng, tách khỏi RAM & CPU)
}

impl GpuPref {
    pub fn from_reg_val(s: &str) -> Self {
        if s.contains("GpuPreference=2") {
            GpuPref::NvidiaHighPerf
        } else if s.contains("GpuPreference=1") {
            GpuPref::IntelPowerSaving
        } else {
            GpuPref::Auto
        }
    }

    pub fn to_reg_val(self) -> Option<&'static str> {
        match self {
            GpuPref::Auto => None,
            GpuPref::IntelPowerSaving => Some("GpuPreference=1;"),
            GpuPref::NvidiaHighPerf => Some("GpuPreference=2;"),
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct GpuAppEntry {
    pub display_name: String,
    pub exe_path: String,
    pub pref: GpuPref,
    pub recommended: GpuPref,
    pub category: &'static str,
    pub exists: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NvidiaStats {
    pub available: bool,
    pub name: String,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub gpu_util_pct: u32,
    pub temp_c: u32,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Reads NVIDIA GPU stats directly from driver's nvml.dll (0ms, zero subprocess).
pub fn query_nvidia_nvml() -> NvidiaStats {
    #[repr(C)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }
    #[repr(C)]
    struct NvmlUtil {
        gpu: u32,
        memory: u32,
    }

    type InitFn = unsafe extern "C" fn() -> i32;
    type ShutdownFn = unsafe extern "C" fn() -> i32;
    type GetHandleFn = unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32;
    type GetNameFn = unsafe extern "C" fn(*mut core::ffi::c_void, *mut u8, u32) -> i32;
    type GetMemFn = unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvmlMemory) -> i32;
    type GetUtilFn = unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvmlUtil) -> i32;
    type GetTempFn = unsafe extern "C" fn(*mut core::ffi::c_void, u32, *mut u32) -> i32;

    let mut stats = NvidiaStats::default();
    unsafe {
        let lib = LoadLibraryW(to_wide(r"C:\Windows\System32\nvml.dll").as_ptr());
        if lib.is_null() {
            return stats;
        }
        let init: Option<InitFn> = GetProcAddress(lib, b"nvmlInit_v2\0".as_ptr()).map(|f| std::mem::transmute(f));
        let shutdown: Option<ShutdownFn> = GetProcAddress(lib, b"nvmlShutdown\0".as_ptr()).map(|f| std::mem::transmute(f));
        let get_handle: Option<GetHandleFn> = GetProcAddress(lib, b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()).map(|f| std::mem::transmute(f));
        let get_name: Option<GetNameFn> = GetProcAddress(lib, b"nvmlDeviceGetName\0".as_ptr()).map(|f| std::mem::transmute(f));
        let get_mem: Option<GetMemFn> = GetProcAddress(lib, b"nvmlDeviceGetMemoryInfo\0".as_ptr()).map(|f| std::mem::transmute(f));
        let get_util: Option<GetUtilFn> = GetProcAddress(lib, b"nvmlDeviceGetUtilizationRates\0".as_ptr()).map(|f| std::mem::transmute(f));
        let get_temp: Option<GetTempFn> = GetProcAddress(lib, b"nvmlDeviceGetTemperature\0".as_ptr()).map(|f| std::mem::transmute(f));

        if let (Some(init), Some(get_handle)) = (init, get_handle)
            && init() == 0
        {
            let mut dev: *mut core::ffi::c_void = null_mut();
            if get_handle(0, &mut dev) == 0 && !dev.is_null() {
                stats.available = true;
                if let Some(f) = get_name {
                    let mut buf = [0u8; 96];
                    if f(dev, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                        stats.name = String::from_utf8_lossy(&buf[..end]).to_string();
                    }
                }
                if let Some(f) = get_mem {
                    let mut m: NvmlMemory = zeroed();
                    if f(dev, &mut m) == 0 {
                        stats.vram_total_mb = m.total / 1_048_576;
                        stats.vram_used_mb = m.used / 1_048_576;
                    }
                }
                if let Some(f) = get_util {
                    let mut u: NvmlUtil = zeroed();
                    if f(dev, &mut u) == 0 {
                        stats.gpu_util_pct = u.gpu;
                    }
                }
                if let Some(f) = get_temp {
                    let mut t: u32 = 0;
                    if f(dev, 0, &mut t) == 0 {
                        stats.temp_c = t;
                    }
                }
            }
            if let Some(sh) = shutdown {
                let _ = sh();
            }
        }
        FreeLibrary(lib);
    }
    stats
}

pub fn read_all_registry_gpu_prefs() -> BTreeMap<String, GpuPref> {
    let mut map = BTreeMap::new();
    unsafe {
        let mut hkey: HKEY = null_mut();
        let subkey = to_wide(GPU_PREF_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return map;
        }
        let mut idx: u32 = 0;
        loop {
            let mut name_buf = [0u16; 1024];
            let mut name_len = name_buf.len() as u32;
            let mut data_buf = [0u8; 512];
            let mut data_len = data_buf.len() as u32;
            let mut reg_type: u32 = 0;

            let rc = RegEnumValueW(
                hkey,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null_mut(),
                &mut reg_type,
                data_buf.as_mut_ptr(),
                &mut data_len,
            );
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            idx += 1;
            if rc != ERROR_SUCCESS || name_len == 0 {
                continue;
            }
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if name.eq_ignore_ascii_case("DirectXUserGlobalSettings") {
                continue;
            }
            let u16_slice = std::slice::from_raw_parts(
                data_buf.as_ptr().cast::<u16>(),
                (data_len as usize) / 2,
            );
            let val_len = u16_slice.iter().position(|&c| c == 0).unwrap_or(u16_slice.len());
            let val = String::from_utf16_lossy(&u16_slice[..val_len]);
            map.insert(name, GpuPref::from_reg_val(&val));
        }
        RegCloseKey(hkey);
    }
    map
}

pub fn set_gpu_preference(exe_path: &str, pref: GpuPref) -> bool {
    unsafe {
        let mut hkey: HKEY = null_mut();
        let subkey = to_wide(GPU_PREF_SUBKEY);
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            0,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let name = to_wide(exe_path);
        let ok = match pref.to_reg_val() {
            Some(val_str) => {
                let wide_val = to_wide(val_str);
                let byte_len = (wide_val.len() * 2) as u32;
                RegSetValueExW(
                    hkey,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    wide_val.as_ptr().cast::<u8>(),
                    byte_len,
                ) == ERROR_SUCCESS
            }
            None => {
                let rc = RegDeleteValueW(hkey, name.as_ptr());
                rc == ERROR_SUCCESS || rc == 2 // ERROR_FILE_NOT_FOUND = already Auto
            }
        };
        RegCloseKey(hkey);
        ok
    }
}

pub fn cleanup_dead_gpu_entries() -> usize {
    let existing = read_all_registry_gpu_prefs();
    let mut removed = 0usize;
    for path in existing.keys() {
        if !Path::new(path).exists() && set_gpu_preference(path, GpuPref::Auto) {
            removed += 1;
        }
    }
    removed
}

pub fn discover_gpu_apps() -> Vec<GpuAppEntry> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let reg_map = read_all_registry_gpu_prefs();

    let known: Vec<(&str, String, GpuPref, &'static str)> = vec![
        (
            "Rust Cleaner",
            std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| r"E:\stondy\app_PC\rust_cleaner\RustCleaner.exe".into()),
            GpuPref::IntelPowerSaving,
            "Nền / Nhẹ",
        ),
        (
            "Zalo Desktop",
            format!(r"{local}\Programs\Zalo\Zalo.exe"),
            GpuPref::IntelPowerSaving,
            "Chat / Nền",
        ),
        (
            "PowerToys",
            r"C:\Program Files\PowerToys\PowerToys.exe".into(),
            GpuPref::IntelPowerSaving,
            "Tiện ích nền",
        ),
        (
            "Antigravity",
            format!(r"{local}\Programs\antigravity\Antigravity.exe"),
            GpuPref::NvidiaHighPerf,
            "IDE / UI nặng",
        ),
        (
            "my-vscode",
            format!(r"{local}\my-vscode\my-vscode.exe"),
            GpuPref::NvidiaHighPerf,
            "IDE / Electron",
        ),
        (
            "Microsoft Edge",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
            GpuPref::IntelPowerSaving,
            "Trình duyệt (QuickSync)",
        ),
        (
            "Google Chrome",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
            GpuPref::NvidiaHighPerf,
            "WebGL / Figma",
        ),
        (
            "CapCut",
            format!(r"{local}\CapCut\Apps\CapCut.exe"),
            GpuPref::NvidiaHighPerf,
            "Dựng video / GPU",
        ),
        (
            "EDOPro (Project Ignis)",
            r"C:\ProjectIgnis\EDOPro.exe".into(),
            GpuPref::NvidiaHighPerf,
            "Game / OpenGL",
        ),
        (
            "Command Manager",
            r"E:\mini-app\Command\dist-app\win-unpacked\Command Manager.exe".into(),
            GpuPref::IntelPowerSaving,
            "Mini-App",
        ),
        (
            "DuckDB Prompt Manager",
            r"E:\mini-app\Prompt\dist-app\win-unpacked\DuckDB Prompt Manager.exe".into(),
            GpuPref::IntelPowerSaving,
            "Mini-App",
        ),
    ];

    let mut result = Vec::new();
    let mut seen_lower = std::collections::HashSet::new();

    for (label, path, rec, cat) in known {
        if !Path::new(&path).exists() {
            continue;
        }
        let pref = reg_map
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&path))
            .map(|(_, &v)| v)
            .unwrap_or(GpuPref::Auto);
        seen_lower.insert(path.to_lowercase());
        result.push(GpuAppEntry {
            display_name: label.to_string(),
            exe_path: path,
            pref,
            recommended: rec,
            category: cat,
            exists: true,
        });
    }

    // Also include any custom .exe entries already configured in Registry (e.g. future Rust apps!)
    for (path, pref) in reg_map {
        if seen_lower.contains(&path.to_lowercase()) {
            continue;
        }
        let exists = Path::new(&path).exists();
        if !exists {
            continue;
        }
        let fname = Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App tùy chỉnh")
            .to_string();
        result.push(GpuAppEntry {
            display_name: fname,
            exe_path: path,
            pref,
            recommended: GpuPref::NvidiaHighPerf,
            category: "Tùy chỉnh",
            exists,
        });
    }

    result
}

/// Native Win32 Open File Dialog (comdlg32.dll) to pick any .exe for GPU routing.
pub fn pick_exe_file_dialog() -> Option<String> {
    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut core::ffi::c_void,
        h_instance: *mut core::ffi::c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *const core::ffi::c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut core::ffi::c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    type GetOpenFileNameWFn = unsafe extern "system" fn(*mut OpenFileNameW) -> i32;

    unsafe {
        let lib = LoadLibraryW(to_wide("comdlg32.dll").as_ptr());
        if lib.is_null() {
            return None;
        }
        let proc = GetProcAddress(lib, b"GetOpenFileNameW\0".as_ptr());
        let res = if let Some(f) = proc {
            let func: GetOpenFileNameWFn = std::mem::transmute(f);
            let mut file_buf = [0u16; 1024];
            let filter: Vec<u16> = "Ứng dụng (*.exe)\0*.exe\0Tất cả (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
            let title = to_wide("Chọn file .exe để gán GPU (Intel / MX130)");
            let init_dir = to_wide(r"E:\stondy");
            let mut ofn: OpenFileNameW = zeroed();
            ofn.l_struct_size = size_of::<OpenFileNameW>() as u32;
            ofn.lpstr_filter = filter.as_ptr();
            ofn.n_filter_index = 1;
            ofn.lpstr_file = file_buf.as_mut_ptr();
            ofn.n_max_file = file_buf.len() as u32;
            ofn.lpstr_initial_dir = init_dir.as_ptr();
            ofn.lpstr_title = title.as_ptr();
            // OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR
            ofn.flags = 0x0000_0800 | 0x0000_1000 | 0x0000_0008;

            if func(&mut ofn) != 0 {
                let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
                if len > 0 {
                    Some(String::from_utf16_lossy(&file_buf[..len]))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        FreeLibrary(lib);
        res
    }
}
