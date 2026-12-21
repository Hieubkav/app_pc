use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
}

#[derive(Default)]
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
}

#[derive(Clone, Serialize)]
struct TerminalDataEvent {
    id: String,
    data: String,
}

#[derive(Clone, Serialize)]
struct TerminalExitEvent {
    id: String,
}

fn pick_shell() -> String {
    if which_exists("pwsh.exe") {
        "pwsh.exe".to_string()
    } else {
        "powershell.exe".to_string()
    }
}

fn which_exists(exe: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| dir.join(exe).is_file())
        })
        .unwrap_or(false)
}

#[tauri::command]
pub fn terminal_spawn(
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    app: AppHandle,
    state: State<'_, TerminalManager>,
) -> Result<String, String> {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: rows.max(5),
            cols: cols.max(20),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("Failed to open PTY: {e}"))?;

    let shell = pick_shell();
    let mut cmd = CommandBuilder::new(&shell);
    cmd.arg("-NoLogo");
    if let Some(dir) = cwd {
        if !dir.is_empty() && std::path::Path::new(&dir).is_dir() {
            cmd.cwd(dir);
        }
    }

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("Failed to spawn shell: {e}"))?;
    drop(pair.slave);

    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| format!("Failed to clone PTY reader: {e}"))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|e| format!("Failed to take PTY writer: {e}"))?;

    let id = Uuid::new_v4().to_string();
    {
        let mut map = state.sessions.lock().map_err(|e| e.to_string())?;
        map.insert(
            id.clone(),
            PtySession {
                master: pair.master,
                writer,
            },
        );
    }

    let id_read = id.clone();
    let sessions_ref = state.sessions.clone();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let _ = app.emit(
                        "terminal-data",
                        TerminalDataEvent {
                            id: id_read.clone(),
                            data: text,
                        },
                    );
                }
                Err(_) => break,
            }
        }
        let _ = child.wait();
        if let Ok(mut map) = sessions_ref.lock() {
            map.remove(&id_read);
        }
        let _ = app.emit("terminal-exit", TerminalExitEvent { id: id_read });
    });

    Ok(id)
}

#[tauri::command]
pub fn terminal_write(
    id: String,
    data: String,
    state: State<'_, TerminalManager>,
) -> Result<(), String> {
    let mut map = state.sessions.lock().map_err(|e| e.to_string())?;
    if let Some(session) = map.get_mut(&id) {
        session
            .writer
            .write_all(data.as_bytes())
            .map_err(|e| format!("PTY write failed: {e}"))?;
        session.writer.flush().ok();
    }
    Ok(())
}

#[tauri::command]
pub fn terminal_resize(
    id: String,
    cols: u16,
    rows: u16,
    state: State<'_, TerminalManager>,
) -> Result<(), String> {
    let map = state.sessions.lock().map_err(|e| e.to_string())?;
    if let Some(session) = map.get(&id) {
        session
            .master
            .resize(PtySize {
                rows: rows.max(5),
                cols: cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("PTY resize failed: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn terminal_kill(id: String, state: State<'_, TerminalManager>) -> Result<(), String> {
    let mut map = state.sessions.lock().map_err(|e| e.to_string())?;
    map.remove(&id);
    Ok(())
}
