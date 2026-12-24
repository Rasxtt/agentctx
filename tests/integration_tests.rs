use agentctx::adapters::project_config::{read_project_config, write_project_config};
use agentctx::adapters::{antigravity, claude, codex, AgentHomes};
use agentctx::bundle::{build_bundle, read_bundle_file, remap_bundle_paths, write_bundle_file};
use agentctx::ir::{AgentKind, Manifest, TurnRole};
use agentctx::scrubber::{encode_claude_project_slug, redact_secrets, remap_path_text};
use agentctx::sync::{pull_bundle_from_git, push_bundle_to_git};
use chrono::Utc;
use std::fs;
use std::process::Command;
use tempfile::TempDir;

fn make_homes(root: &TempDir) -> AgentHomes {
    AgentHomes {
        antigravity_dir: root.path().join(".gemini").join("antigravity"),
        claude_dir: root.path().join(".claude"),
        codex_dir: root.path().join(".codex"),
    }
}

#[test]
fn test_secret_scrubber_and_path_remapping() {
    let input = "Use key sk-proj-abc12345678901234567890 and ghp_1234567890abcdefghij123456 at C:\\Users\\Diego\\app\\src\\main.rs";
    let (clean, count) = redact_secrets(input);
    assert_eq!(count, 2);
    assert!(clean.contains("[REDACTED:OPENAI_KEY]"));
    assert!(clean.contains("[REDACTED:GITHUB_TOKEN]"));

    let remapped = remap_path_text(&clean, r"C:\Users\Diego\app", "/home/diego/dev/app");
    assert!(remapped.contains("/home/diego/dev/app/src/main.rs"));
    assert_eq!(
        encode_claude_project_slug("/home/diego/dev/app"),
        "-home-diego-dev-app"
    );
}

#[test]
fn test_antigravity_to_claude_and_codex_roundtrip() {
    let tmp = TempDir::new().unwrap();
    let homes = make_homes(&tmp);

    // 1. Seed fake Antigravity project + session
    let src_proj = tmp.path().join("src_proj");
    fs::create_dir_all(src_proj.join(".agents").join("skills").join("deploy")).unwrap();
    fs::write(src_proj.join("GEMINI.md"), "Always write tests.").unwrap();
    fs::write(
        src_proj
            .join(".agents")
            .join("skills")
            .join("deploy")
            .join("SKILL.md"),
        "---\nname: deploy\ndescription: deploy app\n---\nRun deploy.",
    )
    .unwrap();
    fs::write(
        src_proj.join("mcp_config.json"),
        r#"{"mcpServers":{"db":{"command":"npx","args":["-y","db-mcp"],"env":{"DB_TOKEN":"secret"}}}}"#,
    )
    .unwrap();

    let sess_id = "agy-sess-001";
    let logs_dir = homes
        .antigravity_dir
        .join("brain")
        .join(sess_id)
        .join(".system_generated")
        .join("logs");
    fs::create_dir_all(&logs_dir).unwrap();
    fs::write(
        homes
            .antigravity_dir
            .join("brain")
            .join(sess_id)
            .join("plan.md"),
        "# Plan\n1. Build CLI",
    )
    .unwrap();

    let line1 = r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-11-22T23:00:00Z","content":"<USER_REQUEST>\nRefactor auth with key sk-ant-abcdefghijklmnopqrstuvwx\n</USER_REQUEST>"}"#;
    let quoted_path =
        serde_json::to_string(&format!("{}\\src\\auth.rs", src_proj.to_string_lossy())).unwrap();
    let line2 = serde_json::json!({
        "step_index": 1,
        "source": "MODEL",
        "type": "PLANNER_RESPONSE",
        "status": "DONE",
        "created_at": "2026-11-22T23:00:05Z",
        "content": "Refactored auth cleanly.",
        "tool_calls": [{
            "name": "edit_file",
            "args": { "Path": quoted_path }
        }]
    })
    .to_string();
    let transcript = format!("{line1}\n{line2}\n");
    fs::write(logs_dir.join("transcript.jsonl"), transcript).unwrap();

    // 1b. Seed Antigravity conversation_summaries.db so real title is resolved
    let ag_db = homes.antigravity_dir.join("conversation_summaries.db");
    {
        let conn = rusqlite::Connection::open(&ag_db).unwrap();
        conn.execute(
            "CREATE TABLE conversation_summaries (conversation_id TEXT PRIMARY KEY, title TEXT, workspace_uris TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, workspace_uris) VALUES (?1, ?2, ?3)",
            rusqlite::params![sess_id, "Auth Refactoring Plan", ""],
        )
        .unwrap();
    }

    // 2. Build & write bundle
    let session =
        antigravity::read_session(&homes, sess_id, true, &src_proj.to_string_lossy()).unwrap();
    assert_eq!(session.title.as_deref(), Some("Auth Refactoring Plan"));
    assert_eq!(session.turns.len(), 2);
    assert_eq!(session.artifacts.len(), 1);
    let touched = &session.turns[1].tool_summaries[0].files_touched[0];
    assert!(
        !touched.contains(r"\\"),
        "Expected unescaped path without double backslashes, got: {touched}"
    );

    let cfg = read_project_config(&src_proj, AgentKind::Antigravity).unwrap();
    assert_eq!(cfg.rules.len(), 1);
    assert_eq!(cfg.skills.len(), 1);
    assert_eq!(cfg.mcp_servers.len(), 1);

    let manifest = Manifest {
        schema_version: "1.0".into(),
        bundle_id: "bundle-1".into(),
        created_at: Utc::now(),
        source_agent: AgentKind::Antigravity,
        source_os: "windows".into(),
        source_project_path: src_proj.to_string_lossy().to_string(),
        git: None,
        compact: true,
        redacted_secrets_count: 0,
        session_ids: vec![],
    };
    let bundle = build_bundle(manifest, cfg, vec![session], true);
    assert_eq!(bundle.manifest.redacted_secrets_count, 1);

    let bundle_path = tmp.path().join("export.ctx.tar.gz");
    write_bundle_file(&bundle, &bundle_path).unwrap();

    // 3. Read bundle back, remap to destination project, and write to Claude Code & Codex
    let mut loaded = read_bundle_file(&bundle_path).unwrap();
    let dst_proj = tmp.path().join("dst_proj");
    fs::create_dir_all(&dst_proj).unwrap();
    let dst_str = dst_proj.to_string_lossy().to_string();
    remap_bundle_paths(&mut loaded, &dst_str);
    let expected_src_line = format!("- **Source Path:** `{}`", src_proj.to_string_lossy());
    let expected_dst_line = format!("- **Target Path:** `{dst_str}`");
    assert!(loaded.handoff.contains(&expected_src_line));
    assert!(loaded.handoff.contains(&expected_dst_line));

    // Import into Claude Code
    let claude_written =
        write_project_config(&dst_proj, AgentKind::ClaudeCode, &loaded.config, true).unwrap();
    assert!(claude_written.contains(&"CLAUDE.md".to_string()));
    assert!(claude_written.contains(&".mcp.json".to_string()));
    let display_title =
        agentctx::adapters::format_target_title(None, &loaded.sessions[0], &dst_str);
    assert_eq!(display_title, "[dst_proj] Auth Refactoring Plan");
    let (claude_id, claude_path) = claude::write_session(
        &homes,
        &loaded.sessions[0],
        &dst_str,
        &display_title,
        Some("main"),
        Some(&loaded.handoff),
        true,
    )
    .unwrap();
    assert!(claude_path.is_file());
    assert!(homes.claude_dir.join("history.jsonl").is_file());
    assert!(claude_path
        .parent()
        .unwrap()
        .join("sessions-index.json")
        .is_file());
    let claude_read = claude::read_session(&homes, &claude_id, false).unwrap();
    assert_eq!(claude_read.title.as_deref(), Some(display_title.as_str()));
    assert!(claude_read
        .turns
        .iter()
        .any(|t| t.role == TurnRole::User && t.text.contains("[REDACTED:ANTHROPIC_KEY]")));
    assert!(claude_read.turns.iter().any(|t| t.text.contains(&dst_str)));

    // Import into Codex (with Codex Desktop SQLite DBs seeded)
    std::env::set_var("AGENTCTX_SKIP_PROCESS_CHECK", "1");
    fs::create_dir_all(&homes.codex_dir).unwrap();
    let state_db = homes.codex_dir.join("state_5.sqlite");
    {
        let conn = rusqlite::Connection::open(&state_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, created_at INTEGER, updated_at INTEGER, source TEXT, model_provider TEXT, cwd TEXT, title TEXT, sandbox_policy TEXT, approval_mode TEXT, tokens_used INTEGER, has_user_event INTEGER, archived INTEGER, cli_version TEXT, first_user_message TEXT, memory_mode TEXT, created_at_ms INTEGER, updated_at_ms INTEGER, thread_source TEXT, preview TEXT, recency_at INTEGER, recency_at_ms INTEGER, history_mode TEXT, name TEXT, is_pinned INTEGER, project_id TEXT, originator TEXT, creator_user_id TEXT, creator_account_id TEXT);
             CREATE TABLE project_roots (project_id TEXT, position INTEGER, path TEXT);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_roots (project_id, position, path) VALUES (?1, 0, ?2)",
            rusqlite::params!["proj-uuid-1", &dst_str],
        )
        .unwrap();
    }
    let history_db = homes.codex_dir.join("thread_history_1.sqlite");
    {
        let conn = rusqlite::Connection::open(&history_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, rollout_ordinal INTEGER, status TEXT, error_json TEXT, started_at INTEGER, completed_at INTEGER, duration_ms INTEGER, first_user_item_id TEXT, final_agent_item_id TEXT, rollout_byte_offset INTEGER, rollout_end_ordinal INTEGER, rollout_end_byte_offset INTEGER, root_turn_id TEXT);
             CREATE TABLE thread_items (thread_id TEXT, turn_id TEXT, item_id TEXT, rollout_ordinal INTEGER, created_at_ms INTEGER, item_json TEXT, item_type TEXT, updated_at_ordinal INTEGER, started_at_ms INTEGER, completed_at_ms INTEGER);
             CREATE TABLE thread_history_projection_state (thread_id TEXT, next_rollout_byte_offset INTEGER, next_rollout_ordinal INTEGER);",
        )
        .unwrap();
    }

    let codex_written =
        write_project_config(&dst_proj, AgentKind::Codex, &loaded.config, true).unwrap();
    assert!(codex_written.contains(&"AGENTS.md".to_string()));
    assert!(codex_written.contains(&".codex/config.toml".to_string()));
    let (codex_id, codex_path) = codex::write_session(
        &homes,
        &loaded.sessions[0],
        &dst_str,
        &display_title,
        Some(&loaded.handoff),
    )
    .unwrap();
    assert!(codex_path.is_file());
    assert!(homes.codex_dir.join("session_index.jsonl").is_file());
    {
        let conn = rusqlite::Connection::open(&state_db).unwrap();
        let row: (String, String, Option<String>) = conn
            .query_row(
                "SELECT name, history_mode, project_id FROM threads WHERE id=?1",
                [&codex_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row.0, display_title);
        assert_eq!(row.1, "paginated");
        assert_eq!(row.2.as_deref(), Some("proj-uuid-1"));

        let hconn = rusqlite::Connection::open(&history_db).unwrap();
        let item_count: i64 = hconn
            .query_row(
                "SELECT COUNT(*) FROM thread_items WHERE thread_id=?1",
                [&codex_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(item_count >= 2);
    }

    let codex_read = codex::read_session(&homes, &codex_id, false).unwrap();
    assert_eq!(codex_read.source_cwd, dst_str);
    assert_eq!(codex_read.title.as_deref(), Some(display_title.as_str()));
    assert!(codex_read
        .turns
        .iter()
        .any(|t| t.text.contains("Refactored auth cleanly.")));

    // Import into Antigravity auto-loaded rule + context
    let ag_files =
        antigravity::write_context_into_project(&dst_proj, &loaded.sessions[0], &loaded.handoff)
            .unwrap();
    let rule_path = ag_files
        .iter()
        .find(|p| p.ends_with("imported-handoff.md"))
        .expect("imported-handoff.md should exist");
    let rule_text = fs::read_to_string(rule_path).unwrap();
    assert!(rule_text.contains("## Recent Conversation Turns (Auto-Loaded)"));
    assert!(rule_text.contains("Refactored auth cleanly."));
}

#[test]
fn test_antigravity_native_pc_to_pc_migration() {
    std::env::set_var("AGENTCTX_SKIP_PROCESS_CHECK", "1");
    let pc1 = TempDir::new().unwrap();
    let pc2 = TempDir::new().unwrap();
    let homes1 = make_homes(&pc1);
    let homes2 = make_homes(&pc2);

    let sess_id = "native-agy-001";
    let src_proj = pc1.path().join("my_app");
    let dst_proj = pc2.path().join("my_app_pc2");
    fs::create_dir_all(&src_proj).unwrap();
    fs::create_dir_all(&dst_proj).unwrap();

    // Seed brain + transcript + conversations/<id>.db + conversation_summaries.db on PC1
    let logs = homes1
        .antigravity_dir
        .join("brain")
        .join(sess_id)
        .join(".system_generated")
        .join("logs");
    fs::create_dir_all(&logs).unwrap();
    fs::write(
        logs.join("transcript.jsonl"),
        r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-11-22T23:00:00Z","content":"<USER_REQUEST>\nBuild API\n</USER_REQUEST>"}"#,
    )
    .unwrap();
    fs::write(
        homes1
            .antigravity_dir
            .join("brain")
            .join(sess_id)
            .join("plan.md"),
        "# Native Plan",
    )
    .unwrap();

    fs::create_dir_all(homes1.antigravity_dir.join("conversations")).unwrap();
    let conv_db = homes1
        .antigravity_dir
        .join("conversations")
        .join(format!("{sess_id}.db"));
    {
        let conn = rusqlite::Connection::open(&conv_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE trajectory_meta (trajectory_id TEXT, cascade_id TEXT);
             INSERT INTO trajectory_meta VALUES ('t1', 'native-agy-001');",
        )
        .unwrap();
    }

    let raw_blob: Vec<u8> = vec![
        0x0A, 0x09, b'B', b'u', b'i', b'l', b'd', b' ', b'A', b'P', b'I',
    ];
    let sum_db1 = homes1.antigravity_dir.join("conversation_summaries.db");
    {
        let conn = rusqlite::Connection::open(&sum_db1).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id text PRIMARY KEY, title text NOT NULL DEFAULT '',
                preview text NOT NULL DEFAULT '', step_count integer NOT NULL DEFAULT 0,
                last_modified_time datetime NOT NULL, workspace_uris text NOT NULL,
                status text NOT NULL DEFAULT '', source text NOT NULL DEFAULT '',
                project_id text NOT NULL DEFAULT '', agent_name text NOT NULL DEFAULT '',
                parent_conversation_id text NOT NULL DEFAULT '', nesting_depth integer NOT NULL DEFAULT 0,
                battle_id text NOT NULL DEFAULT '', winning_conversation_id text NOT NULL DEFAULT '',
                not_fully_idle numeric NOT NULL DEFAULT 0, killed numeric NOT NULL DEFAULT 0,
                last_user_input_time datetime NOT NULL, last_user_input_step_index integer NOT NULL DEFAULT -1,
                app_data_dir text NOT NULL DEFAULT '', raw_summary blob, group_id text NOT NULL DEFAULT ''
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, preview, step_count, last_modified_time, workspace_uris, status, last_user_input_time, app_data_dir, raw_summary) VALUES (?1, ?2, ?3, 1, '2026-11-22T23:00:00Z', '[\"file:///old\"]', 'CASCADE_RUN_STATUS_IDLE', '2026-11-22T23:00:00Z', 'antigravity', ?4)",
            rusqlite::params![sess_id, "Build API Native", "Build API Native", raw_blob],
        )
        .unwrap();
    }

    // Export bundle with native files from PC1
    let session =
        antigravity::read_session(&homes1, sess_id, true, &src_proj.to_string_lossy()).unwrap();
    let manifest = Manifest {
        schema_version: "1.0".into(),
        bundle_id: "b-native".into(),
        created_at: Utc::now(),
        source_agent: AgentKind::Antigravity,
        source_os: std::env::consts::OS.into(),
        source_project_path: src_proj.to_string_lossy().to_string(),
        git: None,
        compact: true,
        redacted_secrets_count: 0,
        session_ids: vec![],
    };
    let mut bundle = build_bundle(manifest, Default::default(), vec![session], true);
    bundle.native_files = antigravity::collect_native_antigravity_files(&homes1, sess_id).unwrap();
    assert!(!bundle.native_files.is_empty());

    let bundle_path = pc1.path().join("native.ctx.tar.gz");
    write_bundle_file(&bundle, &bundle_path).unwrap();

    // Seed stale proto cache on PC2 to verify invalidation
    fs::create_dir_all(&homes2.antigravity_dir).unwrap();
    fs::write(
        homes2.antigravity_dir.join("agyhub_summaries_proto.pb"),
        b"stale-cache",
    )
    .unwrap();

    // Restore on PC2
    let loaded = read_bundle_file(&bundle_path).unwrap();
    let restored = antigravity::restore_native_antigravity_session(
        &homes2,
        sess_id,
        &dst_proj,
        "Build API Native",
        &loaded.native_files,
        false,
    )
    .unwrap();
    assert!(restored);
    assert!(homes2
        .antigravity_dir
        .join("conversations")
        .join(format!("{sess_id}.db"))
        .is_file());
    assert!(homes2
        .antigravity_dir
        .join("brain")
        .join(sess_id)
        .join("plan.md")
        .is_file());
    assert!(homes2
        .antigravity_dir
        .join("agyhub_summaries_proto.pb.bak")
        .is_file());

    let sum_db2 = homes2.antigravity_dir.join("conversation_summaries.db");
    let conn2 = rusqlite::Connection::open(&sum_db2).unwrap();
    let (title, ws_uris, blob): (String, String, Vec<u8>) = conn2
        .query_row(
            "SELECT title, workspace_uris, raw_summary FROM conversation_summaries WHERE conversation_id=?1",
            [sess_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(title, "Build API Native");
    assert!(ws_uris.contains("my_app_pc2"));
    assert_eq!(blob, raw_blob);
}

#[test]
fn test_git_push_pull_bundle() {
    let tmp = TempDir::new().unwrap();
    let bundle_file = tmp.path().join("sample.ctx.tar.gz");
    fs::write(&bundle_file, b"fake-bundle-bytes").unwrap();

    let repo_dir = tmp.path().join("sync-repo");
    fs::create_dir_all(&repo_dir).unwrap();
    Command::new("git")
        .arg("-C")
        .arg(&repo_dir)
        .args(["init"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(&repo_dir)
        .args(["config", "user.email", "test@example.com"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(&repo_dir)
        .args(["config", "user.name", "Test User"])
        .output()
        .unwrap();

    let pushed = push_bundle_to_git(&bundle_file, &repo_dir, "my-app").unwrap();
    assert!(pushed.is_file());

    let pulled = pull_bundle_from_git(&repo_dir, "my-app").unwrap();
    assert_eq!(fs::read(pulled).unwrap(), b"fake-bundle-bytes");
}

#[test]
fn test_e2e_encrypted_bundle_and_handoff_filtering() {
    use agentctx::bundle::{read_bundle_file_with_password, write_bundle_file_encrypted};
    use agentctx::crypto::is_encrypted_file;
    use agentctx::ir::{ToolSummary, UniversalSession, UniversalTurn};

    let tmp = TempDir::new().unwrap();
    let session = UniversalSession {
        session_id: "enc-sess-1".into(),
        title: Some("Encrypted Session".into()),
        created_at: Some(Utc::now()),
        updated_at: Some(Utc::now()),
        source_agent: AgentKind::Antigravity,
        source_cwd: r"C:\Users\Diego\proj".into(),
        git_branch: Some("main".into()),
        turns: vec![UniversalTurn {
            role: TurnRole::Assistant,
            timestamp: Some(Utc::now()),
            text: "Updated router".into(),
            tool_summaries: vec![ToolSummary {
                tool_name: "read_file".into(),
                summary: "read builtin skill".into(),
                files_touched: vec![
                    r"C:\Users\Diego\.gemini\antigravity\builtin\skills\guide\SKILL.md".into(),
                    r"C:\Users\Diego\proj\src\router.rs".into(),
                ],
            }],
        }],
        artifacts: vec![],
    };

    let manifest = Manifest {
        schema_version: "1.0".into(),
        bundle_id: "enc-b1".into(),
        created_at: Utc::now(),
        source_agent: AgentKind::Antigravity,
        source_os: "windows".into(),
        source_project_path: r"C:\Users\Diego\proj".into(),
        git: None,
        compact: true,
        redacted_secrets_count: 0,
        session_ids: vec![],
    };

    let bundle = build_bundle(manifest, Default::default(), vec![session], true);
    assert!(bundle.handoff.contains("router.rs"));
    assert!(!bundle.handoff.contains("SKILL.md"));

    let out = tmp.path().join("secret.ctx.tar.gz");
    write_bundle_file_encrypted(&bundle, &out, Some("correct-horse-battery")).unwrap();
    assert!(is_encrypted_file(&out).unwrap());

    assert!(read_bundle_file_with_password(&out, None).is_err());
    assert!(read_bundle_file_with_password(&out, Some("wrong-pass")).is_err());

    let decrypted = read_bundle_file_with_password(&out, Some("correct-horse-battery")).unwrap();
    assert_eq!(decrypted.manifest.bundle_id, "enc-b1");
    assert_eq!(
        decrypted.sessions[0].title.as_deref(),
        Some("Encrypted Session")
    );
}
