//! One test per bug found in the pre-release review.

use agentctx::adapters::project_config::{read_project_config, write_project_config};
use agentctx::adapters::{antigravity, claude, codex, AgentHomes};
use agentctx::bundle::ContextBundle;
use agentctx::ir::{
    AgentKind, Manifest, McpServer, NativeFile, ProjectConfig, RelativeFile, SkillDir, TurnRole,
    UniversalSession,
};
use agentctx::scrubber::{redact_secrets, remap_path_text, remap_paths_text};
use agentctx::service::{
    collect_sessions, create_bundle_from_local, export_bundle_to_path, import_bundle_into_target,
    inspect_bundle_path,
};
use agentctx::sync::{pull_bundle_from_git, push_bundle_to_git};
use chrono::Utc;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

const KEY: &str = "sk-ant-api03-A1b2C3d4A1b2C3d4A1b2C3d4A1b2C3d4";

struct Lab {
    _tmp: TempDir,
    root: PathBuf,
    homes: AgentHomes,
}

impl Lab {
    fn new() -> Self {
        std::env::set_var("AGENTCTX_SKIP_PROCESS_CHECK", "1");
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().to_path_buf();
        let homes = AgentHomes {
            antigravity_dir: root.join(".gemini").join("antigravity"),
            claude_dir: root.join(".claude"),
            codex_dir: root.join(".codex"),
        };
        Self {
            _tmp: tmp,
            root,
            homes,
        }
    }

    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn claude_session(&self, file_id: &str, inner_id: &str, cwd: &Path, text: &str) {
        let line = |kind: &str| {
            json!({"type": kind, "sessionId": inner_id, "cwd": cwd, "timestamp": "2026-01-01T00:00:00Z",
                   "message": {"content": text}})
        };
        write(
            &self
                .homes
                .claude_dir
                .join("projects/p")
                .join(format!("{file_id}.jsonl")),
            &format!("{}\n{}\n", line("user"), line("assistant")),
        );
    }

    fn antigravity_session(&self, id: &str, text: &str, touched: &Path) {
        let user =
            json!({"type": "USER_INPUT", "created_at": "2026-01-01T00:00:00Z", "content": text});
        let plan = json!({"type": "PLANNER_RESPONSE", "content": "done",
                          "tool_calls": [{"name": "edit", "args": {"TargetFile": touched}}]});
        write(
            &self
                .homes
                .antigravity_dir
                .join("brain")
                .join(id)
                .join(".system_generated/logs/transcript.jsonl"),
            &format!("{user}\n{plan}\n"),
        );
        sqlite(&self.conversation(id), "old");
    }

    fn conversation(&self, id: &str) -> PathBuf {
        let dir = self.homes.antigravity_dir.join("conversations");
        fs::create_dir_all(&dir).unwrap();
        dir.join(format!("{id}.db"))
    }

    fn import(&self, bundle: &mut ContextBundle, to: AgentKind, project: &Path, force: bool) {
        self.try_import(bundle, to, project, force).unwrap();
    }

    fn try_import(
        &self,
        bundle: &mut ContextBundle,
        to: AgentKind,
        project: &Path,
        force: bool,
    ) -> anyhow::Result<()> {
        import_bundle_into_target(&self.homes, bundle, to, project, None, force, true).map(|_| ())
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn sqlite(path: &Path, value: &str) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch("CREATE TABLE m (t TEXT)").unwrap();
    conn.execute("INSERT INTO m VALUES (?1)", [value]).unwrap();
}

fn read_sqlite(path: &Path) -> String {
    let conn = Connection::open(path).unwrap();
    conn.query_row("SELECT t FROM m", [], |r| r.get(0)).unwrap()
}

fn empty_bundle() -> ContextBundle {
    ContextBundle {
        manifest: Manifest {
            schema_version: "1.0".into(),
            bundle_id: "b".into(),
            created_at: Utc::now(),
            source_agent: AgentKind::ClaudeCode,
            source_os: "linux".into(),
            source_project_path: "/x".into(),
            git: None,
            compact: false,
            redacted_secrets_count: 0,
            session_ids: vec![],
        },
        config: ProjectConfig::default(),
        sessions: vec![UniversalSession {
            session_id: "s".into(),
            title: None,
            created_at: None,
            updated_at: None,
            source_agent: AgentKind::ClaudeCode,
            source_cwd: "/x".into(),
            git_branch: None,
            turns: vec![],
            artifacts: vec![],
        }],
        handoff: String::new(),
        native_files: vec![],
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

fn git_identity(dir: &Path) {
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "user.name", "Test"]);
}

fn cli(lab: &Lab, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agentctx"));
    cmd.args(args)
        .env("AGENTCTX_HOME", &lab.root)
        .env("AGENTCTX_SKIP_PROCESS_CHECK", "1")
        .env_remove("AGENTCTX_PASSWORD")
        .current_dir(&lab.root)
        .stdin(Stdio::null());
    cmd
}

#[test]
fn every_text_field_is_redacted() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    lab.claude_session("s", "s", &proj, KEY);
    write(
        &lab.homes.claude_dir.join("projects/p/s.jsonl"),
        &format!(
            "{}\n{}\n",
            json!({"type": "custom-title", "customTitle": format!("t {KEY}")}),
            json!({"type": "user", "cwd": proj, "message": {"content": KEY}})
        ),
    );
    write(
        &proj.join(".mcp.json"),
        &json!({"mcpServers": {"x": {"command": "npx", "url": "https://h/?api_key=plainvalue",
            "args": ["--key", KEY, "--token", "unrecognisable", "--password=hunter22", "-y", "pkg"]}}})
        .to_string(),
    );
    git(&proj, &["init", "-q"]);
    git(
        &proj,
        &[
            "remote",
            "add",
            "origin",
            "https://me:opaque@github.com/a/b",
        ],
    );

    let bundle =
        create_bundle_from_local(&lab.homes, AgentKind::ClaudeCode, None, &proj, true, true)
            .unwrap();
    let all = format!("{bundle:?}");
    for secret in [KEY, "plainvalue", "unrecognisable", "hunter22", "opaque"] {
        assert!(!all.contains(secret), "{secret} leaked");
    }
    let args = &bundle.config.mcp_servers[0].args;
    assert_eq!(&args[5..], ["-y", "pkg"]);
}

#[test]
fn native_files_only_leave_encrypted() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    lab.antigravity_session("s", KEY, &proj.join("a.rs"));
    let export = |redact, password| {
        let out = lab.root.join("b.ctx.tar.gz");
        let from = AgentKind::Antigravity;
        export_bundle_to_path(&lab.homes, from, None, &proj, &out, true, redact, password).unwrap();
        inspect_bundle_path(&out, password).unwrap().bundle
    };

    let plain = export(true, None);
    assert!(plain.native_files.is_empty());
    assert!(!format!("{plain:?}").contains(KEY));
    assert!(!export(true, Some("pw")).native_files.is_empty());
    assert!(!export(false, None).native_files.is_empty());
}

#[test]
fn common_secret_formats_are_detected() {
    // Assembled at run time so secret scanners do not flag this file.
    let ab = "a1B2c3D4";
    let secrets = [
        format!("sk_{}_{}", "live", ab.repeat(3)),
        format!("xoxb-{}", "1234567890-abcdEFGH"),
        format!("glpat-{}", ab.repeat(3)),
        format!("npm_{}", "a1B2".repeat(9)),
        format!("eyJ{ab}.eyJ{ab}.{ab}{ab}"),
        format!("aws_secret_access_key={}", ab.repeat(5)),
        "DB_PASSWORD=Sup3rClave!".to_string(),
        r#""password": "Sup3rClave!""#.to_string(),
        "postgres://me:Sup3rClave@db/x".to_string(),
    ];
    for secret in &secrets {
        let (clean, count) = redact_secrets(secret);
        assert_eq!(count, 1, "{secret} -> {clean}");
        assert!(
            !clean.contains("Sup3rClave") && !clean.contains(ab),
            "{clean}"
        );
    }

    for text in [
        "rama task-implementar-login-de-usuarios",
        "let password = request.form.password;",
        "PASSWORD=$DB_PASSWORD",
        "https://example.com:8080/a@b",
        "max_tokens=4096000",
    ] {
        assert_eq!(redact_secrets(text), (text.to_string(), 0));
    }
}

#[test]
fn bundles_cannot_write_outside_the_project() {
    let lab = Lab::new();
    let proj = lab.dir("deep/app");
    let file = |path: &str| RelativeFile {
        relative_path: path.into(),
        content: "x".into(),
    };
    let outside = lab.root.join("PWN").to_string_lossy().to_string();

    for bad in ["../../PWN", "a/../../PWN", r"..\..\PWN", outside.as_str()] {
        let mut by_artifact = empty_bundle();
        by_artifact.sessions[0].artifacts.push(file(bad));
        let mut by_session = empty_bundle();
        by_session.sessions[0].session_id = bad.into();
        let mut by_skill_name = empty_bundle();
        by_skill_name.config.skills.push(SkillDir {
            name: bad.into(),
            files: vec![file("ok")],
        });
        let mut by_skill_file = empty_bundle();
        by_skill_file.config.skills.push(SkillDir {
            name: "ok".into(),
            files: vec![file(bad)],
        });
        let mut by_native = empty_bundle();
        by_native.native_files.push(NativeFile {
            relative_path: bad.into(),
            bytes: vec![],
        });
        for mut bundle in [
            by_artifact,
            by_session,
            by_skill_name,
            by_skill_file,
            by_native,
        ] {
            let result = lab.try_import(&mut bundle, AgentKind::Antigravity, &proj, true);
            assert!(result.is_err(), "{bad} was accepted");
        }
    }
    assert_eq!(fs::read_dir(&proj).unwrap().count(), 0);
}

#[test]
fn sessions_come_only_from_the_requested_project() {
    let lab = Lab::new();
    let (a, b, empty) = (lab.dir("a"), lab.dir("b"), lab.dir("empty"));
    lab.antigravity_session("in-a", "x", &a.join("src/main.rs"));
    lab.antigravity_session("in-b", "x", &b.join("src/main.rs"));
    lab.claude_session("c", "c", &b, "x");

    let from = AgentKind::Antigravity;
    let bundle = create_bundle_from_local(&lab.homes, from, None, &a, true, true).unwrap();
    assert_eq!(bundle.sessions[0].session_id, "in-a");
    // The project root is kept even though the only file touched was in `src`.
    assert_eq!(Path::new(&bundle.sessions[0].source_cwd), a);

    for from in [AgentKind::Antigravity, AgentKind::ClaudeCode] {
        assert!(create_bundle_from_local(&lab.homes, from, None, &empty, true, true).is_err());
    }
}

#[test]
fn codex_threads_start_restricted_and_fail_cleanly() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    lab.dir(".codex");
    let db = lab.homes.codex_dir.join("state_5.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("CREATE TABLE threads (id, name, cwd, sandbox_policy, approval_mode)")
        .unwrap();
    lab.import(&mut empty_bundle(), AgentKind::Codex, &proj, false);
    let row: (String, String) = conn
        .query_row(
            "SELECT sandbox_policy, approval_mode FROM threads",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(row, (r#"{"type":"read-only"}"#.into(), "on-request".into()));
    assert_eq!(codex::list_sessions(&lab.homes, None).unwrap().len(), 1);

    conn.execute_batch("DROP TABLE threads; CREATE TABLE threads (id, extra TEXT NOT NULL)")
        .unwrap();
    assert!(lab
        .try_import(&mut empty_bundle(), AgentKind::Codex, &proj, false)
        .is_err());
    assert_eq!(codex::list_sessions(&lab.homes, None).unwrap().len(), 1);
}

#[test]
fn paths_are_remapped_once_and_only_whole() {
    let remap = |text| remap_path_text(text, "/u/app", "/u/app-2");
    assert_eq!(remap("see /u/app/x.rs."), "see /u/app-2/x.rs.");
    assert_eq!(remap("in /u/app."), "in /u/app-2.");
    assert_eq!(remap("file:///u/app/x"), "file:///u/app-2/x");
    for other in [
        "/u/app-old/x",
        "/u/application",
        "/mnt/u/app/x",
        "/u/app.old",
    ] {
        assert_eq!(remap(other), other);
    }
    assert_eq!(
        remap_paths_text("/u/app/x /u/app/sub/y", &["/u/app", "/u/app/sub"], r"C:\n"),
        r"C:\n\x C:\n\y"
    );

    let lab = Lab::new();
    let (app, app2) = (lab.dir("app"), lab.root.join("app-2"));
    let text = app.join("x.rs").to_string_lossy().to_string();
    lab.claude_session("s", "s", &app, &text);
    let from = AgentKind::ClaudeCode;
    let mut bundle = create_bundle_from_local(&lab.homes, from, None, &app, true, true).unwrap();
    fs::create_dir_all(&app2).unwrap();
    lab.import(&mut bundle, AgentKind::Codex, &app2, false);
    assert_eq!(
        Path::new(&bundle.sessions[0].turns[0].text),
        app2.join("x.rs")
    );
}

#[test]
fn git_sync_works_between_two_computers() {
    let lab = Lab::new();
    let remote = lab.dir("remote.git");
    git(&remote, &["init", "-q", "--bare"]);
    let url = remote.to_string_lossy().to_string();
    let bundle = lab.root.join("bundle");
    let setup = |name: &str| {
        let repo = lab.dir(name);
        git(&repo, &["init", "-q"]);
        git_identity(&repo);
        git(&repo, &["remote", "add", "origin", &url]);
        repo
    };
    let (pc1, pc2) = (setup("pc1"), setup("pc2"));
    write(&pc1.join(".env"), "SECRET=1");

    fs::write(&bundle, "one").unwrap();
    push_bundle_to_git(&bundle, &pc1, "a").unwrap();
    let tracked = Command::new("git")
        .arg("-C")
        .arg(&pc1)
        .arg("ls-files")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&tracked.stdout).trim(),
        "bundles/a.ctx.tar.gz"
    );

    // The second computer starts empty, pushes its own bundle, and both see both.
    fs::write(&bundle, "two").unwrap();
    push_bundle_to_git(&bundle, &pc2, "b").unwrap();
    fs::write(&bundle, "three").unwrap();
    push_bundle_to_git(&bundle, &pc1, "a").unwrap();
    for (repo, name, content) in [(&pc1, "b", "two"), (&pc2, "a", "three")] {
        let path = pull_bundle_from_git(repo, name).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), content);
    }

    // A commit left behind by a failed push is replayed on top of the remote.
    write(&pc2.join("bundles/c.ctx.tar.gz"), "offline");
    git(&pc2, &["add", "."]);
    git(&pc2, &["commit", "-q", "-m", "offline"]);
    fs::write(&bundle, "four").unwrap();
    push_bundle_to_git(&bundle, &pc1, "a").unwrap();
    push_bundle_to_git(&bundle, &pc2, "b").unwrap();
    assert!(pull_bundle_from_git(&pc1, "c").is_ok());
    assert!(push_bundle_to_git(&bundle, &pc1, " ").is_err());
}

#[test]
fn migrating_elsewhere_keeps_the_project_config() {
    let lab = Lab::new();
    let (src, dst) = (lab.dir("src-app"), lab.dir("dst-app"));
    write(&src.join("CLAUDE.md"), "RULE");
    lab.claude_session("s", "s", &src, "x");
    let from = AgentKind::ClaudeCode;
    let mut bundle =
        create_bundle_from_local(&lab.homes, from, Some("s"), &dst, true, true).unwrap();
    lab.import(&mut bundle, AgentKind::Codex, &dst, false);
    assert!(fs::read_to_string(dst.join("AGENTS.md"))
        .unwrap()
        .contains("RULE"));
}

#[test]
fn force_merges_mcp_and_keeps_backups() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    write(&proj.join(".codex/config.toml"), "model = \"m\"\n");
    write(
        &proj.join(".mcp.json"),
        r#"{"other": 1, "mcpServers": {"mine": {}}}"#,
    );
    write(&proj.join("AGENTS.md"), "MINE");
    let mut cfg = ProjectConfig::default();
    cfg.mcp_servers.push(McpServer {
        name: "x".into(),
        command: Some("c".into()),
        args: vec![],
        url: None,
        env_keys: vec!["K".into()],
    });
    cfg.rules.push(agentctx::ir::RuleFile {
        name: "CLAUDE.md".into(),
        relative_source: "CLAUDE.md".into(),
        content: "NEW".into(),
    });
    for target in [AgentKind::Codex, AgentKind::ClaudeCode] {
        write_project_config(&proj, target, &cfg, true).unwrap();
    }

    let toml: toml::Table = fs::read_to_string(proj.join(".codex/config.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(toml["model"].as_str(), Some("m"));
    assert_eq!(toml["mcp_servers"]["x"]["env"]["K"].as_str(), Some("${K}"));
    let json: Value =
        serde_json::from_str(&fs::read_to_string(proj.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(json["other"], 1);
    assert!(json["mcpServers"]["mine"].is_object() && json["mcpServers"]["x"].is_object());
    assert_eq!(
        fs::read_to_string(proj.join("AGENTS.md.agentctx-bak")).unwrap(),
        "MINE"
    );
}

#[test]
fn repeated_migrations_do_not_duplicate_rules() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    write(&proj.join("CLAUDE.md"), "ONLY RULE");
    for _ in 0..3 {
        for (from, to) in [
            (AgentKind::ClaudeCode, AgentKind::ClaudeCode),
            (AgentKind::ClaudeCode, AgentKind::Codex),
            (AgentKind::Codex, AgentKind::ClaudeCode),
        ] {
            let cfg = read_project_config(&proj, from).unwrap();
            assert_eq!(cfg.rules.len(), 1);
            write_project_config(&proj, to, &cfg, false).unwrap();
        }
    }
    assert!(!proj.join(".claude/rules/imported-ctx.md").exists());
    let agents = fs::read_to_string(proj.join("AGENTS.md")).unwrap();
    assert_eq!(agents.matches("ONLY RULE").count(), 1);
}

#[test]
fn restoring_never_loses_the_local_conversation() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    lab.antigravity_session("s", "hi", &proj.join("a.rs"));
    let from = AgentKind::Antigravity;
    let mut bundle = create_bundle_from_local(&lab.homes, from, None, &proj, true, true).unwrap();
    // Unchanged content is not a conflict.
    lab.import(&mut bundle, from, &proj, false);

    // Newer local work, still in the write-ahead log.
    let db = lab.conversation("s");
    let conn = Connection::open(&db).unwrap();
    conn.pragma_update(None, "journal_mode", "wal").unwrap();
    conn.execute("UPDATE m SET t = 'newer'", []).unwrap();
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    let (db_bytes, wal_bytes) = (fs::read(&db).unwrap(), fs::read(&wal).unwrap());
    drop(conn);
    fs::write(&db, db_bytes).unwrap();
    fs::write(&wal, wal_bytes).unwrap();

    let rule = proj.join(".agents/rules/imported-handoff.md");
    fs::remove_file(&rule).unwrap();
    assert!(lab.try_import(&mut bundle, from, &proj, false).is_err());
    assert!(!rule.exists(), "a refused import must not write anything");

    lab.import(&mut bundle, from, &proj, true);
    assert_eq!(read_sqlite(&db), "old");
    let backups = lab.homes.antigravity_dir.join("agentctx-backups");
    let saved = fs::read_dir(backups)
        .unwrap()
        .map(|e| e.unwrap().path().join("conversations").join("s.db"))
        .find(|p| p.exists())
        .unwrap();
    assert_eq!(read_sqlite(&saved), "newer");
}

#[test]
fn listed_claude_sessions_can_be_opened() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    lab.claude_session("fork", "parent", &proj, "x");
    lab.claude_session("agent-1", "parent", &proj, "subagent");
    let file = lab.homes.claude_dir.join("projects/p/fork.jsonl");
    let mut bytes = fs::read(&file).unwrap();
    bytes.extend(b"{\"bad\":\"\xff\"}\n");
    fs::write(&file, bytes).unwrap();

    let list = claude::list_sessions(&lab.homes, None).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].session_id, "fork");
    assert!(claude::read_session(&lab.homes, "fork", true).is_ok());
}

#[test]
fn codex_ids_are_exact_and_tools_stay_in_their_turn() {
    let lab = Lab::new();
    let item = |payload: Value| json!({"type": "response_item", "payload": payload}).to_string();
    let message = |role: &str, text: &str| {
        item(json!({"type": "message", "role": role, "content": [{"text": text}]}))
    };
    let lines = [
        json!({"type": "session_meta", "payload": {"id": "abc-2", "cwd": "/x"}}).to_string(),
        message("user", "q1"),
        message("assistant", "a1"),
        item(json!({"type": "function_call", "name": "shell", "arguments": "ls"})),
        message("user", "q2"),
        message("assistant", "a2"),
    ];
    write(
        &lab.homes.codex_dir.join("sessions/rollout-1-abc-2.jsonl"),
        &lines.join("\n"),
    );
    assert!(codex::read_session(&lab.homes, "rollout", true).is_err());
    let session = codex::read_session(&lab.homes, "abc-2", true).unwrap();
    let tools: Vec<_> = session
        .turns
        .iter()
        .map(|t| (t.role, t.tool_summaries.len()))
        .collect();
    use TurnRole::{Assistant, User};
    assert_eq!(
        tools,
        [
            (User, 0),
            (Assistant, 0),
            (Assistant, 1),
            (User, 0),
            (Assistant, 0)
        ]
    );
}

#[test]
fn antigravity_reads_accents_and_other_schemas() {
    let lab = Lab::new();
    let proj = lab.dir("diseño nuevo");
    lab.antigravity_session("s", "x", &proj.join("a.rs"));
    let from = AgentKind::Antigravity;
    let mut bundle = create_bundle_from_local(&lab.homes, from, None, &proj, true, true).unwrap();
    lab.import(&mut bundle, from, &proj, false);
    let db = lab.homes.antigravity_dir.join("conversation_summaries.db");
    let conn = Connection::open(&db).unwrap();
    let uri: String = conn
        .query_row(
            "SELECT workspace_uris FROM conversation_summaries",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(uri.contains("dise%C3%B1o%20nuevo"), "{uri}");
    let listed = collect_sessions(&lab.homes, Some(from), Some(&proj)).unwrap();
    assert!(listed[0].cwd.ends_with("diseño nuevo"));

    conn.execute_batch("ALTER TABLE conversation_summaries DROP COLUMN group_id")
        .unwrap();
    assert!(antigravity::collect_native_antigravity_files(&lab.homes, "s").is_ok());
}

#[test]
fn cli_encrypts_from_the_environment_and_rejects_typos() {
    let lab = Lab::new();
    let proj = lab.dir("app");
    lab.claude_session("s", "s", &proj, "x");
    let out = lab.root.join("b.ctx.tar.gz");
    let out_arg = out.to_string_lossy().to_string();
    let export = |project: &str| {
        cli(
            &lab,
            &[
                "export",
                "--from",
                "claude",
                "--project",
                project,
                "--out",
                &out_arg,
            ],
        )
        .env("AGENTCTX_PASSWORD", "pw")
        .status()
        .unwrap()
    };
    assert!(export("app").success());
    assert!(inspect_bundle_path(&out, None).is_err());
    assert!(inspect_bundle_path(&out, Some("pw")).is_ok());

    assert!(!export("typo").success());
    assert!(!lab.root.join("typo").exists());
}

#[test]
fn unknown_bundle_versions_are_rejected() {
    let lab = Lab::new();
    let mut bundle = empty_bundle();
    bundle.manifest.schema_version = "99.0".into();
    let path = lab.root.join("b.ctx.tar.gz");
    agentctx::bundle::write_bundle_file(&bundle, &path).unwrap();
    assert!(inspect_bundle_path(&path, None).is_err());
}
