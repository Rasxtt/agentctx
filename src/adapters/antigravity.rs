use crate::adapters::{
    clean_preview, copy_sqlite, derive_display_title, is_safe_rel_path, read_text_lossy,
    truncate_text, AgentHomes,
};
use crate::ir::{
    AgentKind, NativeFile, RelativeFile, SessionInfo, ToolSummary, TurnRole, UniversalSession,
    UniversalTurn,
};
use crate::scrubber::is_same_project;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default)]
struct SummaryMeta {
    title: Option<String>,
    workspace_path: Option<String>,
}

fn load_summary_metadata(antigravity_dir: &Path) -> HashMap<String, SummaryMeta> {
    let mut map = HashMap::new();
    let db_path = antigravity_dir.join("conversation_summaries.db");
    if !db_path.is_file() {
        return map;
    }

    let Ok(conn) = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return map;
    };

    let Ok(mut stmt) =
        conn.prepare("SELECT conversation_id, title, workspace_uris FROM conversation_summaries")
    else {
        return map;
    };

    let Ok(rows) = stmt.query_map([], |row| {
        let id: String = row.get(0)?;
        let title: Option<String> = row.get(1)?;
        let uris: Option<String> = row.get(2)?;
        Ok((id, title, uris))
    }) else {
        return map;
    };

    for row in rows.flatten() {
        let (id, title, uris) = row;
        let clean_title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let workspace_path = uris.as_deref().and_then(parse_first_workspace_uri);
        map.insert(
            id,
            SummaryMeta {
                title: clean_title,
                workspace_path,
            },
        );
    }

    map
}

fn parse_first_workspace_uri(raw: &str) -> Option<String> {
    let candidate = if let Ok(arr) = serde_json::from_str::<Vec<String>>(raw.trim()) {
        arr.into_iter().find(|s| !s.trim().is_empty())?
    } else {
        raw.split([',', '\n', ';'])
            .map(|s| s.trim().trim_matches(['[', ']', '"', '\''].as_slice()))
            .find(|s| !s.is_empty())?
            .to_string()
    };

    if let Some(rest) = candidate.strip_prefix("file:///") {
        let decoded = percent_decode(rest);
        #[cfg(windows)]
        {
            return Some(decoded.replace('/', "\\"));
        }
        #[cfg(not(windows))]
        {
            return Some(format!("/{decoded}"));
        }
    }
    Some(candidate)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_path(path: &str) -> String {
    path.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn list_sessions(homes: &AgentHomes) -> Result<Vec<SessionInfo>> {
    let brain_dir = homes.antigravity_dir.join("brain");
    if !brain_dir.is_dir() {
        return Ok(Vec::new());
    }

    let summaries = load_summary_metadata(&homes.antigravity_dir);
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

        if let Ok(mut session) =
            parse_transcript(&session_id, &transcript_path, &entry.path(), true)
        {
            let meta = summaries.get(&session_id);
            if let Some(ws) = meta.and_then(|m| m.workspace_path.as_ref()) {
                if !ws.is_empty() {
                    session.source_cwd = ws.clone();
                }
            }
            let title = derive_display_title(
                meta.and_then(|m| m.title.as_deref()),
                &session.source_cwd,
                &session_id,
            );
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

    let summaries = load_summary_metadata(&homes.antigravity_dir);
    let meta = summaries.get(session_id);
    if let Some(ws) = meta.and_then(|m| m.workspace_path.as_ref()) {
        if !ws.is_empty() {
            session.source_cwd = ws.clone();
        }
    }
    // Without workspace data the folder is a guess from the first file touched, often a subfolder.
    let known = meta.is_some_and(|m| m.workspace_path.as_ref().is_some_and(|w| !w.is_empty()));
    if session.source_cwd.is_empty()
        || (!known && is_same_project(&session.source_cwd, Path::new(fallback_cwd), true))
    {
        session.source_cwd = fallback_cwd.to_string();
    }
    session.title = Some(derive_display_title(
        meta.and_then(|m| m.title.as_deref()),
        &session.source_cwd,
        session_id,
    ));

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
    let raw = read_text_lossy(transcript_path)?;
    let mut turns = Vec::new();
    let mut created_at: Option<DateTime<Utc>> = None;
    let mut updated_at: Option<DateTime<Utc>> = None;
    let title: Option<String> = None;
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

    let rules_dir = project_dir.join(".agents").join("rules");
    fs::create_dir_all(&rules_dir)?;
    let rule_path = rules_dir.join("imported-handoff.md");
    let rule_body = build_auto_rule_markdown(session, handoff_markdown);
    fs::write(&rule_path, rule_body)?;
    written.push(rule_path);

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

fn build_auto_rule_markdown(session: &UniversalSession, handoff_markdown: &str) -> String {
    const MAX_RULE_BYTES: usize = 19_500;
    let header_part = truncate_text(handoff_markdown.trim(), 5_500);
    let footer = format!(
        "\n\n---\nFull imported transcript (if older turns are needed): `.agents/context/session-{}.md`\n",
        session.session_id
    );

    let mut recent_blocks = Vec::new();
    let mut used_bytes = header_part.len() + footer.len() + 64;

    for turn in session.turns.iter().rev() {
        let label = match turn.role {
            TurnRole::User => "User",
            TurnRole::Assistant => "Assistant",
            TurnRole::System => continue,
        };
        let mut block = format!("### {label}\n{}\n", truncate_text(turn.text.trim(), 1_600));
        if !turn.tool_summaries.is_empty() {
            let tools: Vec<String> = turn
                .tool_summaries
                .iter()
                .take(5)
                .map(|t| format!("- `{}`: {}", t.tool_name, clean_preview(&t.summary, 100)))
                .collect();
            block.push_str(&format!("Tools:\n{}\n", tools.join("\n")));
        }
        block.push('\n');

        if used_bytes + block.len() > MAX_RULE_BYTES {
            if recent_blocks.is_empty() {
                recent_blocks.push(truncate_text(
                    &block,
                    MAX_RULE_BYTES.saturating_sub(used_bytes),
                ));
            }
            break;
        }
        used_bytes += block.len();
        recent_blocks.push(block);
    }

    recent_blocks.reverse();

    let mut out = String::new();
    out.push_str(&header_part);
    if !recent_blocks.is_empty() {
        out.push_str("\n\n## Recent Conversation Turns (Auto-Loaded)\n\n");
        for b in recent_blocks {
            out.push_str(&b);
        }
    }
    out.push_str(&footer);
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NativeSummaryRow {
    conversation_id: String,
    title: String,
    preview: String,
    step_count: i64,
    last_modified_time: String,
    workspace_uris: String,
    status: String,
    source: String,
    project_id: String,
    agent_name: String,
    parent_conversation_id: String,
    nesting_depth: i64,
    battle_id: String,
    winning_conversation_id: String,
    not_fully_idle: i64,
    killed: i64,
    last_user_input_time: String,
    last_user_input_step_index: i64,
    app_data_dir: String,
    group_id: String,
}

/// Collects native Antigravity files (`brain/<id>/`, `conversations/<id>.db`/`.pb`, and `conversation_summaries` row)
/// for lossless Antigravity -> Antigravity migration across PCs.
pub fn collect_native_antigravity_files(
    homes: &AgentHomes,
    session_id: &str,
) -> Result<Vec<NativeFile>> {
    let mut files = Vec::new();

    let brain_dir = homes.antigravity_dir.join("brain").join(session_id);
    if brain_dir.is_dir() {
        for entry in WalkDir::new(&brain_dir).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&brain_dir)
                .unwrap_or(entry.path())
                .to_string_lossy()
                .replace('\\', "/");
            if rel.starts_with(".system_generated/tasks/") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.len() > 25 * 1024 * 1024 {
                    continue;
                }
            }
            if let Ok(bytes) = fs::read(entry.path()) {
                files.push(NativeFile {
                    relative_path: format!("antigravity/brain/{session_id}/{rel}"),
                    bytes,
                });
            }
        }
    }

    let conv_dir = homes.antigravity_dir.join("conversations");
    let conv_db = conv_dir.join(format!("{session_id}.db"));
    let conv_pb = conv_dir.join(format!("{session_id}.pb"));

    if conv_db.is_file() {
        let bytes = snapshot_sqlite_bytes(&conv_db)?;
        files.push(NativeFile {
            relative_path: format!("antigravity/conversations/{session_id}.db"),
            bytes,
        });
    } else if conv_pb.is_file() {
        files.push(NativeFile {
            relative_path: format!("antigravity/conversations/{session_id}.pb"),
            bytes: fs::read(&conv_pb)?,
        });
    }

    let summary_db = homes.antigravity_dir.join("conversation_summaries.db");
    if summary_db.is_file() {
        if let Ok(conn) = Connection::open_with_flags(
            &summary_db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            // Other Antigravity versions may lack a column; the summary is rebuilt on import then.
            let row_opt = conn.prepare(
                "SELECT conversation_id, title, preview, step_count, last_modified_time, workspace_uris, status, source, project_id, agent_name, parent_conversation_id, nesting_depth, battle_id, winning_conversation_id, not_fully_idle, killed, last_user_input_time, last_user_input_step_index, app_data_dir, raw_summary, group_id FROM conversation_summaries WHERE conversation_id = ?1",
            )
            .and_then(|mut stmt| {
                stmt.query_row([session_id], |r| {
                    let row = NativeSummaryRow {
                        conversation_id: r.get(0)?,
                        title: r.get(1)?,
                        preview: r.get(2)?,
                        step_count: r.get(3)?,
                        last_modified_time: r.get(4)?,
                        workspace_uris: r.get(5)?,
                        status: r.get(6)?,
                        source: r.get(7)?,
                        project_id: r.get(8)?,
                        agent_name: r.get(9)?,
                        parent_conversation_id: r.get(10)?,
                        nesting_depth: r.get(11)?,
                        battle_id: r.get(12)?,
                        winning_conversation_id: r.get(13)?,
                        not_fully_idle: r.get(14)?,
                        killed: r.get(15)?,
                        last_user_input_time: r.get(16)?,
                        last_user_input_step_index: r.get(17)?,
                        app_data_dir: r.get(18)?,
                        group_id: r.get(20)?,
                    };
                    let raw_summary: Option<Vec<u8>> = r.get(19)?;
                    Ok((row, raw_summary))
                })
            })
            .ok();

            if let Some((row, raw_summary)) = row_opt {
                files.push(NativeFile {
                    relative_path: format!("antigravity/summary/{session_id}.json"),
                    bytes: serde_json::to_vec_pretty(&row)?,
                });
                if let Some(blob) = raw_summary {
                    files.push(NativeFile {
                        relative_path: format!("antigravity/summary/{session_id}.raw_summary.bin"),
                        bytes: blob,
                    });
                }
            }
        }
    }

    Ok(files)
}

/// Conversation files in the bundle paired with their place on this computer.
fn native_conversation_targets<'a>(
    homes: &AgentHomes,
    session_id: &str,
    native_files: &'a [NativeFile],
) -> Vec<(&'a NativeFile, PathBuf)> {
    ["db", "pb"]
        .iter()
        .filter_map(|ext| {
            let name = format!("{session_id}.{ext}");
            let key = format!("antigravity/conversations/{name}");
            let file = native_files.iter().find(|f| f.relative_path == key)?;
            Some((file, homes.antigravity_dir.join("conversations").join(name)))
        })
        .collect()
}

fn is_same_conversation(path: &Path, bytes: &[u8]) -> bool {
    let local = if path.extension().is_some_and(|e| e == "db") {
        snapshot_sqlite_bytes(path).ok()
    } else {
        fs::read(path).ok()
    };
    local.as_deref() == Some(bytes)
}

/// Fails, before anything is written, when restoring would damage local Antigravity data.
pub fn ensure_can_restore(
    homes: &AgentHomes,
    session_id: &str,
    native_files: &[NativeFile],
    force: bool,
) -> Result<()> {
    let targets = native_conversation_targets(homes, session_id, native_files);
    if targets.is_empty() || force {
        return Ok(());
    }
    if homes
        .antigravity_dir
        .join("conversation_summaries.db")
        .is_file()
        && std::env::var_os("AGENTCTX_SKIP_PROCESS_CHECK").is_none()
        && is_antigravity_running()
    {
        anyhow::bail!(
            "Antigravity está ejecutándose en este equipo. Ciérralo por completo antes de restaurar una sesión nativa de Antigravity (o usa `--force` bajo tu responsabilidad)."
        );
    }
    for (file, dest) in targets {
        if dest.exists() && !is_same_conversation(&dest, &file.bytes) {
            anyhow::bail!(
                "La conversación `{session_id}` ya existe en este equipo con otro contenido. Usa `--force` para reemplazarla; antes se guardará una copia en {}.",
                homes.antigravity_dir.join("agentctx-backups").display()
            );
        }
    }
    Ok(())
}

/// Replaces a file inside the Antigravity folder, keeping the previous version in `backup_dir`.
fn replace_native_file(
    homes: &AgentHomes,
    dest: &Path,
    bytes: &[u8],
    backup_dir: &Path,
) -> Result<()> {
    if fs::read(dest).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if dest.is_file() {
        let rel = dest.strip_prefix(&homes.antigravity_dir).unwrap_or(dest);
        let backup = backup_dir.join(rel);
        if let Some(parent) = backup.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(dest, &backup).with_context(|| format!("Could not back up {}", dest.display()))?;
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, bytes).with_context(|| format!("Could not write {}", dest.display()))
}

/// Restores a native Antigravity session (DB/PB + brain + summary row) so it appears in Antigravity's sidebar.
/// Returns `Ok(false)` if the bundle has no native Antigravity files (e.g. came from Claude/Codex).
pub fn restore_native_antigravity_session(
    homes: &AgentHomes,
    session_id: &str,
    target_project_dir: &Path,
    display_title: &str,
    native_files: &[NativeFile],
    force: bool,
) -> Result<bool> {
    let targets = native_conversation_targets(homes, session_id, native_files);
    if targets.is_empty() {
        return Ok(false);
    }
    ensure_can_restore(homes, session_id, native_files, force)?;

    let summary_db = homes.antigravity_dir.join("conversation_summaries.db");
    let backup_dir = homes
        .antigravity_dir
        .join("agentctx-backups")
        .join(Utc::now().format("%Y%m%d-%H%M%S%.3f").to_string());

    for (file, dest) in targets {
        if dest.exists() && is_same_conversation(&dest, &file.bytes) {
            continue;
        }
        replace_native_file(homes, &dest, &file.bytes, &backup_dir)?;
        // A leftover journal belongs to the replaced database and would hide the restored content.
        for suffix in ["-wal", "-shm"] {
            let mut journal = dest.clone().into_os_string();
            journal.push(suffix);
            let journal = PathBuf::from(journal);
            if journal.is_file() {
                let rel = journal
                    .strip_prefix(&homes.antigravity_dir)
                    .unwrap_or(&journal);
                fs::copy(&journal, backup_dir.join(rel))?;
                fs::remove_file(&journal)?;
            }
        }
    }

    let brain_prefix = format!("antigravity/brain/{session_id}/");
    let brain_dir = homes.antigravity_dir.join("brain").join(session_id);
    for nf in native_files {
        if let Some(rel) = nf.relative_path.strip_prefix(&brain_prefix) {
            if is_safe_rel_path(rel) {
                replace_native_file(homes, &brain_dir.join(rel), &nf.bytes, &backup_dir)?;
            }
        }
    }

    let sum_json_key = format!("antigravity/summary/{session_id}.json");
    let raw_sum_key = format!("antigravity/summary/{session_id}.raw_summary.bin");
    let summary_row: Option<NativeSummaryRow> = native_files
        .iter()
        .find(|f| f.relative_path == sum_json_key)
        .and_then(|f| serde_json::from_slice(&f.bytes).ok());
    let raw_summary: Option<Vec<u8>> = native_files
        .iter()
        .find(|f| f.relative_path == raw_sum_key)
        .map(|f| f.bytes.clone());

    let ws_uri = format_workspace_uri_json(target_project_dir);
    let now_str = Utc::now().to_rfc3339();

    if summary_db.is_file() {
        let bak = summary_db.with_extension("db.bak");
        copy_sqlite(&summary_db, &bak)?;
    } else if let Some(parent) = summary_db.parent() {
        fs::create_dir_all(parent)?;
    }

    let conn = Connection::open(&summary_db)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS conversation_summaries (
            conversation_id text PRIMARY KEY,
            title text NOT NULL DEFAULT '',
            preview text NOT NULL DEFAULT '',
            step_count integer NOT NULL DEFAULT 0,
            last_modified_time datetime NOT NULL,
            workspace_uris text NOT NULL,
            status text NOT NULL DEFAULT '',
            source text NOT NULL DEFAULT '',
            project_id text NOT NULL DEFAULT '',
            agent_name text NOT NULL DEFAULT '',
            parent_conversation_id text NOT NULL DEFAULT '',
            nesting_depth integer NOT NULL DEFAULT 0,
            battle_id text NOT NULL DEFAULT '',
            winning_conversation_id text NOT NULL DEFAULT '',
            not_fully_idle numeric NOT NULL DEFAULT 0,
            killed numeric NOT NULL DEFAULT 0,
            last_user_input_time datetime NOT NULL,
            last_user_input_step_index integer NOT NULL DEFAULT -1,
            app_data_dir text NOT NULL DEFAULT '',
            raw_summary blob,
            group_id text NOT NULL DEFAULT ''
        );",
    )?;

    let row = summary_row.unwrap_or_else(|| NativeSummaryRow {
        conversation_id: session_id.to_string(),
        title: display_title.to_string(),
        preview: display_title.to_string(),
        step_count: 0,
        last_modified_time: now_str.clone(),
        workspace_uris: ws_uri.clone(),
        status: "CASCADE_RUN_STATUS_IDLE".to_string(),
        source: String::new(),
        project_id: String::new(),
        agent_name: String::new(),
        parent_conversation_id: String::new(),
        nesting_depth: 0,
        battle_id: String::new(),
        winning_conversation_id: String::new(),
        not_fully_idle: 0,
        killed: 0,
        last_user_input_time: now_str.clone(),
        last_user_input_step_index: -1,
        app_data_dir: "antigravity".to_string(),
        group_id: String::new(),
    });

    let effective_title = if row.title.trim().is_empty() {
        display_title.to_string()
    } else {
        row.title
    };
    let effective_preview = if row.preview.trim().is_empty() {
        effective_title.clone()
    } else {
        row.preview
    };

    conn.execute(
        "INSERT OR REPLACE INTO conversation_summaries (
            conversation_id, title, preview, step_count, last_modified_time,
            workspace_uris, status, source, project_id, agent_name,
            parent_conversation_id, nesting_depth, battle_id, winning_conversation_id,
            not_fully_idle, killed, last_user_input_time, last_user_input_step_index,
            app_data_dir, raw_summary, group_id
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
        params![
            session_id,
            effective_title,
            effective_preview,
            row.step_count,
            row.last_modified_time,
            ws_uri,
            row.status,
            row.source,
            row.project_id,
            row.agent_name,
            row.parent_conversation_id,
            row.nesting_depth,
            row.battle_id,
            row.winning_conversation_id,
            row.not_fully_idle,
            row.killed,
            row.last_user_input_time,
            row.last_user_input_step_index,
            if row.app_data_dir.is_empty() {
                "antigravity"
            } else {
                &row.app_data_dir
            },
            raw_summary,
            row.group_id,
        ],
    )?;

    let proto_cache = homes.antigravity_dir.join("agyhub_summaries_proto.pb");
    if proto_cache.is_file() {
        let bak = homes.antigravity_dir.join("agyhub_summaries_proto.pb.bak");
        let _ = fs::rename(&proto_cache, &bak);
    }

    Ok(true)
}

fn snapshot_sqlite_bytes(db_path: &Path) -> Result<Vec<u8>> {
    let tmp = tempfile::NamedTempFile::new()?;
    copy_sqlite(db_path, tmp.path())?;
    Ok(fs::read(tmp.path())?)
}

fn format_workspace_uri_json(dir: &Path) -> String {
    let raw = dir.to_string_lossy().replace('\\', "/");
    let uri = if cfg!(windows) && raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        let drive = raw.chars().next().unwrap().to_ascii_lowercase();
        let rest = percent_encode_path(&raw[2..]);
        format!("file:///{drive}%3A{rest}")
    } else if raw.starts_with('/') {
        format!("file://{}", percent_encode_path(&raw))
    } else {
        format!("file:///{}", percent_encode_path(&raw))
    };
    serde_json::to_string(&vec![uri]).unwrap_or_else(|_| "[]".to_string())
}

fn is_antigravity_running() -> bool {
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq Antigravity.exe", "/NH"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return text.contains("antigravity.exe");
        }
        false
    }
    #[cfg(not(windows))]
    {
        Command::new("pgrep")
            .args(["-i", "antigravity"])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}
