use anyhow::{Context, Result};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const START_MARKER: &str = "# >>> BIRD MANAGED START";
const END_MARKER: &str = "# <<< BIRD MANAGED END";

pub fn windows_hosts_path() -> PathBuf {
    PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts")
}

pub fn read_mapped_domains(hosts_path: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    let Ok(content) = fs::read_to_string(hosts_path) else {
        return set;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(ip) = parts.next() else { continue };
        if ip != "127.0.0.1" && ip != "::1" {
            continue;
        }
        for domain in parts {
            if domain.starts_with('#') {
                break;
            }
            set.insert(domain.to_ascii_lowercase());
        }
    }
    set
}

pub fn check_hosts_writable(hosts_path: &Path) -> bool {
    fs::OpenOptions::new().append(true).open(hosts_path).is_ok()
}

pub fn merge_bird_hosts_block(existing_content: &str, domains: &[String]) -> String {
    let mut outside_lines: Vec<&str> = Vec::new();
    let mut inside_bird_block = false;
    let mut existing_outside_domains: HashSet<String> = HashSet::new();

    for line in existing_content.lines() {
        let trimmed = line.trim();
        if trimmed == START_MARKER {
            inside_bird_block = true;
            continue;
        }
        if trimmed == END_MARKER {
            inside_bird_block = false;
            continue;
        }
        if !inside_bird_block {
            outside_lines.push(line);
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                let mut parts = trimmed.split_whitespace();
                let _ip = parts.next();
                for d in parts {
                    if d.starts_with('#') {
                        break;
                    }
                    existing_outside_domains.insert(d.to_ascii_lowercase());
                }
            }
        }
    }

    while outside_lines.last().is_some_and(|l| l.trim().is_empty()) {
        outside_lines.pop();
    }

    let mut managed_domains: Vec<String> = domains
        .iter()
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty() && !existing_outside_domains.contains(d))
        .collect();
    managed_domains.sort();
    managed_domains.dedup();

    let mut result = outside_lines.join("\r\n");
    if !managed_domains.is_empty() {
        if !result.is_empty() {
            result.push_str("\r\n\r\n");
        }
        result.push_str(START_MARKER);
        result.push_str("\r\n");
        for domain in managed_domains {
            result.push_str(&format!("127.0.0.1 {domain}\r\n"));
        }
        result.push_str(END_MARKER);
        result.push_str("\r\n");
    } else if !result.is_empty() {
        result.push_str("\r\n");
    }

    result
}

pub fn sync_bird_hosts(hosts_path: &Path, domains: &[String]) -> Result<usize> {
    let existing = fs::read_to_string(hosts_path)
        .with_context(|| format!("Không đọc được file hosts tại {}", hosts_path.display()))?;
    let merged = merge_bird_hosts_block(&existing, domains);
    fs::write(hosts_path, &merged).with_context(|| {
        "Không có quyền ghi file hosts Windows. Hãy mở Bird với quyền Administrator để sync domain .test."
    })?;

    let added = merged
        .lines()
        .skip_while(|l| l.trim() != START_MARKER)
        .skip(1)
        .take_while(|l| l.trim() != END_MARKER)
        .count();
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_herd_entries_and_updates_only_bird_block() {
        let initial = "127.0.0.1 phongvan_be.test\r\n# >>> BIRD MANAGED START\r\n127.0.0.1 old.test\r\n# <<< BIRD MANAGED END\r\n";
        let domains = vec![
            "phongvan_be.test".to_string(),
            "phpmyadmin.bird.test".to_string(),
            "newsite.test".to_string(),
        ];
        let out = merge_bird_hosts_block(initial, &domains);
        assert!(out.contains("127.0.0.1 phongvan_be.test"));
        assert!(!out.contains("old.test"));
        assert!(out.contains("127.0.0.1 phpmyadmin.bird.test"));
        assert!(out.contains("127.0.0.1 newsite.test"));
        assert_eq!(out.matches("phongvan_be.test").count(), 1);
    }
}
