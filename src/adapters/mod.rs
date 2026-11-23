pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod project_config;

use anyhow::Result;
use std::path::PathBuf;

/// Base directories used to locate local agent state. Overridable for testing.
#[derive(Debug, Clone)]
pub struct AgentHomes {
    pub antigravity_dir: PathBuf,
    pub claude_dir: PathBuf,
    pub codex_dir: PathBuf,
}

impl AgentHomes {
    pub fn from_system() -> Result<Self> {
        let home = dirs::home_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not resolve user home directory"))?;
        Ok(Self {
            antigravity_dir: home.join(".gemini").join("antigravity"),
            claude_dir: home.join(".claude"),
            codex_dir: home.join(".codex"),
        })
    }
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
