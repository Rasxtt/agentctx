use crate::adapters::{clean_preview, truncate_text, AgentHomes};
use crate::ir::{
    AgentKind, RelativeFile, SessionInfo, ToolSummary, TurnRole, UniversalSession, UniversalTurn,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub fn list_sessions(homes: &AgentHomes) -> Result<Vec<SessionInfo>> {
    let brain_dir = homes.antigravity_dir.join("brain");
    if !brain_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();
    for entry in fs::read_dir(&brain_dir)? {
        let entry = entry?;
        if !entry.path().is_dir() {
            continue;
        }
        let session_id = entry.file_name().to_string_lossy().to_string();
        let transcript = find_transcript_path(&entry.path(), true);
        let Some(transcript_path) = transcript else {
            continue;
        };

        if let Ok(session) = parse_transcript(&session_id, &transcript_path, &entry.path(), true) {
            let title = session
                .title
                .clone()
                .unwrap_or_else(|| format!("Antigravity session {session_id}"));
            items.push(SessionInfo {
                agent: AgentKind::Antigravity,
                session_id,
                title,
                cwd: session.source_cwd,
                updated_at: session.updated_at,
                turn_count: session.turns.len(),
                source_path: transcript_path,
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
    fallback_cwd: &str,
) -> Result<UniversalSession> {
    let conv_dir = homes.antigravity_dir.join("brain").join(session_id);
    if !conv_dir.is_dir() {
        anyhow::bail!(
            "Antigravity session directory not found: {}",
            conv_dir.display()
        );
    }
    let transcript_path = find_transcript_path(&conv_dir, compact)
        .with_context(|| format!("No transcript.jsonl found inside {}", conv_dir.display()))?;
    let mut session = parse_transcript(session_id, &transcript_path, &conv_dir, compact)?;
    if session.source_cwd.is_empty() {
        session.source_cwd = fallback_cwd.to_string();
    }
    Ok(session)
}

fn find_transcript_path(conv_dir: &Path, compact: bool) -> Option<PathBuf> {
    let logs = conv_dir.join(".system_generated").join("logs");
    let compact_path = logs.join("transcript.jsonl");
    let full_path = logs.join("transcript_full.jsonl");
    if !compact && full_path.is_file() {
        Some(full_path)
    } else if compact_path.is_file() {
        Some(compact_path)
    } else if full_path.is_file() {
        Some(full_path)
    } else {
        None
    }
}

fn parse_transcript(
    session_id: &str,
    transcript_path: &Path,
    conv_dir: &Path,
    compact: bool,
) -> Result<UniversalSession> {
    let raw = fs::read_to_string(transcript_path)?;
    let mut turns = Vec::new();
    let mut created_at: Option<DateTime<Utc>> = None;
    let mut updated_at: Option<DateTime<Utc>> = None;
    let mut title: Option<String> = None;
    let mut inferred_cwd = String::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        let ts = val
            .get("created_at")
            .and_then(|v| v.as_str())
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        if created_at.is_none() {
            created_at = ts;
        }
        if ts.is_some() {
            updated_at = ts;
        }

        let step_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let source = val.get("source").and_then(|v| v.as_str()).unwrap_or("");
        let raw_content = val.get("content").and_then(|v| v.as_str()).unwrap_or("");

        match step_type {
            "USER_INPUT" => {
                let cleaned = extract_user_request(raw_content);
                if cleaned.is_empty() {
                    continue;
                }
                if title.is_none() {
                    title = Some(clean_preview(&cleaned, 72));
                }
                let text = if compact {
                    truncate_text(&cleaned, 8000)
                } else {
                    cleaned
                };
                turns.push(UniversalTurn {
                    role: TurnRole::User,
                    timestamp: ts,
                    text,
                    tool_summaries: Vec::new(),
                });
            }
            "PLANNER_RESPONSE" => {
                let mut tool_summaries = Vec::new();
                if let Some(calls) = val.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let name = call
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let args_val = call.get("args").cloned().unwrap_or(Value::Null);
                        let (summary, files) = summarize_tool_call(&name, &args_val);
                        if inferred_cwd.is_empty() {
                            if let Some(first) = files.first() {
                                if let Some(parent) = Path::new(first).parent() {
                                    let p = parent.to_string_lossy().to_string();
                                    if !p.contains(".gemini") {
                                        inferred_cwd = p;
                                    }
                                }
                            }
                        }
                        tool_summaries.push(ToolSummary {
                            tool_name: name,
                            summary,
                            files_touched: files,
                        });
                    }
                }

                let text = if compact {
                    truncate_text(raw_content, 12000)
                } else {
                    raw_content.to_string()
                };

                if !text.trim().is_empty() || !tool_summaries.is_empty() {
                    turns.push(UniversalTurn {
                        role: TurnRole::Assistant,
                        timestamp: ts,
                        text,
                        tool_summaries,
                    });
                }
            }
            _ => {
                if source == "USER_EXPLICIT" && !raw_content.trim().is_empty() {
                    turns.push(UniversalTurn {
                        role: TurnRole::User,
                        timestamp: ts,
                        text: extract_user_request(raw_content),
                        tool_summaries: Vec::new(),
                    });
                }
            }
        }
    }

    let mut artifacts = Vec::new();
    for entry in WalkDir::new(conv_dir)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(conv_dir)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with(".system_generated") || rel.starts_with("scratch/") {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if matches!(
            ext.as_str(),
            "md" | "txt" | "json" | "toml" | "yaml" | "yml"
        ) {
            if let Ok(content) = fs::read_to_string(entry.path()) {
                artifacts.push(RelativeFile {
                    relative_path: rel,
                    content,
                });
            }
        }
    }

    Ok(UniversalSession {
        session_id: session_id.to_string(),
        title,
        created_at,
        updated_at,
        source_agent: AgentKind::Antigravity,
        source_cwd: inferred_cwd,
        git_branch: None,
        turns,
        artifacts,
    })
}

fn extract_user_request(raw: &str) -> String {
    if let Some(start) = raw.find("<USER_REQUEST>") {
        let after = &raw[start + "<USER_REQUEST>".len()..];
        if let Some(end) = after.find("</USER_REQUEST>") {
            return after[..end].trim().to_string();
        }
    }
    raw.trim().to_string()
}

fn decode_antigravity_arg(raw: &str) -> String {
    if raw.starts_with('"') && raw.ends_with('"') {
        if let Ok(decoded) = serde_json::from_str::<String>(raw) {
            return decoded;
        }
    }
    raw.trim_matches('"').to_string()
}

fn summarize_tool_call(name: &str, args: &Value) -> (String, Vec<String>) {
    let mut files = Vec::new();
    let Some(obj) = args.as_object() else {
        return (name.to_string(), files);
    };

    for key in ["Path", "path", "TargetFile", "file_path"] {
        if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
            let cleaned = decode_antigravity_arg(val);
            if !cleaned.is_empty() {
                files.push(cleaned);
            }
        }
    }

    if let Some(cmd) = obj.get("CommandLine").and_then(|v| v.as_str()) {
        let decoded = decode_antigravity_arg(cmd);
        return (format!("cmd: {}", clean_preview(&decoded, 80)), files);
    }
    if let Some(query) = obj.get("query").and_then(|v| v.as_str()) {
        let decoded = decode_antigravity_arg(query);
        return (format!("search: {}", clean_preview(&decoded, 80)), files);
    }
    if let Some(first) = files.first() {
        return (format!("{name}: {first}"), files);
    }

    (name.to_string(), files)
}

/// Writes imported session context into `.agents/context/` for Antigravity without modifying binary `.pb` files.
pub fn write_context_into_project(
    project_dir: &Path,
    session: &UniversalSession,
    handoff_markdown: &str,
) -> Result<Vec<PathBuf>> {
    let ctx_dir = project_dir.join(".agents").join("context");
    fs::create_dir_all(&ctx_dir)?;
    let mut written = Vec::new();

    let handoff_path = ctx_dir.join(format!("handoff-{}.md", session.session_id));
    fs::write(&handoff_path, handoff_markdown)?;
    written.push(handoff_path);

    let mut transcript_md = String::new();
    transcript_md.push_str(&format!(
        "# Imported Session `{}` (from {})\n\n",
        session.session_id, session.source_agent
    ));
    for turn in &session.turns {
        let label = match turn.role {
            TurnRole::User => "User",
            TurnRole::Assistant => "Assistant",
            TurnRole::System => "System",
        };
        transcript_md.push_str(&format!("## {label}\n\n{}\n\n", turn.text.trim()));
        if !turn.tool_summaries.is_empty() {
            transcript_md.push_str("**Tools:**\n");
            for t in &turn.tool_summaries {
                transcript_md.push_str(&format!("- `{}`: {}\n", t.tool_name, t.summary));
            }
            transcript_md.push('\n');
        }
    }

    let session_md_path = ctx_dir.join(format!("session-{}.md", session.session_id));
    fs::write(&session_md_path, transcript_md)?;
    written.push(session_md_path);

    for art in &session.artifacts {
        let dest = ctx_dir
            .join("artifacts")
            .join(&session.session_id)
            .join(&art.relative_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dest, &art.content)?;
        written.push(dest);
    }

    Ok(written)
}
