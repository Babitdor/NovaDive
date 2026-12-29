//! Dive 3 Phase 5 one-command MCP client installer (`novadive connect`, inspired by Freefall).
//!
//! Atomically registers `novadive mcp` in Claude Code, Codex, Antigravity, Cursor, OpenCode,
//! or T3 Code JSON MCP config files with UTF-8 BOM stripping and `--dry-run` preview.

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpClient {
    Claude,
    Codex,
    Antigravity,
    Cursor,
    OpenCode,
}

impl McpClient {
    pub const ALL: [Self; 5] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Cursor,
        Self::OpenCode,
    ];

    pub fn from_str_loose(s: &str) -> Result<Vec<Self>> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::ALL.to_vec()),
            "claude" | "claude-code" => Ok(vec![Self::Claude]),
            "codex" => Ok(vec![Self::Codex]),
            "antigravity" | "agy" => Ok(vec![Self::Antigravity]),
            "cursor" => Ok(vec![Self::Cursor]),
            "opencode" => Ok(vec![Self::OpenCode]),
            other => Err(anyhow!(
                "Unknown client '{other}'. Supported: claude, codex, antigravity, cursor, opencode, all"
            )),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Cursor => "Cursor",
            Self::OpenCode => "OpenCode",
        }
    }

    pub fn config_path_in(self, home: &Path) -> PathBuf {
        match self {
            Self::Claude => home.join(".claude.json"),
            Self::Codex => home.join(".codex").join("config.toml"),
            Self::Antigravity => home.join(".gemini").join("antigravity").join("mcp_config.json"),
            Self::Cursor => home.join(".cursor").join("mcp.json"),
            Self::OpenCode => home.join(".config").join("opencode").join("opencode.json"),
        }
    }
}

/// Writes `[mcp_servers.novadive]` into Codex's TOML, leaving every other line alone.
fn upsert_codex_config(path: &Path, exe_path: &Path, dry_run: bool) -> Result<String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("Could not read {}", path.display())),
    };
    let mut out = String::new();
    let mut ours = false;
    for line in raw.trim_start_matches('\u{feff}').lines() {
        if let Some(table) = line.trim().strip_prefix('[') {
            let table = table.split(']').next().unwrap_or_default();
            ours = ["mcp_servers.novadive", "mcp_servers.buadive"]
                .iter()
                .any(|name| table == *name || table.starts_with(&format!("{name}.")));
        }
        if !ours {
            out.push_str(line);
            out.push('\n');
        }
    }
    let mut out = out.trim_end().to_string();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    // A JSON string is also a valid TOML basic string.
    let command = serde_json::to_string(&exe_path.to_string_lossy())?;
    out.push_str(&format!("[mcp_servers.novadive]\ncommand = {command}\nargs = [\"mcp\"]\n"));
    if !dry_run {
        write_atomic(path, &out)?;
    }
    Ok(out)
}

fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Inserts or updates `mcpServers.novadive` inside a client JSON config file cleanly (removing a pre-4.0 `buadive` entry)
/// (strips any UTF-8 BOM, preserves all existing keys, writes atomically via temp file + rename).
pub fn upsert_mcp_config(path: &Path, exe_path: &Path, dry_run: bool) -> Result<String> {
    let mut root: Value = if path.is_file() {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("Could not read {}", path.display()))?;
        let cleaned = raw.trim_start_matches('\u{feff}').trim();
        if cleaned.is_empty() {
            json!({})
        } else {
            serde_json::from_str(cleaned)
                .with_context(|| format!("Existing JSON in {} is malformed", path.display()))?
        }
    } else {
        json!({})
    };

    // OpenCode uses its own key and entry shape.
    let opencode = path.file_name().is_some_and(|n| n == "opencode.json");
    let (key, entry) = if opencode {
        ("mcp", json!({"type": "local", "command": [exe_path.to_string_lossy(), "mcp"]}))
    } else {
        ("mcpServers", json!({"command": exe_path.to_string_lossy(), "args": ["mcp"]}))
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow!("Config {} must contain a JSON object at top level", path.display()))?;
    let servers = obj
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let servers_obj = servers
        .as_object_mut()
        .ok_or_else(|| anyhow!("'{key}' in {} is not a JSON object", path.display()))?;

    // Replace the pre-4.0 `buadive` server entry so clients do not keep a duplicate.
    servers_obj.remove("buadive");
    servers_obj.insert("novadive".to_string(), entry);

    let formatted = serde_json::to_string_pretty(&root)?;
    if !dry_run {
        write_atomic(path, &format!("{formatted}\n"))?;
    }
    Ok(formatted)
}

pub fn run_connect(client_arg: &str, dry_run: bool) -> Result<()> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("Could not determine home directory (USERPROFILE/HOME unset)"))?;
    let exe = std::env::current_exe().context("Could not locate novadive.exe")?;
    let clients = McpClient::from_str_loose(client_arg)?;

    for client in clients {
        let cfg_path = client.config_path_in(&home);
        let preview = if client == McpClient::Codex {
            upsert_codex_config(&cfg_path, &exe, dry_run)?
        } else {
            upsert_mcp_config(&cfg_path, &exe, dry_run)?
        };
        if dry_run {
            println!(
                "[dry-run] Would register NovaDive MCP in {} ({}):\n{}\n",
                client.label(),
                cfg_path.display(),
                preview
            );
        } else {
            println!(
                "Connected {} → {} (command: {} mcp)",
                client.label(),
                cfg_path.display(),
                exe.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_toml_replaces_only_our_tables() {
        let path = std::env::temp_dir().join(format!("nova-codex-{}.toml", std::process::id()));
        std::fs::write(&path, "model = \"m\"\n\n[mcp_servers.buadive]\ncommand = \"old\"\n\n[mcp_servers.other]\ncommand = \"node\"\n").unwrap();
        let out = upsert_codex_config(&path, Path::new(r"C:\nova.exe"), true).unwrap();
        assert!(out.starts_with("model = \"m\""));
        assert!(out.contains("[mcp_servers.other]\ncommand = \"node\""));
        assert!(!out.contains("buadive"));
        assert!(out.contains("command = \"C:\\\\nova.exe\""));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn upserts_novadive_mcp_removes_legacy_buadive_entry_preserving_other_servers_and_bom_strip() {
        let dir = std::env::temp_dir().join(format!("nova-connect-{}", std::process::id()));
        let cfg = McpClient::Cursor.config_path_in(&dir);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        // Seed with UTF-8 BOM, an existing MCP server, and the pre-4.0 buadive entry
        std::fs::write(
            &cfg,
            "\u{feff}{\"theme\":\"dark\",\"mcpServers\":{\"other\":{\"command\":\"node\"},\"buadive\":{\"command\":\"old\",\"args\":[\"mcp\"]}}}",
        )
        .unwrap();

        let exe = PathBuf::from(r"C:\Program Files\NovaDive\novadive.exe");
        // Dry-run previews the change and leaves disk untouched
        let dry = upsert_mcp_config(&cfg, &exe, true).unwrap();
        assert!(dry.contains("\"novadive\""));
        assert!(!dry.contains("\"buadive\""));
        let disk_before = std::fs::read_to_string(&cfg).unwrap();
        assert!(disk_before.contains("\"buadive\""));

        // Real write updates atomically, removes legacy, and preserves `theme` and `other`
        upsert_mcp_config(&cfg, &exe, false).unwrap();
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(written["theme"], "dark");
        assert_eq!(written["mcpServers"]["other"]["command"], "node");
        assert!(written["mcpServers"].get("buadive").is_none());
        assert_eq!(written["mcpServers"]["novadive"]["args"], json!(["mcp"]));

        let _ = std::fs::remove_dir_all(dir);
    }
}
