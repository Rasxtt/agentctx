use crate::adapters::{clean_preview, truncate_text, AgentHomes};
use crate::ir::{AgentKind, SessionInfo, ToolSummary, TurnRole, UniversalSession, UniversalTurn};
use crate::scrubber::{encode_claude_project_slug, normalize_for_compare};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

pub fn list_sessions(
    homes: &AgentHomes,
    project_filter: Option<&Path>,
) -> Result<Vec<SessionInfo>> {
    let projects_dir = homes.claude_dir.join("projects");
    if !projects_dir.is_dir() {
        return Ok(Vec::new());
    }

    let target_norm = project_filter.map(|p| normalize_for_compare(&p.to_string_lossy()));
    let mut items = Vec::new();

    for entry in WalkDir::new(&projects_dir)
        .max_depth(2)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let stem = entry
            .path()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if let Ok(session) = parse_claude_jsonl(&stem, entry.path(), true) {
            if let Some(filter) = &target_norm {
                if normalize_for_compare(&session.source_cwd) != *filter {
                    continue;
                }
            }
            let title = session
                .title
                .clone()
                .unwrap_or_else(|| format!("Claude session {stem}"));
            items.push(SessionInfo {
                agent: AgentKind::ClaudeCode,
                session_id: session.session_id,
                title,
                cwd: session.source_cwd,
                updated_at: session.updated_at,
                turn_count: session.turns.len(),
                source_path: entry.path().to_path_buf(),
            });
        }
    }

    items.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    Ok(items)
}

pub fn read_session(
    homes: &AgentHomes,
    session_id: &str,
    compact: bool,
) -> Result<UniversalSession> {
    let projects_dir = homes.claude_dir.join("projects");
    if !projects_dir.is_dir() {
        anyhow::bail!(
            "Claude projects directory not found: {}",
            projects_dir.display()
        );
    }

    for entry in WalkDir::new(&projects_dir)
        .max_depth(2)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file()
            && entry.path().extension().and_then(|e| e.to_str()) == Some("jsonl")
        {
            let stem = entry
                .path()
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if stem == session_id {
                return parse_claude_jsonl(session_id, entry.path(), compact);
            }
        }
    }

    anyhow::bail!(
        "Claude Code session `{session_id}` not found under {}",
        projects_dir.display()
    )
}

fn parse_claude_jsonl(fallback_id: &str, path: &Path, compact: bool) -> Result<UniversalSession> {
    let raw = fs::read_to_string(path)?;
    let mut session_id = fallback_id.to_string();
    let mut source_cwd = String::new();
    let mut git_branch = None;
    let mut created_at = None;
    let mut updated_at = None;
    let mut title = None;
    let mut turns = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        if let Some(sid) = val.get("sessionId").and_then(|v| v.as_str()) {
            if !sid.is_empty() {
                session_id = sid.to_string();
            }
        }
        if source_cwd.is_empty() {
            if let Some(cwd) = val.get("cwd").and_then(|v| v.as_str()) {
                source_cwd = cwd.to_string();
            }
        }
        if git_branch.is_none() {
            git_branch = val
                .get("gitBranch")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }

        let ts = val
            .get("timestamp")
            .and_then(|v| v.as_str())
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        if created_at.is_none() {
            created_at = ts;
        }
        if ts.is_some() {
            updated_at = ts;
        }

        let entry_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match entry_type {
            "user" => {
                if let Some(content) = val.get("message").and_then(|m| m.get("content")) {
                    let (text, tool_outputs) = extract_claude_content(content);
                    if !text.trim().is_empty() {
                        if title.is_none() {
                            title = Some(clean_preview(&text, 72));
                        }
                        turns.push(UniversalTurn {
                            role: TurnRole::User,
                            timestamp: ts,
                            text: if compact {
                                truncate_text(&text, 8000)
                            } else {
                                text
                            },
                            tool_summaries: Vec::new(),
                        });
                    } else if !tool_outputs.is_empty() && !compact {
                        turns.push(UniversalTurn {
                            role: TurnRole::System,
                            timestamp: ts,
                            text: truncate_text(&tool_outputs.join("\n"), 2000),
                            tool_summaries: Vec::new(),
                        });
                    }
                }
            }
            "assistant" => {
                if let Some(content) = val.get("message").and_then(|m| m.get("content")) {
                    let (text, tool_summaries) = extract_claude_assistant_content(content);
                    if !text.trim().is_empty() || !tool_summaries.is_empty() {
                        turns.push(UniversalTurn {
                            role: TurnRole::Assistant,
                            timestamp: ts,
                            text: if compact {
                                truncate_text(&text, 12000)
                            } else {
                                text
                            },
                            tool_summaries,
                        });
                    }
                }
            }
            "summary" => {
                if let Some(summary) = val.get("summary").and_then(|v| v.as_str()) {
                    if title.is_none() && !summary.trim().is_empty() {
                        title = Some(clean_preview(summary, 72));
                    }
                }
            }
            _ => {}
        }
    }

    Ok(UniversalSession {
        session_id,
        title,
        created_at,
        updated_at,
        source_agent: AgentKind::ClaudeCode,
        source_cwd,
        git_branch,
        turns,
        artifacts: Vec::new(),
    })
}

fn extract_claude_content(content: &Value) -> (String, Vec<String>) {
    if let Some(s) = content.as_str() {
        return (s.to_string(), Vec::new());
    }
    let mut texts = Vec::new();
    let mut tool_results = Vec::new();
    if let Some(arr) = content.as_array() {
        for block in arr {
            let btype = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match btype {
                "text" => {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        texts.push(t.to_string());
                    }
                }
                "tool_result" => {
                    if let Some(t) = block.get("content").and_then(|v| v.as_str()) {
                        tool_results.push(clean_preview(t, 120));
                    }
                }
                _ => {}
            }
        }
    }
    (texts.join("\n"), tool_results)
}

fn extract_claude_assistant_content(content: &Value) -> (String, Vec<ToolSummary>) {
    if let Some(s) = content.as_str() {
        return (s.to_string(), Vec::new());
    }
    let mut texts = Vec::new();
    let mut tools = Vec::new();
    if let Some(arr) = content.as_array() {
        for block in arr {
            let btype = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match btype {
                "text" => {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        texts.push(t.to_string());
                    }
                }
                "tool_use" => {
                    let name = block
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    let input = block.get("input").cloned().unwrap_or(Value::Null);
                    let mut files = Vec::new();
                    if let Some(fp) = input
                        .get("file_path")
                        .or_else(|| input.get("path"))
                        .and_then(|v| v.as_str())
                    {
                        files.push(fp.to_string());
                    }
                    let summary = if let Some(cmd) = input.get("command").and_then(|v| v.as_str()) {
                        format!("cmd: {}", clean_preview(cmd, 80))
                    } else if let Some(f) = files.first() {
                        format!("{name}: {f}")
                    } else {
                        name.clone()
                    };
                    tools.push(ToolSummary {
                        tool_name: name,
                        summary,
                        files_touched: files,
                    });
                }
                _ => {}
            }
        }
    }
    (texts.join("\n"), tools)
}

/// Writes a UniversalSession into Claude Code's native `.jsonl` store so `claude --resume <id>` works.
pub fn write_session(
    homes: &AgentHomes,
    session: &UniversalSession,
    target_cwd: &str,
    git_branch: Option<&str>,
    handoff_note: Option<&str>,
    force: bool,
) -> Result<(String, PathBuf)> {
    let slug = encode_claude_project_slug(target_cwd);
    let project_dir = homes.claude_dir.join("projects").join(&slug);
    fs::create_dir_all(&project_dir)?;

    let out_session_id = Uuid::new_v4().to_string();
    let dest_path = project_dir.join(format!("{out_session_id}.jsonl"));
    if dest_path.exists() && !force {
        let backup = project_dir.join(format!("{out_session_id}.jsonl.bak"));
        fs::copy(&dest_path, &backup)
            .with_context(|| format!("Failed to backup {}", dest_path.display()))?;
    }

    let mut lines = Vec::new();
    let mut parent_uuid: Option<String> = None;
    let branch = git_branch
        .or(session.git_branch.as_deref())
        .unwrap_or("main");

    if let Some(note) = handoff_note {
        let user_uuid = Uuid::new_v4().to_string();
        let ts = Utc::now().to_rfc3339();
        let seed_user = json!({
            "type": "user",
            "uuid": user_uuid,
            "parentUuid": parent_uuid,
            "timestamp": ts,
            "sessionId": out_session_id,
            "cwd": target_cwd,
            "gitBranch": branch,
            "version": "2.1.0",
            "message": {
                "role": "user",
                "content": format!("[Imported context from {} via agentctx]\n\n{}", session.source_agent, note)
            }
        });
        lines.push(serde_json::to_string(&seed_user)?);
        parent_uuid = Some(user_uuid);

        let asst_uuid = Uuid::new_v4().to_string();
        let seed_asst = json!({
            "type": "assistant",
            "uuid": asst_uuid,
            "parentUuid": parent_uuid,
            "timestamp": Utc::now().to_rfc3339(),
            "sessionId": out_session_id,
            "cwd": target_cwd,
            "gitBranch": branch,
            "version": "2.1.0",
            "message": {
                "role": "assistant",
                "content": [
                    { "type": "text", "text": "Entendido. He cargado el contexto importado del proyecto y el historial previo para continuar." }
                ]
            }
        });
        lines.push(serde_json::to_string(&seed_asst)?);
        parent_uuid = Some(asst_uuid);
    }

    for turn in &session.turns {
        let uuid = Uuid::new_v4().to_string();
        let ts = turn.timestamp.unwrap_or_else(Utc::now).to_rfc3339();

        let mut text = turn.text.trim().to_string();
        if !turn.tool_summaries.is_empty() {
            let tools_block = turn
                .tool_summaries
                .iter()
                .map(|t| format!("- `{}`: {}", t.tool_name, t.summary))
                .collect::<Vec<_>>()
                .join("\n");
            if text.is_empty() {
                text = format!("[Acciones realizadas]\n{tools_block}");
            } else {
                text = format!("{text}\n\n[Acciones realizadas]\n{tools_block}");
            }
        }
        if text.is_empty() {
            continue;
        }

        let record = match turn.role {
            TurnRole::User | TurnRole::System => json!({
                "type": "user",
                "uuid": uuid,
                "parentUuid": parent_uuid,
                "timestamp": ts,
                "sessionId": out_session_id,
                "cwd": target_cwd,
                "gitBranch": branch,
                "version": "2.1.0",
                "message": {
                    "role": "user",
                    "content": text
                }
            }),
            TurnRole::Assistant => json!({
                "type": "assistant",
                "uuid": uuid,
                "parentUuid": parent_uuid,
                "timestamp": ts,
                "sessionId": out_session_id,
                "cwd": target_cwd,
                "gitBranch": branch,
                "version": "2.1.0",
                "message": {
                    "role": "assistant",
                    "content": [{ "type": "text", "text": text }]
                }
            }),
        };

        lines.push(serde_json::to_string(&record)?);
        parent_uuid = Some(uuid);
    }

    fs::write(&dest_path, format!("{}\n", lines.join("\n")))?;
    Ok((out_session_id, dest_path))
}
