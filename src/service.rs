use crate::adapters::project_config::{read_project_config, write_project_config};
use crate::adapters::{antigravity, claude, codex, format_target_title, AgentHomes};
use crate::bundle::{
    build_bundle, read_bundle_file_with_password, remap_bundle_paths, validate_bundle_paths,
    write_bundle_file_encrypted, ContextBundle,
};
use crate::crypto::is_encrypted_file;
use crate::git::inspect_git_state;
use crate::ir::{AgentKind, Manifest, SessionInfo, UniversalSession};
use crate::scrubber::is_same_project;
use crate::sync::{pull_bundle_from_git, push_bundle_to_git};
use anyhow::{Context, Result};
use chrono::Utc;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ImportedSessionOutcome {
    pub agent: AgentKind,
    pub session_id: String,
    pub display_title: String,
    pub primary_path: PathBuf,
    pub resume_command: Option<String>,
    pub restored_native: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ImportReport {
    pub git_warning: Option<String>,
    pub written_configs: Vec<String>,
    pub sessions: Vec<ImportedSessionOutcome>,
}

#[derive(Debug, Clone)]
pub struct InspectReport {
    pub encrypted: bool,
    pub bundle: ContextBundle,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RunningProcesses {
    pub antigravity: bool,
    pub codex: bool,
}

pub fn check_running_processes() -> RunningProcesses {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = Command::new("tasklist")
            .args(["/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return RunningProcesses {
                antigravity: text.contains("antigravity.exe"),
                codex: text.contains("codex.exe"),
            };
        }
        RunningProcesses::default()
    }
    #[cfg(not(windows))]
    {
        let antigravity = Command::new("pgrep")
            .args(["-i", "antigravity"])
            .output()
            .is_ok_and(|o| o.status.success());
        let codex = Command::new("pgrep")
            .args(["-x", "codex"])
            .output()
            .is_ok_and(|o| o.status.success());
        RunningProcesses { antigravity, codex }
    }
}

pub fn resolve_project_dir(project: Option<PathBuf>, cwd: &Path) -> Result<PathBuf> {
    let dir = project.unwrap_or_else(|| cwd.to_path_buf());
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }
    Ok(canonical_dir(dir))
}

/// Like [`resolve_project_dir`] for a folder that is only read: a missing one is an error.
pub fn resolve_source_dir(project: Option<PathBuf>, cwd: &Path) -> Result<PathBuf> {
    let dir = project.unwrap_or_else(|| cwd.to_path_buf());
    if !dir.is_dir() {
        anyhow::bail!("Project folder not found: {}", dir.display());
    }
    Ok(canonical_dir(dir))
}

fn canonical_dir(dir: PathBuf) -> PathBuf {
    let canon = std::fs::canonicalize(&dir).unwrap_or(dir);
    match canon.to_string_lossy().strip_prefix(r"\\?\") {
        Some(stripped) => PathBuf::from(stripped),
        None => canon,
    }
}

pub fn collect_sessions(
    homes: &AgentHomes,
    from: Option<AgentKind>,
    project: Option<&Path>,
) -> Result<Vec<SessionInfo>> {
    let mut all = Vec::new();
    match from {
        Some(AgentKind::Antigravity) => all.extend(antigravity::list_sessions(homes)?),
        Some(AgentKind::ClaudeCode) => all.extend(claude::list_sessions(homes, None)?),
        Some(AgentKind::Codex) => all.extend(codex::list_sessions(homes, None)?),
        None => {
            all.extend(antigravity::list_sessions(homes)?);
            all.extend(claude::list_sessions(homes, None)?);
            all.extend(codex::list_sessions(homes, None)?);
        }
    }
    if let Some(project) = project {
        // Antigravity sessions may only know a subfolder of their project.
        all.retain(|s| is_same_project(&s.cwd, project, s.agent == AgentKind::Antigravity));
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    Ok(all)
}

pub fn read_session_detail(
    homes: &AgentHomes,
    agent: AgentKind,
    session_id: &str,
    project_dir: &Path,
    compact: bool,
) -> Result<UniversalSession> {
    let proj_str = project_dir.to_string_lossy().to_string();
    match agent {
        AgentKind::Antigravity => antigravity::read_session(homes, session_id, compact, &proj_str),
        AgentKind::ClaudeCode => claude::read_session(homes, session_id, compact),
        AgentKind::Codex => codex::read_session(homes, session_id, compact),
    }
}

/// Most recent session of `from` recorded in `project_dir`.
pub fn latest_session_id(
    homes: &AgentHomes,
    from: AgentKind,
    project_dir: &Path,
) -> Result<Option<String>> {
    let sessions = collect_sessions(homes, Some(from), Some(project_dir))?;
    Ok(sessions.into_iter().next().map(|s| s.session_id))
}

pub fn create_bundle_from_local(
    homes: &AgentHomes,
    from: AgentKind,
    session_id: Option<&str>,
    project_dir: &Path,
    compact: bool,
    redact: bool,
) -> Result<ContextBundle> {
    let chosen_id = match session_id {
        Some(id) => id.to_string(),
        None => latest_session_id(homes, from, project_dir)?.with_context(|| {
            format!(
                "No {from} sessions found for {}. Run the command from the project folder, or pick one from `agentctx list` with --session <ID>.",
                project_dir.display()
            )
        })?,
    };

    let proj_str = project_dir.to_string_lossy().to_string();
    let session = read_session_detail(homes, from, &chosen_id, project_dir, compact)?;

    // `project_dir` can be the destination of a migration: read settings where the session lived.
    let session_dir = Path::new(&session.source_cwd);
    let config_dir =
        if session_dir.is_dir() && !is_same_project(&session.source_cwd, project_dir, true) {
            session_dir
        } else {
            project_dir
        };
    let config = read_project_config(config_dir, from)?;
    let git = inspect_git_state(config_dir);
    let manifest = Manifest {
        schema_version: "1.0".to_string(),
        bundle_id: Uuid::new_v4().to_string(),
        created_at: Utc::now(),
        source_agent: from,
        source_os: std::env::consts::OS.to_string(),
        source_project_path: if session.source_cwd.is_empty() {
            proj_str
        } else {
            session.source_cwd.clone()
        },
        git,
        compact,
        redacted_secrets_count: 0,
        session_ids: vec![session.session_id.clone()],
    };

    let native_files = match from {
        AgentKind::Antigravity => {
            antigravity::collect_native_antigravity_files(homes, &session.session_id)?
        }
        _ => Vec::new(),
    };

    let mut bundle = build_bundle(manifest, config, vec![session], redact);
    bundle.native_files = native_files;
    Ok(bundle)
}

/// Drops the app's raw files from a bundle that leaves this computer unencrypted. They hold the
/// whole conversation in formats that cannot be redacted.
fn drop_unprotected_native_files(bundle: &mut ContextBundle, redact: bool, password: Option<&str>) {
    if redact && !password.is_some_and(|p| !p.is_empty()) {
        bundle.native_files.clear();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn export_bundle_to_path(
    homes: &AgentHomes,
    from: AgentKind,
    session_id: Option<&str>,
    project_dir: &Path,
    out_path: &Path,
    compact: bool,
    redact: bool,
    password: Option<&str>,
) -> Result<ContextBundle> {
    let mut bundle =
        create_bundle_from_local(homes, from, session_id, project_dir, compact, redact)?;
    drop_unprotected_native_files(&mut bundle, redact, password);
    write_bundle_file_encrypted(&bundle, out_path, password)?;
    Ok(bundle)
}

pub fn inspect_bundle_path(path: &Path, password: Option<&str>) -> Result<InspectReport> {
    let encrypted = is_encrypted_file(path)?;
    let bundle = read_bundle_file_with_password(path, password)?;
    Ok(InspectReport { encrypted, bundle })
}

#[allow(clippy::too_many_arguments)]
pub fn import_bundle_into_target(
    homes: &AgentHomes,
    bundle: &mut ContextBundle,
    to: AgentKind,
    target_project_dir: &Path,
    title_override: Option<&str>,
    force: bool,
    include_handoff: bool,
) -> Result<ImportReport> {
    // Check everything that can refuse the import before writing the first file.
    validate_bundle_paths(bundle)?;
    match to {
        AgentKind::Codex => codex::ensure_can_write(homes)?,
        AgentKind::Antigravity => {
            for session in &bundle.sessions {
                antigravity::ensure_can_restore(
                    homes,
                    &session.session_id,
                    &bundle.native_files,
                    force,
                )?;
            }
        }
        AgentKind::ClaudeCode => {}
    }

    let target_cwd = target_project_dir.to_string_lossy().to_string();
    remap_bundle_paths(bundle, &target_cwd);

    let mut git_warning = None;
    if let (Some(src_git), Some(dst_git)) =
        (&bundle.manifest.git, inspect_git_state(target_project_dir))
    {
        if src_git.branch != dst_git.branch || src_git.commit_sha != dst_git.commit_sha {
            git_warning = Some(format!(
                "Git mismatch! Bundle exported at branch `{}` ({}) vs current `{}` ({}).",
                src_git.branch.as_deref().unwrap_or("-"),
                src_git
                    .commit_sha
                    .as_deref()
                    .map(|s| &s[..s.len().min(8)])
                    .unwrap_or("-"),
                dst_git.branch.as_deref().unwrap_or("-"),
                dst_git
                    .commit_sha
                    .as_deref()
                    .map(|s| &s[..s.len().min(8)])
                    .unwrap_or("-"),
            ));
        }
    }

    let written_configs = write_project_config(target_project_dir, to, &bundle.config, force)?;
    let handoff_opt = if include_handoff {
        Some(bundle.handoff.as_str())
    } else {
        None
    };

    let dst_branch = inspect_git_state(target_project_dir).and_then(|g| g.branch);
    let mut outcomes = Vec::new();

    for session in &bundle.sessions {
        let display_title = format_target_title(title_override, session, &target_cwd);
        match to {
            AgentKind::ClaudeCode => {
                let (new_id, path) = claude::write_session(
                    homes,
                    session,
                    &target_cwd,
                    &display_title,
                    dst_branch.as_deref(),
                    handoff_opt,
                    force,
                )?;
                outcomes.push(ImportedSessionOutcome {
                    agent: to,
                    session_id: new_id.clone(),
                    display_title,
                    primary_path: path,
                    resume_command: Some(format!("claude --resume {new_id}")),
                    restored_native: false,
                    notes: vec![
                        "Registered in ~/.claude/history.jsonl & sessions-index.json".into(),
                    ],
                });
            }
            AgentKind::Codex => {
                let (new_id, path) =
                    codex::write_session(homes, session, &target_cwd, &display_title, handoff_opt)?;
                outcomes.push(ImportedSessionOutcome {
                    agent: to,
                    session_id: new_id.clone(),
                    display_title,
                    primary_path: path,
                    resume_command: Some(format!("codex resume {new_id}")),
                    restored_native: false,
                    notes: vec![
                        "Registered for Codex Desktop (state_5.sqlite + session_index.jsonl)"
                            .into(),
                    ],
                });
            }
            AgentKind::Antigravity => {
                let restored_native = antigravity::restore_native_antigravity_session(
                    homes,
                    &session.session_id,
                    target_project_dir,
                    &display_title,
                    &bundle.native_files,
                    force,
                )?;
                let files = if include_handoff || !restored_native {
                    antigravity::write_context_into_project(
                        target_project_dir,
                        session,
                        &bundle.handoff,
                    )?
                } else {
                    Vec::new()
                };
                let notes = if restored_native {
                    vec![
                        format!(
                            "Restored native Antigravity session `{}` into {}",
                            session.session_id,
                            homes.antigravity_dir.display()
                        ),
                        format!(
                            "Open `{}` in Antigravity: the chat will appear in your sidebar.",
                            target_project_dir.display()
                        ),
                    ]
                } else {
                    vec![
                        format!(
                            "Imported {} file(s) under .agents/rules/ & .agents/context/",
                            files.len()
                        ),
                        format!(
                            "Open `{}` in Antigravity and start a new chat: `.agents/rules/imported-handoff.md` auto-loads summary + recent turns.",
                            target_project_dir.display()
                        ),
                    ]
                };
                outcomes.push(ImportedSessionOutcome {
                    agent: to,
                    session_id: session.session_id.clone(),
                    display_title,
                    primary_path: if files.is_empty() {
                        homes.antigravity_dir.join("conversations")
                    } else {
                        target_project_dir
                            .join(".agents")
                            .join("rules")
                            .join("imported-handoff.md")
                    },
                    resume_command: None,
                    restored_native,
                    notes,
                });
            }
        }
    }

    Ok(ImportReport {
        git_warning,
        written_configs,
        sessions: outcomes,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn push_session_to_git(
    homes: &AgentHomes,
    from: AgentKind,
    repo_dir: &Path,
    name: &str,
    session_id: Option<&str>,
    project_dir: &Path,
    compact: bool,
    password: Option<&str>,
) -> Result<(PathBuf, usize, bool)> {
    let mut b = create_bundle_from_local(homes, from, session_id, project_dir, compact, true)?;
    drop_unprotected_native_files(&mut b, true, password);
    let tmp = tempfile::NamedTempFile::new()?;
    write_bundle_file_encrypted(&b, tmp.path(), password)?;
    let committed = push_bundle_to_git(tmp.path(), repo_dir, name)?;
    let encrypted = password.is_some_and(|p| !p.is_empty());
    Ok((committed, b.manifest.redacted_secrets_count, encrypted))
}

#[allow(clippy::too_many_arguments)]
pub fn pull_session_from_git(
    homes: &AgentHomes,
    to: AgentKind,
    repo_dir: &Path,
    name: &str,
    project_dir: &Path,
    title_override: Option<&str>,
    force: bool,
    password: Option<&str>,
) -> Result<ImportReport> {
    let bundle_path = pull_bundle_from_git(repo_dir, name)?;
    let mut b = read_bundle_file_with_password(&bundle_path, password)?;
    import_bundle_into_target(homes, &mut b, to, project_dir, title_override, force, true)
}
