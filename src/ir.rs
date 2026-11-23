use chrono::{DateTime, Utc};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum AgentKind {
    Antigravity,
    #[value(name = "claude", alias = "claude-code")]
    ClaudeCode,
    Codex,
}

impl fmt::Display for AgentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AgentKind::Antigravity => write!(f, "antigravity"),
            AgentKind::ClaudeCode => write!(f, "claude-code"),
            AgentKind::Codex => write!(f, "codex"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: String,
    pub bundle_id: String,
    pub created_at: DateTime<Utc>,
    pub source_agent: AgentKind,
    pub source_os: String,
    pub source_project_path: String,
    pub git: Option<GitState>,
    pub compact: bool,
    pub redacted_secrets_count: usize,
    pub session_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitState {
    pub remote: Option<String>,
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    pub dirty: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub rules: Vec<RuleFile>,
    pub skills: Vec<SkillDir>,
    pub mcp_servers: Vec<McpServer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleFile {
    pub name: String,
    pub relative_source: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDir {
    pub name: String,
    pub files: Vec<RelativeFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelativeFile {
    pub relative_path: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct NativeFile {
    pub relative_path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    /// Only env variable names are stored to avoid leaking secrets.
    pub env_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniversalSession {
    pub session_id: String,
    pub title: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub source_agent: AgentKind,
    pub source_cwd: String,
    pub git_branch: Option<String>,
    pub turns: Vec<UniversalTurn>,
    pub artifacts: Vec<RelativeFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TurnRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniversalTurn {
    pub role: TurnRole,
    pub timestamp: Option<DateTime<Utc>>,
    pub text: String,
    pub tool_summaries: Vec<ToolSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSummary {
    pub tool_name: String,
    pub summary: String,
    pub files_touched: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub agent: AgentKind,
    pub session_id: String,
    pub title: String,
    pub cwd: String,
    pub updated_at: Option<DateTime<Utc>>,
    pub turn_count: usize,
    pub source_path: std::path::PathBuf,
}
