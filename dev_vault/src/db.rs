use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub const DB_PATH: &str = r"E:\mini-app\dev_vault.db";
const SEED_COMMANDS_JSON: &str = r"E:\mini-app\_backup_electron_data\commands_extracted.json";
const SEED_PROMPTS_JSON: &str = r"E:\mini-app\_backup_electron_data\prompts_extracted.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandItem {
    pub id: String,
    pub title: String,
    pub command: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, alias = "isFavorite")]
    pub is_favorite: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_category() -> String {
    "Custom".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptItem {
    pub id: String,
    pub key_name: String,
    pub detail_content: String,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

pub struct VaultDb {
    conn: Connection,
    pub path: PathBuf,
}

impl VaultDb {
    pub fn open() -> Result<Self, String> {
        let path = PathBuf::from(DB_PATH);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let conn = Connection::open(&path).map_err(|e| format!("Lỗi mở SQLite: {e}"))?;
        let _ = conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS commands (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 command TEXT NOT NULL,
                 category TEXT NOT NULL DEFAULT 'Custom',
                 description TEXT NOT NULL DEFAULT '',
                 tags_json TEXT NOT NULL DEFAULT '[]',
                 is_favorite INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS prompts (
                 id TEXT PRIMARY KEY,
                 key_name TEXT NOT NULL,
                 detail_content TEXT NOT NULL,
                 is_favorite INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );",
        );

        let mut db = Self { conn, path };
        db.seed_from_extracted_if_empty();
        Ok(db)
    }

    fn seed_from_extracted_if_empty(&mut self) {
        let cmd_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM commands", [], |r| r.get(0))
            .unwrap_or(0);
        if cmd_count == 0
            && Path::new(SEED_COMMANDS_JSON).exists()
            && let Ok(raw) = fs::read_to_string(SEED_COMMANDS_JSON)
            && let Ok(items) = serde_json::from_str::<Vec<CommandItem>>(&raw)
        {
            for item in items {
                let _ = self.upsert_command(&item);
            }
        }

        let prm_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM prompts", [], |r| r.get(0))
            .unwrap_or(0);
        if prm_count == 0
            && Path::new(SEED_PROMPTS_JSON).exists()
            && let Ok(raw) = fs::read_to_string(SEED_PROMPTS_JSON)
            && let Ok(items) = serde_json::from_str::<Vec<PromptItem>>(&raw)
        {
            for item in items {
                let _ = self.upsert_prompt(&item);
            }
        }
    }

    pub fn list_commands(&self) -> Vec<CommandItem> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, title, command, category, description, tags_json, is_favorite, created_at, updated_at
             FROM commands
             ORDER BY is_favorite DESC, updated_at DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            let tags_raw: String = r.get(5)?;
            let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
            let fav: i64 = r.get(6)?;
            Ok(CommandItem {
                id: r.get(0)?,
                title: r.get(1)?,
                command: r.get(2)?,
                category: r.get(3)?,
                description: r.get(4)?,
                tags,
                is_favorite: fav != 0,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
            })
        });
        match rows {
            Ok(it) => it.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn upsert_command(&self, item: &CommandItem) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let created = if item.created_at.is_empty() {
            now.clone()
        } else {
            item.created_at.clone()
        };
        let updated = if item.updated_at.is_empty() {
            now
        } else {
            item.updated_at.clone()
        };
        let tags_json = serde_json::to_string(&item.tags).unwrap_or_else(|_| "[]".into());
        self.conn
            .execute(
                "INSERT INTO commands (id, title, command, category, description, tags_json, is_favorite, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                   title = excluded.title,
                   command = excluded.command,
                   category = excluded.category,
                   description = excluded.description,
                   tags_json = excluded.tags_json,
                   is_favorite = excluded.is_favorite,
                   updated_at = excluded.updated_at",
                params![
                    item.id,
                    item.title.trim(),
                    item.command.trim(),
                    if item.category.trim().is_empty() { "Custom" } else { item.category.trim() },
                    item.description.trim(),
                    tags_json,
                    if item.is_favorite { 1i64 } else { 0i64 },
                    created,
                    updated
                ],
            )
            .map_err(|e| format!("Lỗi lưu Command: {e}"))?;
        Ok(())
    }

    pub fn delete_command(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM commands WHERE id = ?1", params![id])
            .map_err(|e| format!("Lỗi xóa Command: {e}"))?;
        Ok(())
    }

    pub fn toggle_command_fav(&self, id: &str) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        self.conn
            .execute(
                "UPDATE commands SET is_favorite = CASE WHEN is_favorite = 0 THEN 1 ELSE 0 END, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )
            .map_err(|e| format!("Lỗi cập nhật yêu thích: {e}"))?;
        Ok(())
    }

    pub fn list_prompts(&self) -> Vec<PromptItem> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, key_name, detail_content, is_favorite, created_at, updated_at
             FROM prompts
             ORDER BY is_favorite DESC, updated_at DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            let fav: i64 = r.get(3)?;
            Ok(PromptItem {
                id: r.get(0)?,
                key_name: r.get(1)?,
                detail_content: r.get(2)?,
                is_favorite: fav != 0,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        });
        match rows {
            Ok(it) => it.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn upsert_prompt(&self, item: &PromptItem) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let created = if item.created_at.is_empty() {
            now.clone()
        } else {
            item.created_at.clone()
        };
        let updated = if item.updated_at.is_empty() {
            now
        } else {
            item.updated_at.clone()
        };
        self.conn
            .execute(
                "INSERT INTO prompts (id, key_name, detail_content, is_favorite, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                   key_name = excluded.key_name,
                   detail_content = excluded.detail_content,
                   is_favorite = excluded.is_favorite,
                   updated_at = excluded.updated_at",
                params![
                    item.id,
                    item.key_name.trim(),
                    item.detail_content,
                    if item.is_favorite { 1i64 } else { 0i64 },
                    created,
                    updated
                ],
            )
            .map_err(|e| format!("Lỗi lưu Prompt: {e}"))?;
        Ok(())
    }

    pub fn delete_prompt(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM prompts WHERE id = ?1", params![id])
            .map_err(|e| format!("Lỗi xóa Prompt: {e}"))?;
        Ok(())
    }

    pub fn toggle_prompt_fav(&self, id: &str) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        self.conn
            .execute(
                "UPDATE prompts SET is_favorite = CASE WHEN is_favorite = 0 THEN 1 ELSE 0 END, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )
            .map_err(|e| format!("Lỗi cập nhật yêu thích: {e}"))?;
        Ok(())
    }

    pub fn export_json_backup(&self) -> Result<PathBuf, String> {
        #[derive(Serialize)]
        struct FullBackup {
            exported_at: String,
            commands: Vec<CommandItem>,
            prompts: Vec<PromptItem>,
        }
        let backup = FullBackup {
            exported_at: Utc::now().to_rfc3339(),
            commands: self.list_commands(),
            prompts: self.list_prompts(),
        };
        let out = self.path.with_file_name(format!(
            "dev_vault_backup_{}.json",
            chrono::Local::now().format("%Y%m%d_%H%M%S")
        ));
        let json = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
        fs::write(&out, json).map_err(|e| format!("Lỗi ghi backup: {e}"))?;
        Ok(out)
    }
}

/// Extracts `<var>` or `[var]` placeholders from a command template (100% parity with VariableModal.jsx).
pub fn extract_variables(cmd: &str) -> Vec<String> {
    let mut vars = Vec::new();
    let chars: Vec<char> = cmd.chars().collect();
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

pub fn resolve_variables(raw: &str, values: &std::collections::HashMap<String, String>) -> String {
    let mut out = raw.to_string();
    for (k, v) in values {
        let replacement = if v.trim().is_empty() {
            format!("<{k}>")
        } else {
            v.clone()
        };
        out = out
            .replace(&format!("<{k}>"), &replacement)
            .replace(&format!("[{k}]"), &replacement);
    }
    out
}
