pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod project_config;

use crate::ir::UniversalSession;
use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Base directories used to locate local agent state. Overridable for testing.
#[derive(Debug, Clone)]
pub struct AgentHomes {
    pub antigravity_dir: PathBuf,
    pub claude_dir: PathBuf,
    pub codex_dir: PathBuf,
}

impl AgentHomes {
    pub fn from_system() -> Result<Self> {
        let base_home = match std::env::var_os("AGENTCTX_HOME") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => dirs::home_dir()
                .ok_or_else(|| anyhow::anyhow!("Could not resolve user home directory"))?,
        };

        let antigravity_dir = env_path("AGENTCTX_ANTIGRAVITY_DIR")
            .unwrap_or_else(|| base_home.join(".gemini").join("antigravity"));
        let claude_dir =
            env_path("AGENTCTX_CLAUDE_DIR").unwrap_or_else(|| base_home.join(".claude"));
        let codex_dir = env_path("AGENTCTX_CODEX_DIR").unwrap_or_else(|| base_home.join(".codex"));

        Ok(Self {
            antigravity_dir,
            claude_dir,
            codex_dir,
        })
    }
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Whether `rel` stays inside the folder it is joined to, on every operating system.
pub fn is_safe_rel_path(rel: &str) -> bool {
    !rel.is_empty()
        && !(cfg!(windows) && rel.contains(':'))
        && rel.split(['/', '\\']).all(|part| part != "..")
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Reads a text file, replacing invalid UTF-8 so one bad byte does not hide a whole session.
pub(crate) fn read_text_lossy(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// Copies a SQLite database, including changes still held in its `-wal` file.
pub(crate) fn copy_sqlite(src: &Path, dest: &Path) -> Result<()> {
    let src_conn = Connection::open_with_flags(
        src,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut dst_conn = Connection::open(dest)?;
    let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)?;
    backup
        .run_to_completion(100, Duration::from_millis(10), None)
        .with_context(|| format!("Failed to copy {}", src.display()))
}

/// Writes a file, first copying any different existing content to `<name>.agentctx-bak[-N]`.
pub(crate) fn write_with_backup(path: &Path, content: &str) -> Result<()> {
    if let Ok(existing) = std::fs::read(path) {
        if existing == content.as_bytes() {
            return Ok(());
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let backup = (0..)
            .map(|n| match n {
                0 => path.with_file_name(format!("{name}.agentctx-bak")),
                n => path.with_file_name(format!("{name}.agentctx-bak-{n}")),
            })
            .find(|p| !p.exists())
            .context("No free backup name")?;
        std::fs::write(&backup, existing)
            .with_context(|| format!("Could not back up {}", path.display()))?;
    }
    std::fs::write(path, content).with_context(|| format!("Could not write {}", path.display()))
}

pub fn clean_preview(text: &str, max_chars: usize) -> String {
    let single_line = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if single_line.chars().count() <= max_chars {
        single_line
    } else {
        let truncated: String = single_line
            .chars()
            .take(max_chars.saturating_sub(3))
            .collect();
        format!("{truncated}...")
    }
}

pub fn truncate_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let head: String = text.chars().take(max_chars).collect();
        format!("{head}\n...[truncated]")
    }
}

pub fn project_name_from_path(path: &str) -> Option<String> {
    let cleaned = path
        .trim()
        .strip_prefix(r"\\?\")
        .unwrap_or(path.trim())
        .trim_end_matches(['/', '\\']);
    if cleaned.is_empty() {
        return None;
    }
    Path::new(cleaned)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Picks a clean display title using an explicit conversation name or project folder fallback (never raw first prompt).
pub fn derive_display_title(
    explicit_title: Option<&str>,
    project_path: &str,
    session_id: &str,
) -> String {
    if let Some(title) = explicit_title {
        let cleaned = clean_preview(title, 80);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    let short_id: String = session_id.chars().take(8).collect();
    if let Some(proj) = project_name_from_path(project_path) {
        format!("{proj} ({short_id})")
    } else {
        format!("Session {short_id}")
    }
}

/// Formats the target conversation title shown in UI sidebars when importing/migrating.
pub fn format_target_title(
    override_title: Option<&str>,
    session: &UniversalSession,
    target_cwd: &str,
) -> String {
    if let Some(t) = override_title {
        let cleaned = clean_preview(t, 80);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    let proj_name = project_name_from_path(target_cwd);
    if let Some(title) = &session.title {
        let cleaned = clean_preview(title, 72);
        if !cleaned.is_empty() {
            if let Some(proj) = &proj_name {
                if !cleaned.to_lowercase().contains(&proj.to_lowercase()) {
                    return format!("[{proj}] {cleaned}");
                }
            }
            return cleaned;
        }
    }
    match proj_name {
        Some(proj) => format!("[{proj}] Imported from {}", session.source_agent),
        None => format!("Imported from {}", session.source_agent),
    }
}
