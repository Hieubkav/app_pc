mod fs_ops;
mod git_ops;
mod pty_ops;

use pty_ops::TerminalManager;

#[tauri::command]
fn get_startup_path() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for arg in args {
        if !arg.starts_with('-') && std::path::Path::new(&arg).exists() {
            return Some(arg);
        }
    }
    None
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Chỉ hỗ trợ mở đường dẫn http:// hoặc https://".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .arg(trimmed)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("Không thể mở trình duyệt: {e}"))?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(TerminalManager::default())
        .invoke_handler(tauri::generate_handler![
            get_startup_path,
            open_external_url,
            fs_ops::list_dir,
            fs_ops::read_file,
            fs_ops::write_file,
            fs_ops::create_entry,
            fs_ops::rename_entry,
            fs_ops::delete_entry,
            fs_ops::search_files,
            fs_ops::search_text,
            git_ops::git_info,
            git_ops::git_status,
            git_ops::git_diff_file,
            git_ops::git_stage,
            git_ops::git_unstage,
            git_ops::git_discard,
            git_ops::git_commit,
            git_ops::git_commits,
            git_ops::git_commit_files,
            git_ops::git_fetch,
            git_ops::git_pull,
            git_ops::git_push,
            git_ops::git_branches,
            git_ops::git_checkout,
            git_ops::git_create_branch,
            git_ops::git_compare_branch,
            pty_ops::terminal_spawn,
            pty_ops::terminal_write,
            pty_ops::terminal_resize,
            pty_ops::terminal_kill,
        ])
        .run(tauri::generate_context!())
        .expect("error while running my-vscode");
}
