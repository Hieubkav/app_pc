use crate::models::DriveInfo;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn list_drives() -> Vec<DriveInfo> {
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();

    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = char::from(b'A' + i as u8);
        let root = format!("{letter}:\\");
        let wide_root = to_wide(&root);

        let dtype = unsafe { GetDriveTypeW(wide_root.as_ptr()) };
        let drive_type = match dtype {
            DRIVE_FIXED => "Ổ đĩa nội bộ",
            DRIVE_REMOVABLE => "Ổ di động (USB)",
            DRIVE_REMOTE => "Ổ mạng",
            DRIVE_RAMDISK => "RAM Disk",
            DRIVE_CDROM => continue,
            _ => continue,
        };

        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;

        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide_root.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };
        if ok == 0 || total_bytes == 0 {
            continue;
        }

        let mut vol_name = [0u16; 261];
        let mut fs_name = [0u16; 64];
        let mut serial = 0u32;
        let mut max_comp = 0u32;
        let mut flags = 0u32;

        unsafe {
            GetVolumeInformationW(
                wide_root.as_ptr(),
                vol_name.as_mut_ptr(),
                vol_name.len() as u32,
                &mut serial,
                &mut max_comp,
                &mut flags,
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            );
        }

        let raw_label = from_wide(&vol_name);
        let label = if raw_label.is_empty() {
            format!("Local Disk ({letter}:)")
        } else {
            raw_label
        };
        let fs_type = from_wide(&fs_name);
        let used_bytes = total_bytes.saturating_sub(total_free);
        let used_percent = (used_bytes as f64 / total_bytes as f64) * 100.0;

        drives.push(DriveInfo {
            letter: format!("{letter}:"),
            path: root,
            label,
            fs_type,
            drive_type: drive_type.to_string(),
            total_bytes,
            free_bytes: total_free,
            used_bytes,
            used_percent,
        });
    }

    drives
}
