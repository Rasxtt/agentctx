use crate::adapters::{
    clean_preview, derive_display_title, read_text_lossy, truncate_text, AgentHomes,
};
use crate::ir::{AgentKind, SessionInfo, ToolSummary, TurnRole, UniversalSession, UniversalTurn};
use crate::scrubber::{encode_claude_project_slug, normalize_for_compare};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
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
        // Subagent transcripts are not conversations the user can resume.
        if stem.starts_with("agent-") {
            continue;
        }
        if let Ok(session) = parse_claude_jsonl(&stem, entry.path(), true) {
            if let Some(filter) = &target_norm {
                if normalize_for_compare(&session.source_cwd) != *filter {
                    continue;
                }
            }
            let title = derive_display_title(
                session.title.as_deref(),
                &session.source_cwd,
                &session.session_id,
            );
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

fn parse_claude_jsonl(file_id: &str, path: &Path, compact: bool) -> Result<UniversalSession> {
    let raw = read_text_lossy(path)?;
    // The file name is the id `claude --resume` accepts. Forks keep the parent's id inside the file.
    let session_id = file_id.to_string();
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
            "custom-title" => {
                if let Some(ct) = val.get("customTitle").and_then(|v| v.as_str()) {
                    if !ct.trim().is_empty() {
                        title = Some(clean_preview(ct, 80));
                    }
                }
            }
            "summary" => {
                if let Some(summary) = val.get("summary").and_then(|v| v.as_str()) {
                    if title.is_none() && !summary.trim().is_empty() {
                        title = Some(clean_preview(summary, 80));
                    }
                }
            }
            _ => {}
        }
    }

    let resolved_title = derive_display_title(title.as_deref(), &source_cwd, &session_id);

    Ok(UniversalSession {
        session_id,
        title: Some(resolved_title),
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

/// Writes a UniversalSession into Claude Code's `.jsonl`, `sessions-index.json`, and `history.jsonl`.
#[allow(clippy::too_many_arguments)]
pub fn write_session(
    homes: &AgentHomes,
    session: &UniversalSession,
    target_cwd: &str,
    display_title: &str,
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
    lines.push(serde_json::to_string(&json!({
        "type": "permission-mode",
        "permissionMode": "default",
        "sessionId": out_session_id
    }))?);
    lines.push(serde_json::to_string(&json!({
        "type": "custom-title",
        "customTitle": display_title,
        "sessionId": out_session_id
    }))?);
    lines.push(serde_json::to_string(&json!({
        "type": "summary",
        "summary": display_title
    }))?);

    let mut parent_uuid: Option<String> = None;
    let branch = git_branch
        .or(session.git_branch.as_deref())
        .unwrap_or("main");
    let mut message_count = 0usize;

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
        message_count += 1;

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
                    { "type": "text", "text": format!("Entendido. He cargado el contexto de **{display_title}** para continuar.") }
                ]
            }
        });
        lines.push(serde_json::to_string(&seed_asst)?);
        parent_uuid = Some(asst_uuid);
        message_count += 1;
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
        message_count += 1;
    }

    fs::write(&dest_path, format!("{}\n", lines.join("\n")))?;
    upsert_sessions_index(
        &project_dir,
        &out_session_id,
        &dest_path,
        display_title,
        message_count,
        branch,
        target_cwd,
    )?;
    append_claude_history(
        &homes.claude_dir,
        display_title,
        target_cwd,
        &out_session_id,
    )?;
    Ok((out_session_id, dest_path))
}

fn upsert_sessions_index(
    project_dir: &Path,
    session_id: &str,
    full_path: &Path,
    display_title: &str,
    message_count: usize,
    git_branch: &str,
    project_path: &str,
) -> Result<()> {
    let idx_path = project_dir.join("sessions-index.json");
    let now = Utc::now();
    let mut root = if idx_path.is_file() {
        fs::read_to_string(&idx_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_else(|| json!({ "version": 1, "entries": [] }))
    } else {
        json!({ "version": 1, "entries": [] })
    };

    let entry = json!({
        "sessionId": session_id,
        "fullPath": full_path.to_string_lossy(),
        "fileMtime": now.timestamp_millis(),
        "firstPrompt": display_title,
        "customTitle": display_title,
        "summary": display_title,
        "messageCount": message_count,
        "created": now.to_rfc3339(),
        "modified": now.to_rfc3339(),
        "gitBranch": git_branch,
        "projectPath": project_path,
        "isSidechain": false
    });

    if let Some(arr) = root.get_mut("entries").and_then(|v| v.as_array_mut()) {
        arr.retain(|item| item.get("sessionId").and_then(|v| v.as_str()) != Some(session_id));
        arr.push(entry);
    }
    fs::write(&idx_path, serde_json::to_string_pretty(&root)?)?;
    Ok(())
}

fn append_claude_history(
    claude_dir: &Path,
    display_title: &str,
    project_path: &str,
    session_id: &str,
) -> Result<()> {
    fs::create_dir_all(claude_dir)?;
    let hist_path = claude_dir.join("history.jsonl");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&hist_path)?;
    let line = json!({
        "display": display_title,
        "pastedContents": {},
        "timestamp": Utc::now().timestamp_millis(),
        "project": project_path,
        "sessionId": session_id
    });
    writeln!(file, "{}", serde_json::to_string(&line)?)?;
    Ok(())
}
