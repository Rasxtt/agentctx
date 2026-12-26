use crate::adapters::{
    copy_sqlite, derive_display_title, read_text_lossy, truncate_text, AgentHomes,
};
use crate::ir::{AgentKind, SessionInfo, ToolSummary, TurnRole, UniversalSession, UniversalTurn};
use crate::scrubber::normalize_for_compare;
use anyhow::Result;
use chrono::{DateTime, Datelike, Utc};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default)]
struct CodexThreadMeta {
    name: Option<String>,
    cwd: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct CodexAccountIdentity {
    creator_user_id: Option<String>,
    creator_account_id: Option<String>,
    cli_version: Option<String>,
}

fn load_session_index(codex_dir: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let idx_path = codex_dir.join("session_index.jsonl");
    let Ok(raw) = fs::read_to_string(idx_path) else {
        return map;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if let (Some(id), Some(name)) = (
                val.get("id").and_then(|v| v.as_str()),
                val.get("thread_name").and_then(|v| v.as_str()),
            ) {
                let cleaned = name.trim();
                if !cleaned.is_empty() {
                    map.insert(id.to_string(), cleaned.to_string());
                }
            }
        }
    }
    map
}

fn load_state_thread_meta(codex_dir: &Path) -> HashMap<String, CodexThreadMeta> {
    let mut map = HashMap::new();
    let db_path = codex_dir.join("state_5.sqlite");
    if !db_path.is_file() {
        return map;
    }
    let Ok(conn) = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return map;
    };

    let Ok(mut stmt) = conn.prepare("SELECT id, name, cwd FROM threads") else {
        return map;
    };
    let Ok(rows) = stmt.query_map([], |row| {
        let id: String = row.get(0)?;
        let name: Option<String> = row.get(1)?;
        let cwd: Option<String> = row.get(2)?;
        Ok((id, name, cwd))
    }) else {
        return map;
    };

    for row in rows.flatten() {
        let (id, name, cwd) = row;
        map.insert(
            id,
            CodexThreadMeta {
                name: name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                cwd: cwd.map(|s| strip_windows_verbatim(&s)),
            },
        );
    }
    map
}

fn strip_windows_verbatim(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

fn to_codex_windows_path(path: &str) -> String {
    if cfg!(windows) {
        let trimmed = path.trim();
        if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' && !trimmed.starts_with(r"\\?\") {
            return format!(r"\\?\{trimmed}");
        }
    }
    path.to_string()
}

pub fn list_sessions(
    homes: &AgentHomes,
    project_filter: Option<&Path>,
) -> Result<Vec<SessionInfo>> {
    let sessions_dir = homes.codex_dir.join("sessions");
    if !sessions_dir.is_dir() {
        return Ok(Vec::new());
    }

    let index_names = load_session_index(&homes.codex_dir);
    let state_meta = load_state_thread_meta(&homes.codex_dir);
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
        if let Ok(mut session) = parse_codex_jsonl(entry.path(), true) {
            if let Some(meta) = state_meta.get(&session.session_id) {
                if session.source_cwd.is_empty() {
                    if let Some(cwd) = &meta.cwd {
                        session.source_cwd = cwd.clone();
                    }
                }
            }
            if let Some(filter) = &target_norm {
                if normalize_for_compare(&session.source_cwd) != *filter {
                    continue;
                }
            }
            let explicit = state_meta
                .get(&session.session_id)
                .and_then(|m| m.name.as_deref())
                .or_else(|| index_names.get(&session.session_id).map(String::as_str));
            let title = derive_display_title(explicit, &session.source_cwd, &session.session_id);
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

    let index_names = load_session_index(&homes.codex_dir);
    let state_meta = load_state_thread_meta(&homes.codex_dir);

    for entry in WalkDir::new(&sessions_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl")
        {
            continue;
        }
        if let Ok(mut session) = parse_codex_jsonl(entry.path(), compact) {
            if session.session_id == session_id
                || entry
                    .path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s == session_id || s.ends_with(&format!("-{session_id}")))
            {
                let explicit = state_meta
                    .get(&session.session_id)
                    .and_then(|m| m.name.as_deref())
                    .or_else(|| index_names.get(&session.session_id).map(String::as_str));
                session.title = Some(derive_display_title(
                    explicit,
                    &session.source_cwd,
                    &session.session_id,
                ));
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
    let raw = read_text_lossy(path)?;
    let fallback_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();

    let mut session_id = fallback_id;
    let mut source_cwd = String::new();
    let mut created_at = None;
    let mut updated_at = None;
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
                    source_cwd = strip_windows_verbatim(cwd);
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
                                if is_codex_boilerplate(&text) {
                                    TurnRole::System
                                } else {
                                    TurnRole::User
                                }
                            }
                            "system" | "developer" => TurnRole::System,
                            _ => TurnRole::Assistant,
                        };
                        if role == TurnRole::System && compact {
                            continue;
                        }
                        // Tools run before this message belong to the previous assistant turn.
                        if role == TurnRole::User && !pending_tools.is_empty() {
                            turns.push(UniversalTurn {
                                role: TurnRole::Assistant,
                                timestamp: ts,
                                text: String::new(),
                                tool_summaries: std::mem::take(&mut pending_tools),
                            });
                        }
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
                            summary: format!(
                                "{name}: {}",
                                crate::adapters::clean_preview(args_str, 80)
                            ),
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
        title: None,
        created_at,
        updated_at,
        source_agent: AgentKind::Codex,
        source_cwd,
        git_branch: None,
        turns,
        artifacts: Vec::new(),
    })
}

fn is_codex_boilerplate(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("# AGENTS.md instructions")
        || t.starts_with("<INSTRUCTIONS>")
        || t.starts_with("<environment_context>")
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

/// Fails while Codex Desktop is running, because it would overwrite its own database.
pub fn ensure_can_write(homes: &AgentHomes) -> Result<()> {
    if homes.codex_dir.join("state_5.sqlite").is_file()
        && std::env::var_os("AGENTCTX_SKIP_PROCESS_CHECK").is_none()
        && is_codex_running()
    {
        anyhow::bail!(
            "Codex Desktop está ejecutándose en segundo plano. Ciérralo por completo (revisa la bandeja del sistema o Administrador de tareas) y vuelve a ejecutar el comando para registrar la sesión en la interfaz gráfica sin riesgo."
        );
    }
    Ok(())
}

/// Writes a UniversalSession into Codex's rollout `.jsonl` and registers it for Codex Desktop GUI if present.
pub fn write_session(
    homes: &AgentHomes,
    session: &UniversalSession,
    target_cwd: &str,
    display_title: &str,
    handoff_note: Option<&str>,
) -> Result<(String, PathBuf)> {
    ensure_can_write(homes)?;
    let state_db = homes.codex_dir.join("state_5.sqlite");
    let history_db = homes.codex_dir.join("thread_history_1.sqlite");
    let has_desktop_state = state_db.is_file();

    let identity = read_codex_identity(&homes.codex_dir, &state_db);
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

    let history_mode = if history_db.is_file() {
        "paginated"
    } else {
        "legacy"
    };
    let cli_version = identity
        .cli_version
        .clone()
        .unwrap_or_else(|| "0.169.0-alpha.11.1".to_string());

    let mut lines = Vec::new();
    let mut ordinal: usize = 0;

    let mut meta_payload = serde_json::Map::new();
    meta_payload.insert("id".into(), Value::String(out_session_id.clone()));
    meta_payload.insert("session_id".into(), Value::String(out_session_id.clone()));
    meta_payload.insert("timestamp".into(), Value::String(now.to_rfc3339()));
    meta_payload.insert("cwd".into(), Value::String(target_cwd.to_string()));
    meta_payload.insert("originator".into(), Value::String("Codex Desktop".into()));
    meta_payload.insert("cli_version".into(), Value::String(cli_version.clone()));
    meta_payload.insert("source".into(), Value::String("vscode".into()));
    meta_payload.insert("thread_source".into(), Value::String("user".into()));
    meta_payload.insert("model_provider".into(), Value::String("openai".into()));
    meta_payload.insert("history_mode".into(), Value::String(history_mode.into()));
    if let Some(uid) = &identity.creator_user_id {
        meta_payload.insert("account_scoped".into(), Value::Bool(true));
        meta_payload.insert("creator_user_id".into(), Value::String(uid.clone()));
    }
    if let Some(aid) = &identity.creator_account_id {
        meta_payload.insert("creator_account_id".into(), Value::String(aid.clone()));
    }

    let meta = json!({
        "timestamp": now.to_rfc3339(),
        "ordinal": ordinal,
        "type": "session_meta",
        "payload": Value::Object(meta_payload)
    });
    lines.push(serde_json::to_string(&meta)?);
    ordinal += 1;

    // Collect normalized messages to mirror into rollout JSONL and thread_history_1.sqlite
    let mut rendered_messages: Vec<(TurnRole, String, i64)> = Vec::new();

    if let Some(note) = handoff_note {
        let seed_text = format!(
            "[Contexto importado desde {} via agentctx — {}]\n\n{}",
            session.source_agent, display_title, note
        );
        rendered_messages.push((TurnRole::User, seed_text, now.timestamp_millis()));
        rendered_messages.push((
            TurnRole::Assistant,
            format!(
                "Contexto de **{display_title}** cargado. Listo para continuar desde este punto."
            ),
            now.timestamp_millis() + 1,
        ));
    }

    for turn in &session.turns {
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
        let ts_ms = turn
            .timestamp
            .map(|t| t.timestamp_millis())
            .unwrap_or_else(|| now.timestamp_millis());
        rendered_messages.push((turn.role, text, ts_ms));
    }

    for (role, text, ts_ms) in &rendered_messages {
        let ts = DateTime::from_timestamp_millis(*ts_ms)
            .unwrap_or(now)
            .to_rfc3339();
        let (role_str, content_type) = match role {
            TurnRole::User | TurnRole::System => ("user", "input_text"),
            TurnRole::Assistant => ("assistant", "output_text"),
        };
        let item = json!({
            "timestamp": ts,
            "ordinal": ordinal,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": role_str,
                "content": [{
                    "type": content_type,
                    "text": text
                }]
            }
        });
        lines.push(serde_json::to_string(&item)?);
        ordinal += 1;
    }

    let raw_rollout = format!("{}\n", lines.join("\n"));
    let rollout_byte_len = raw_rollout.len() as i64;
    fs::write(&dest_path, raw_rollout)?;

    let registered = (|| -> Result<()> {
        if has_desktop_state {
            register_in_state_db(
                &state_db,
                &out_session_id,
                &dest_path,
                target_cwd,
                display_title,
                history_mode,
                &cli_version,
                &identity,
                now,
            )?;
        }
        if history_db.is_file() {
            register_in_history_db(
                &history_db,
                &out_session_id,
                &rendered_messages,
                rollout_byte_len,
                ordinal as i64,
                now,
            )?;
        }
        append_session_index(&homes.codex_dir, &out_session_id, display_title, now)
    })();

    if let Err(err) = registered {
        // Leave nothing half-imported, so a retry does not create a duplicate.
        let _ = fs::remove_file(&dest_path);
        if has_desktop_state {
            if let Ok(conn) = Connection::open(&state_db) {
                let _ = conn.execute("DELETE FROM threads WHERE id = ?1", [&out_session_id]);
            }
        }
        return Err(err.context("Could not register the session in Codex. Nothing was imported"));
    }

    Ok((out_session_id, dest_path))
}

fn append_session_index(
    codex_dir: &Path,
    session_id: &str,
    thread_name: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let idx_path = codex_dir.join("session_index.jsonl");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&idx_path)?;
    let entry = json!({
        "id": session_id,
        "thread_name": thread_name,
        "updated_at": now.to_rfc3339()
    });
    writeln!(file, "{}", serde_json::to_string(&entry)?)?;
    Ok(())
}

fn read_codex_identity(codex_dir: &Path, state_db: &Path) -> CodexAccountIdentity {
    let mut identity = CodexAccountIdentity::default();

    if state_db.is_file() {
        if let Ok(conn) = Connection::open_with_flags(
            state_db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT creator_user_id, creator_account_id, cli_version FROM threads WHERE creator_user_id IS NOT NULL ORDER BY updated_at DESC LIMIT 1",
            ) {
                if let Ok(Some((uid, aid, ver))) = stmt
                    .query_row([], |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                        ))
                    })
                    .map(Some)
                {
                    identity.creator_user_id = uid;
                    identity.creator_account_id = aid;
                    identity.cli_version = ver;
                }
            }
        }
    }

    if identity.creator_account_id.is_none() {
        let auth_path = codex_dir.join("auth.json");
        if let Ok(raw) = fs::read_to_string(auth_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                if let Some(aid) = val
                    .get("tokens")
                    .and_then(|t| t.get("account_id"))
                    .and_then(|v| v.as_str())
                {
                    identity.creator_account_id = Some(aid.to_string());
                }
            }
        }
    }

    identity
}

#[allow(clippy::too_many_arguments)]
fn register_in_state_db(
    state_db: &Path,
    session_id: &str,
    rollout_path: &Path,
    target_cwd: &str,
    display_title: &str,
    history_mode: &str,
    cli_version: &str,
    identity: &CodexAccountIdentity,
    now: DateTime<Utc>,
) -> Result<()> {
    let bak = state_db.with_extension("sqlite.bak");
    copy_sqlite(state_db, &bak)?;

    let conn = Connection::open(state_db)?;
    conn.busy_timeout(Duration::from_secs(5))?;

    let cols = read_table_columns(&conn, "threads")?;
    let project_id = find_matching_project_id(&conn, target_cwd);

    let sec = now.timestamp();
    let ms = now.timestamp_millis();
    let rollout_str = to_codex_windows_path(&rollout_path.to_string_lossy());
    let cwd_str = to_codex_windows_path(target_cwd);

    let mut pairs: Vec<(&str, rusqlite::types::Value)> = vec![
        ("id", session_id.to_string().into()),
        ("rollout_path", rollout_str.into()),
        ("created_at", sec.into()),
        ("updated_at", sec.into()),
        ("source", "vscode".to_string().into()),
        ("model_provider", "openai".to_string().into()),
        ("cwd", cwd_str.into()),
        ("title", display_title.to_string().into()),
        (
            "sandbox_policy",
            // Imported text is untrusted: start read-only and let the user raise permissions.
            r#"{"type":"read-only"}"#.to_string().into(),
        ),
        ("approval_mode", "on-request".to_string().into()),
        ("tokens_used", 0i64.into()),
        ("has_user_event", 1i64.into()),
        ("archived", 0i64.into()),
        ("cli_version", cli_version.to_string().into()),
        ("first_user_message", display_title.to_string().into()),
        ("memory_mode", "enabled".to_string().into()),
        ("created_at_ms", ms.into()),
        ("updated_at_ms", ms.into()),
        ("thread_source", "user".to_string().into()),
        ("preview", display_title.to_string().into()),
        ("recency_at", sec.into()),
        ("recency_at_ms", ms.into()),
        ("history_mode", history_mode.to_string().into()),
        ("name", display_title.to_string().into()),
        ("is_pinned", 0i64.into()),
        ("originator", "Codex Desktop".to_string().into()),
    ];

    if let Some(pid) = project_id {
        pairs.push(("project_id", pid.into()));
    }
    if let Some(uid) = &identity.creator_user_id {
        pairs.push(("creator_user_id", uid.clone().into()));
    }
    if let Some(aid) = &identity.creator_account_id {
        pairs.push(("creator_account_id", aid.clone().into()));
    }

    let filtered: Vec<_> = pairs
        .into_iter()
        .filter(|(name, _)| cols.contains(*name))
        .collect();
    let col_names: Vec<&str> = filtered.iter().map(|(n, _)| *n).collect();
    let placeholders: Vec<String> = (1..=filtered.len()).map(|i| format!("?{i}")).collect();
    let sql = format!(
        "INSERT OR REPLACE INTO threads ({}) VALUES ({})",
        col_names.join(", "),
        placeholders.join(", ")
    );
    let values: Vec<rusqlite::types::Value> = filtered.into_iter().map(|(_, v)| v).collect();
    conn.execute(&sql, rusqlite::params_from_iter(values))?;
    Ok(())
}

fn find_matching_project_id(conn: &Connection, target_cwd: &str) -> Option<String> {
    let target_norm = normalize_for_compare(&strip_windows_verbatim(target_cwd));
    let mut stmt = conn
        .prepare("SELECT project_id, path FROM project_roots")
        .ok()?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok()?;
    for (pid, root_path) in rows.flatten() {
        if normalize_for_compare(&strip_windows_verbatim(&root_path)) == target_norm {
            return Some(pid);
        }
    }
    None
}

fn read_table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut set = HashSet::new();
    for col in rows.flatten() {
        set.insert(col);
    }
    Ok(set)
}

fn register_in_history_db(
    history_db: &Path,
    thread_id: &str,
    messages: &[(TurnRole, String, i64)],
    rollout_byte_len: i64,
    next_ordinal: i64,
    now: DateTime<Utc>,
) -> Result<()> {
    let bak = history_db.with_extension("sqlite.bak");
    copy_sqlite(history_db, &bak)?;

    let mut conn = Connection::open(history_db)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let tx = conn.transaction()?;

    // Group into turns: start a new turn on User messages (or if no turn exists yet)
    let mut turn_groups: Vec<Vec<(usize, &TurnRole, &str, i64)>> = Vec::new();
    for (idx, (role, text, ts_ms)) in messages.iter().enumerate() {
        let start_new = *role == TurnRole::User || turn_groups.is_empty();
        if start_new {
            turn_groups.push(Vec::new());
        }
        if let Some(current) = turn_groups.last_mut() {
            current.push((idx + 1, role, text.as_str(), *ts_ms));
        }
    }

    for (t_idx, group) in turn_groups.iter().enumerate() {
        let turn_id = Uuid::new_v4().to_string();
        let first_ord = group.first().map(|g| g.0 as i64).unwrap_or(1);
        let last_ord = group.last().map(|g| g.0 as i64).unwrap_or(first_ord);
        let started_ms = group
            .first()
            .map(|g| g.3)
            .unwrap_or_else(|| now.timestamp_millis());
        let completed_ms = group.last().map(|g| g.3).unwrap_or(started_ms);
        let started_sec = started_ms / 1000;
        let completed_sec = completed_ms / 1000;
        let duration_ms = (completed_ms - started_ms).max(0);

        let mut first_user_item_id: Option<String> = None;
        let mut final_agent_item_id: Option<String> = None;

        for (item_ord, role, text, ts_ms) in group {
            let item_id = format!("item-{t_idx}-{item_ord}");
            let (item_type, item_json) = match role {
                TurnRole::User | TurnRole::System => {
                    if first_user_item_id.is_none() {
                        first_user_item_id = Some(item_id.clone());
                    }
                    (
                        "userMessage",
                        json!({
                            "type": "userMessage",
                            "id": item_id,
                            "clientId": Value::Null,
                            "content": [{ "type": "text", "text": text }]
                        })
                        .to_string(),
                    )
                }
                TurnRole::Assistant => {
                    final_agent_item_id = Some(item_id.clone());
                    (
                        "agentMessage",
                        json!({
                            "type": "agentMessage",
                            "id": item_id,
                            "text": text
                        })
                        .to_string(),
                    )
                }
            };

            tx.execute(
                "INSERT OR REPLACE INTO thread_items (thread_id, turn_id, item_id, rollout_ordinal, created_at_ms, item_json, item_type, updated_at_ordinal, started_at_ms, completed_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    thread_id,
                    turn_id,
                    item_id,
                    *item_ord as i64,
                    *ts_ms,
                    item_json,
                    item_type,
                    *item_ord as i64,
                    *ts_ms,
                    *ts_ms
                ],
            )?;
        }

        tx.execute(
            "INSERT OR REPLACE INTO thread_turns (thread_id, turn_id, rollout_ordinal, status, error_json, started_at, completed_at, duration_ms, first_user_item_id, final_agent_item_id, rollout_byte_offset, rollout_end_ordinal, rollout_end_byte_offset, root_turn_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                thread_id,
                turn_id,
                first_ord,
                "completed",
                Option::<String>::None,
                started_sec,
                completed_sec,
                duration_ms,
                first_user_item_id,
                final_agent_item_id,
                0i64,
                last_ord,
                rollout_byte_len,
                turn_id
            ],
        )?;
    }

    tx.execute(
        "INSERT OR REPLACE INTO thread_history_projection_state (thread_id, next_rollout_byte_offset, next_rollout_ordinal) VALUES (?1, ?2, ?3)",
        params![thread_id, rollout_byte_len, next_ordinal],
    )?;

    tx.commit()?;
    Ok(())
}

fn is_codex_running() -> bool {
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq codex.exe", "/NH"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return text.contains("codex.exe");
        }
        false
    }
    #[cfg(not(windows))]
    {
        Command::new("pgrep")
            .args(["-x", "codex"])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}
