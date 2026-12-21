use crate::models::ScanIndex;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::process::Command;

pub fn open_in_explorer(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("Đường dẫn không tồn tại: {path}"));
    }
    if p.is_dir() {
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Không thể mở Explorer: {e}"))?;
    } else {
        Command::new("explorer.exe")
            .arg(format!("/select,{path}"))
            .spawn()
            .map_err(|e| format!("Không thể mở Explorer: {e}"))?;
    }
    Ok(())
}

pub fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Chọn thư mục để quét với DiskPulse")
        .pick_folder()
        .map(|p| p.to_string_lossy().to_string())
}

pub fn export_csv(index: &ScanIndex, node_id: usize) -> Result<Option<String>, String> {
    let target = rfd::FileDialog::new()
        .set_title("Xuất báo cáo dung lượng (CSV)")
        .set_file_name("diskpulse-report.csv")
        .add_filter("CSV", &["csv"])
        .save_file();

    let Some(save_path) = target else {
        return Ok(None);
    };

    let mut file = File::create(&save_path).map_err(|e| format!("Lỗi tạo file: {e}"))?;
    // UTF-8 BOM so Microsoft Excel opens Vietnamese cleanly
    file.write_all(&[0xEF, 0xBB, 0xBF])
        .map_err(|e| format!("Lỗi ghi file: {e}"))?;
    writeln!(file, "Name,Type,SizeBytes,FileCount,Path")
        .map_err(|e| format!("Lỗi ghi file: {e}"))?;

    let parent = &index.nodes[node_id];
    let mut children: Vec<usize> = parent
        .children
        .iter()
        .copied()
        .filter(|&cid| !index.nodes[cid].deleted)
        .collect();
    children.sort_unstable_by(|&a, &b| index.nodes[b].size.cmp(&index.nodes[a].size));

    for cid in children {
        let n = &index.nodes[cid];
        let kind = if n.is_dir { "Folder" } else { "File" };
        let path = index.build_path(cid).replace('"', "\"\"");
        let name = n.name.replace('"', "\"\"");
        writeln!(file, "\"{name}\",{kind},{},{},\"{path}\"", n.size, n.file_count)
            .map_err(|e| format!("Lỗi ghi file: {e}"))?;
    }

    Ok(Some(save_path.to_string_lossy().to_string()))
}
