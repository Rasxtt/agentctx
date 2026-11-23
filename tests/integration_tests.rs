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

    // 2. Build & write bundle
    let session =
        antigravity::read_session(&homes, sess_id, true, &src_proj.to_string_lossy()).unwrap();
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
    let (claude_id, claude_path) = claude::write_session(
        &homes,
        &loaded.sessions[0],
        &dst_str,
        Some("main"),
        Some(&loaded.handoff),
        true,
    )
    .unwrap();
    assert!(claude_path.is_file());
    let claude_read = claude::read_session(&homes, &claude_id, false).unwrap();
    assert!(claude_read
        .turns
        .iter()
        .any(|t| t.role == TurnRole::User && t.text.contains("[REDACTED:ANTHROPIC_KEY]")));
    assert!(claude_read.turns.iter().any(|t| t.text.contains(&dst_str)));

    // Import into Codex
    let codex_written =
        write_project_config(&dst_proj, AgentKind::Codex, &loaded.config, true).unwrap();
    assert!(codex_written.contains(&"AGENTS.md".to_string()));
    assert!(codex_written.contains(&".codex/config.toml".to_string()));
    let (codex_id, codex_path) =
        codex::write_session(&homes, &loaded.sessions[0], &dst_str, Some(&loaded.handoff)).unwrap();
    assert!(codex_path.is_file());
    let codex_read = codex::read_session(&homes, &codex_id, false).unwrap();
    assert_eq!(codex_read.source_cwd, dst_str);
    assert!(codex_read
        .turns
        .iter()
        .any(|t| t.text.contains("Refactored auth cleanly.")));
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
