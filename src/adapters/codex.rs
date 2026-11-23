use crate::adapters::{clean_preview, truncate_text, AgentHomes};
use crate::ir::{AgentKind, SessionInfo, ToolSummary, TurnRole, UniversalSession, UniversalTurn};
use crate::scrubber::normalize_for_compare;
use anyhow::Result;
use chrono::{DateTime, Datelike, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

pub fn list_sessions(
    homes: &AgentHomes,
    project_filter: Option<&Path>,
) -> Result<Vec<SessionInfo>> {
    let sessions_dir = homes.codex_dir.join("sessions");
    if !sessions_dir.is_dir() {
        return Ok(Vec::new());
    }

    let target_norm = project_filter.map(|p| normalize_for_compare(&p.to_string_lossy()));
    let mut items = Vec::new();

    for entry in WalkDir::new(&sessions_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        if let Ok(session) = parse_codex_jsonl(entry.path(), true) {
            if let Some(filter) = &target_norm {
                if normalize_for_compare(&session.source_cwd) != *filter {
                    continue;
                }
            }
            let title = session
                .title
                .clone()
                .unwrap_or_else(|| format!("Codex session {}", session.session_id));
            items.push(SessionInfo {
                agent: AgentKind::Codex,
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
    let sessions_dir = homes.codex_dir.join("sessions");
    if !sessions_dir.is_dir() {
        anyhow::bail!(
            "Codex sessions directory not found: {}",
            sessions_dir.display()
        );
    }

    for entry in WalkDir::new(&sessions_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl")
        {
            continue;
        }
        if let Ok(session) = parse_codex_jsonl(entry.path(), compact) {
            if session.session_id == session_id
                || entry
                    .path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.contains(session_id))
            {
                return Ok(session);
            }
        }
    }

    anyhow::bail!(
        "Codex session `{session_id}` not found under {}",
        sessions_dir.display()
    )
}

fn parse_codex_jsonl(path: &Path, compact: bool) -> Result<UniversalSession> {
    let raw = fs::read_to_string(path)?;
    let fallback_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();

    let mut session_id = fallback_id;
    let mut source_cwd = String::new();
    let mut created_at = None;
    let mut updated_at = None;
    let mut title = None;
    let mut turns: Vec<UniversalTurn> = Vec::new();
    let mut pending_tools: Vec<ToolSummary> = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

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

        let record_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let payload = val.get("payload").unwrap_or(&Value::Null);

        match record_type {
            "session_meta" => {
                if let Some(id) = payload
                    .get("session_id")
                    .or_else(|| payload.get("id"))
                    .and_then(|v| v.as_str())
                {
                    if !id.is_empty() {
                        session_id = id.to_string();
                    }
                }
                if let Some(cwd) = payload.get("cwd").and_then(|v| v.as_str()) {
                    source_cwd = cwd.to_string();
                }
            }
            "response_item" => {
                let item_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match item_type {
                    "message" => {
                        let role_str = payload
                            .get("role")
                            .and_then(|v| v.as_str())
                            .unwrap_or("assistant");
                        let text = extract_codex_message_text(payload.get("content"));
                        if text.trim().is_empty() && pending_tools.is_empty() {
                            continue;
                        }
                        let role = match role_str {
                            "user" => {
                                if title.is_none() && !text.trim().is_empty() {
                                    title = Some(clean_preview(&text, 72));
                                }
                                TurnRole::User
                            }
                            "system" | "developer" => TurnRole::System,
                            _ => TurnRole::Assistant,
                        };
                        let tools = if role == TurnRole::Assistant {
                            std::mem::take(&mut pending_tools)
                        } else {
                            Vec::new()
                        };
                        turns.push(UniversalTurn {
                            role,
                            timestamp: ts,
                            text: if compact {
                                truncate_text(&text, 10000)
                            } else {
                                text
                            },
                            tool_summaries: tools,
                        });
                    }
                    "function_call" | "custom_tool_call" => {
                        let name = payload
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let args_str = payload
                            .get("arguments")
                            .or_else(|| payload.get("input"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pending_tools.push(ToolSummary {
                            tool_name: name.clone(),
                            summary: format!("{name}: {}", clean_preview(args_str, 80)),
                            files_touched: Vec::new(),
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    if !pending_tools.is_empty() {
        turns.push(UniversalTurn {
            role: TurnRole::Assistant,
            timestamp: updated_at,
            text: String::new(),
            tool_summaries: pending_tools,
        });
    }

    Ok(UniversalSession {
        session_id,
        title,
        created_at,
        updated_at,
        source_agent: AgentKind::Codex,
        source_cwd,
        git_branch: None,
        turns,
        artifacts: Vec::new(),
    })
}

fn extract_codex_message_text(content: Option<&Value>) -> String {
    let Some(val) = content else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    let Some(arr) = val.as_array() else {
        return String::new();
    };
    let mut parts = Vec::new();
    for item in arr {
        if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
            parts.push(t.to_string());
        }
    }
    parts.join("\n")
}

/// Writes a UniversalSession into Codex's rollout `.jsonl` format so `codex resume <id>` discovers it.
pub fn write_session(
    homes: &AgentHomes,
    session: &UniversalSession,
    target_cwd: &str,
    handoff_note: Option<&str>,
) -> Result<(String, PathBuf)> {
    let now = Utc::now();
    let day_dir = homes
        .codex_dir
        .join("sessions")
        .join(format!("{:04}", now.year()))
        .join(format!("{:02}", now.month()))
        .join(format!("{:02}", now.day()));
    fs::create_dir_all(&day_dir)?;

    let out_session_id = Uuid::new_v4().to_string();
    let stamp = now.format("%Y-%m-%dT%H-%M-%S");
    let file_name = format!("rollout-{stamp}-{out_session_id}.jsonl");
    let dest_path = day_dir.join(file_name);

    let mut lines = Vec::new();
    let meta = json!({
        "timestamp": now.to_rfc3339(),
        "type": "session_meta",
        "payload": {
            "id": out_session_id,
            "session_id": out_session_id,
            "timestamp": now.to_rfc3339(),
            "cwd": target_cwd,
            "originator": "agentctx",
            "cli_version": "0.1.0",
            "model_provider": "openai"
        }
    });
    lines.push(serde_json::to_string(&meta)?);

    if let Some(note) = handoff_note {
        let seed_user = json!({
            "timestamp": Utc::now().to_rfc3339(),
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{
                    "type": "input_text",
                    "text": format!("[Imported context from {} via agentctx]\n\n{}", session.source_agent, note)
                }]
            }
        });
        lines.push(serde_json::to_string(&seed_user)?);

        let seed_asst = json!({
            "timestamp": Utc::now().to_rfc3339(),
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": "Contexto importado cargado. Listo para continuar desde este punto."
                }]
            }
        });
        lines.push(serde_json::to_string(&seed_asst)?);
    }

    for turn in &session.turns {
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

        let (role, content_type) = match turn.role {
            TurnRole::User => ("user", "input_text"),
            TurnRole::System => ("user", "input_text"),
            TurnRole::Assistant => ("assistant", "output_text"),
        };

        let item = json!({
            "timestamp": ts,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": role,
                "content": [{
                    "type": content_type,
                    "text": text
                }]
            }
        });
        lines.push(serde_json::to_string(&item)?);
    }

    fs::write(&dest_path, format!("{}\n", lines.join("\n")))?;
    Ok((out_session_id, dest_path))
}
