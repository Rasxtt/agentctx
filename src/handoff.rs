use crate::adapters::clean_preview;
use crate::ir::{Manifest, ProjectConfig, TurnRole, UniversalSession};
use std::collections::BTreeSet;

/// Generates a concise handoff summary markdown document from a bundle's session and metadata.
pub fn generate_handoff(
    manifest: &Manifest,
    session: &UniversalSession,
    config: &ProjectConfig,
) -> String {
    let mut out = String::new();
    out.push_str("# Context Handoff (via `agentctx`)\n\n");
    out.push_str(&format!(
        "- **Source Agent:** `{}`\n",
        manifest.source_agent
    ));
    out.push_str(&format!("- **Source OS:** `{}`\n", manifest.source_os));
    out.push_str(&format!(
        "- **Source Path:** `{}`\n",
        manifest.source_project_path
    ));
    out.push_str(&format!("- **Session ID:** `{}`\n", session.session_id));

    if let Some(git) = &manifest.git {
        if let Some(branch) = &git.branch {
            out.push_str(&format!("- **Git Branch:** `{branch}`\n"));
        }
        if let Some(sha) = &git.commit_sha {
            let short = sha.chars().take(12).collect::<String>();
            out.push_str(&format!("- **Git Commit:** `{short}`\n"));
        }
        if git.dirty {
            out.push_str(
                "- **Working Tree:** dirty (uncommitted changes existed at export time)\n",
            );
        }
    }

    if !config.rules.is_empty() || !config.skills.is_empty() || !config.mcp_servers.is_empty() {
        out.push_str(&format!(
            "- **Config Included:** {} rule(s), {} skill(s), {} MCP server(s)\n",
            config.rules.len(),
            config.skills.len(),
            config.mcp_servers.len()
        ));
    }

    let mut files_touched = BTreeSet::new();
    for turn in &session.turns {
        for tool in &turn.tool_summaries {
            for f in &tool.files_touched {
                if !is_internal_agent_path(f) {
                    files_touched.insert(f.clone());
                }
            }
        }
    }

    if !files_touched.is_empty() {
        out.push_str("\n## Files Referenced / Touched\n\n");
        for f in files_touched.iter().take(25) {
            out.push_str(&format!("- `{f}`\n"));
        }
    }

    if !session.artifacts.is_empty() {
        out.push_str("\n## Artifacts Included\n\n");
        for art in &session.artifacts {
            out.push_str(&format!("- `{}`\n", art.relative_path));
        }
    }

    let recent_user: Vec<_> = session
        .turns
        .iter()
        .filter(|t| t.role == TurnRole::User && !t.text.trim().is_empty())
        .rev()
        .take(3)
        .collect();

    if !recent_user.is_empty() {
        out.push_str("\n## Latest User Requests\n\n");
        for t in recent_user.into_iter().rev() {
            out.push_str(&format!("- {}\n", clean_preview(&t.text, 160)));
        }
    }

    if let Some(last_asst) = session
        .turns
        .iter()
        .rev()
        .find(|t| t.role == TurnRole::Assistant && !t.text.trim().is_empty())
    {
        out.push_str("\n## Latest Assistant State\n\n");
        out.push_str(&clean_preview(&last_asst.text, 400));
        out.push('\n');
    }

    out
}

fn is_internal_agent_path(path: &str) -> bool {
    let norm = path.replace('\\', "/").to_lowercase();
    norm.contains("/.gemini/antigravity/brain/")
        || norm.contains("/.gemini/antigravity/builtin/")
        || norm.contains("/.system_generated/")
}
