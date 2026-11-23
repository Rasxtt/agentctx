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
