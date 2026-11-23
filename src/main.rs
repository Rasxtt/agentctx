use agentctx::adapters::project_config::{read_project_config, write_project_config};
use agentctx::adapters::{antigravity, claude, codex, format_target_title, AgentHomes};
use agentctx::bundle::{
    build_bundle, read_bundle_file, remap_bundle_paths, write_bundle_file, ContextBundle,
};
use agentctx::git::inspect_git_state;
use agentctx::ir::{AgentKind, Manifest, SessionInfo, UniversalSession};
use agentctx::sync::{pull_bundle_from_git, push_bundle_to_git};
use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Parser)]
#[command(
    name = "agentctx",
    version,
    about = "Universal CLI to export, convert, and sync AI coding agent context across Antigravity, Claude Code, and Codex"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List discoverable sessions across Antigravity, Claude Code, and Codex
    List {
        #[arg(long, value_enum)]
        from: Option<AgentKind>,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Export project config + session into a portable .ctx.tar.gz bundle
    Export {
        #[arg(long, value_enum)]
        from: AgentKind,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long, short)]
        out: PathBuf,
        #[arg(long)]
        compact: bool,
        #[arg(long)]
        no_redact: bool,
    },
    /// Inspect the contents and git state of a .ctx.tar.gz bundle
    Inspect { bundle: PathBuf },
    /// Import a .ctx.tar.gz bundle into Claude Code, Codex, or Antigravity
    Import {
        bundle: PathBuf,
        #[arg(long, value_enum)]
        to: AgentKind,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        no_handoff: bool,
    },
    /// Migrate directly between two agents on this machine in one step
    Migrate {
        #[arg(long, value_enum)]
        from: AgentKind,
        #[arg(long, value_enum)]
        to: AgentKind,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        compact: bool,
        #[arg(long)]
        force: bool,
    },
    /// Export and commit/push a bundle into a Git sync repository
    Push {
        #[arg(long, value_enum)]
        from: AgentKind,
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        compact: bool,
    },
    /// Pull a bundle from a Git sync repository and import it locally
    Pull {
        #[arg(long, value_enum)]
        to: AgentKind,
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        force: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let homes = AgentHomes::from_system()?;
    let cwd = std::env::current_dir()?;

    match cli.command {
        Commands::List { from, project } => {
            let sessions = collect_sessions(&homes, from, project.as_deref())?;
            if sessions.is_empty() {
                println!("No sessions found.");
                return Ok(());
            }
            println!(
                "{:<13} {:<38} {:<6} {:<20} TITLE",
                "AGENT", "SESSION_ID", "TURNS", "UPDATED"
            );
            for s in sessions {
                let ts = s
                    .updated_at
                    .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| "-".into());
                println!(
                    "{:<13} {:<38} {:<6} {:<20} {}",
                    s.agent.to_string(),
                    s.session_id,
                    s.turn_count,
                    ts,
                    s.title
                );
            }
        }
        Commands::Export {
            from,
            session,
            project,
            out,
            compact,
            no_redact,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let bundle = create_bundle_from_local(
                &homes,
                from,
                session.as_deref(),
                &proj,
                compact,
                !no_redact,
            )?;
            write_bundle_file(&bundle, &out)?;
            println!(
                "Exported bundle `{}` ({} session(s), {} secret(s) redacted) -> {}",
                bundle.manifest.bundle_id,
                bundle.sessions.len(),
                bundle.manifest.redacted_secrets_count,
                out.display()
            );
        }
        Commands::Inspect { bundle } => {
            let b = read_bundle_file(&bundle)?;
            println!("Bundle ID:      {}", b.manifest.bundle_id);
            println!("Source Agent:   {}", b.manifest.source_agent);
            println!("Source OS:      {}", b.manifest.source_os);
            println!("Source Path:    {}", b.manifest.source_project_path);
            println!("Created At:     {}", b.manifest.created_at);
            println!("Redacted Items: {}", b.manifest.redacted_secrets_count);
            if let Some(git) = &b.manifest.git {
                println!(
                    "Git State:      branch={} commit={} dirty={}",
                    git.branch.as_deref().unwrap_or("-"),
                    git.commit_sha.as_deref().unwrap_or("-"),
                    git.dirty
                );
            }
            println!(
                "Project Config: {} rule(s), {} skill(s), {} MCP(s)",
                b.config.rules.len(),
                b.config.skills.len(),
                b.config.mcp_servers.len()
            );
            if !b.native_files.is_empty() {
                println!("Native State:   {} file(s) included", b.native_files.len());
            }
            for s in &b.sessions {
                println!(
                    "  - Session `{}` ({} turns, {} artifacts): {}",
                    s.session_id,
                    s.turns.len(),
                    s.artifacts.len(),
                    s.title.as_deref().unwrap_or("-")
                );
            }
        }
        Commands::Import {
            bundle,
            to,
            project,
            title,
            force,
            no_handoff,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let mut b = read_bundle_file(&bundle)?;
            import_bundle_into_target(
                &homes,
                &mut b,
                to,
                &proj,
                title.as_deref(),
                force,
                !no_handoff,
            )?;
        }
        Commands::Migrate {
            from,
            to,
            session,
            project,
            title,
            compact,
            force,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let mut b =
                create_bundle_from_local(&homes, from, session.as_deref(), &proj, compact, true)?;
            import_bundle_into_target(&homes, &mut b, to, &proj, title.as_deref(), force, true)?;
        }
        Commands::Push {
            from,
            repo,
            name,
            session,
            project,
            compact,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let b =
                create_bundle_from_local(&homes, from, session.as_deref(), &proj, compact, true)?;
            let tmp = tempfile::NamedTempFile::new()?;
            write_bundle_file(&b, tmp.path())?;
            let committed = push_bundle_to_git(tmp.path(), &repo, &name)?;
            println!(
                "Pushed bundle `{name}` ({} secret(s) redacted) -> {}",
                b.manifest.redacted_secrets_count,
                committed.display()
            );
        }
        Commands::Pull {
            to,
            repo,
            name,
            project,
            title,
            force,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let bundle_path = pull_bundle_from_git(&repo, &name)?;
            let mut b = read_bundle_file(&bundle_path)?;
            import_bundle_into_target(&homes, &mut b, to, &proj, title.as_deref(), force, true)?;
        }
    }

    Ok(())
}

fn resolve_project_dir(project: Option<PathBuf>, cwd: &Path) -> Result<PathBuf> {
    let dir = project.unwrap_or_else(|| cwd.to_path_buf());
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }
    let canon = std::fs::canonicalize(&dir).unwrap_or(dir);
    let raw = canon.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        Ok(PathBuf::from(stripped))
    } else {
        Ok(canon)
    }
}

fn collect_sessions(
    homes: &AgentHomes,
    from: Option<AgentKind>,
    project: Option<&Path>,
) -> Result<Vec<SessionInfo>> {
    let mut all = Vec::new();
    match from {
        Some(AgentKind::Antigravity) => all.extend(antigravity::list_sessions(homes)?),
        Some(AgentKind::ClaudeCode) => all.extend(claude::list_sessions(homes, project)?),
        Some(AgentKind::Codex) => all.extend(codex::list_sessions(homes, project)?),
        None => {
            all.extend(antigravity::list_sessions(homes)?);
            all.extend(claude::list_sessions(homes, project)?);
            all.extend(codex::list_sessions(homes, project)?);
        }
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    Ok(all)
}

fn create_bundle_from_local(
    homes: &AgentHomes,
    from: AgentKind,
    session_id: Option<&str>,
    project_dir: &Path,
    compact: bool,
    redact: bool,
) -> Result<ContextBundle> {
    let chosen_id = match session_id {
        Some(id) => id.to_string(),
        None => {
            let list = collect_sessions(homes, Some(from), Some(project_dir))?;
            let fallback = if list.is_empty() {
                collect_sessions(homes, Some(from), None)?
            } else {
                list
            };
            fallback
                .first()
                .map(|s| s.session_id.clone())
                .with_context(|| format!("No sessions found for {from}"))?
        }
    };

    let proj_str = project_dir.to_string_lossy().to_string();
    let session: UniversalSession = match from {
        AgentKind::Antigravity => antigravity::read_session(homes, &chosen_id, compact, &proj_str)?,
        AgentKind::ClaudeCode => claude::read_session(homes, &chosen_id, compact)?,
        AgentKind::Codex => codex::read_session(homes, &chosen_id, compact)?,
    };

    let config = read_project_config(project_dir, from)?;
    let git = inspect_git_state(project_dir);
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

fn import_bundle_into_target(
    homes: &AgentHomes,
    bundle: &mut ContextBundle,
    to: AgentKind,
    target_project_dir: &Path,
    title_override: Option<&str>,
    force: bool,
    include_handoff: bool,
) -> Result<()> {
    let target_cwd = target_project_dir.to_string_lossy().to_string();
    remap_bundle_paths(bundle, &target_cwd);

    // Warn if target git state differs from exported bundle git state.
    if let (Some(src_git), Some(dst_git)) =
        (&bundle.manifest.git, inspect_git_state(target_project_dir))
    {
        if src_git.branch != dst_git.branch || src_git.commit_sha != dst_git.commit_sha {
            eprintln!(
                "Warning: Git mismatch! Bundle exported at branch `{}` ({}) vs current `{}` ({}).",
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
            );
        }
    }

    let written_cfg = write_project_config(target_project_dir, to, &bundle.config, force)?;
    if !written_cfg.is_empty() {
        println!("Imported project config: {}", written_cfg.join(", "));
    }

    let handoff_opt = if include_handoff {
        Some(bundle.handoff.as_str())
    } else {
        None
    };

    let dst_branch = inspect_git_state(target_project_dir).and_then(|g| g.branch);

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
                println!("Imported session `{display_title}` -> {}", path.display());
                println!("Resume with:\n  claude --resume {new_id}");
            }
            AgentKind::Codex => {
                let (new_id, path) =
                    codex::write_session(homes, session, &target_cwd, &display_title, handoff_opt)?;
                println!("Imported session `{display_title}` -> {}", path.display());
                println!("Resume with:\n  codex resume {new_id}");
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
                let files = antigravity::write_context_into_project(
                    target_project_dir,
                    session,
                    &bundle.handoff,
                )?;
                if restored_native {
                    println!(
                        "Restored native Antigravity session `{}` (`{display_title}`) into {}",
                        session.session_id,
                        homes.antigravity_dir.display()
                    );
                    println!(
                        "Open Antigravity and open `{}`: the chat will appear in your sidebar.",
                        target_project_dir.display()
                    );
                } else {
                    println!(
                        "Imported Antigravity context `{display_title}` ({} file(s)) under .agents/rules/ & .agents/context/",
                        files.len()
                    );
                    println!(
                        "Open `{}` in Antigravity and start a new chat: `.agents/rules/imported-handoff.md` auto-loads the summary and recent turns.",
                        target_project_dir.display()
                    );
                }
            }
        }
    }

    Ok(())
}
