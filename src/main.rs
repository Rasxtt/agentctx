use agentctx::adapters::AgentHomes;
use agentctx::crypto::is_encrypted_file;
use agentctx::ir::AgentKind;
use agentctx::service::{
    collect_sessions, create_bundle_from_local, export_bundle_to_path, import_bundle_into_target,
    inspect_bundle_path, latest_session_id, push_session_to_git, resolve_project_dir,
    resolve_source_dir, ImportReport,
};
use agentctx::sync::pull_bundle_from_git;
use agentctx::ui::run_gui;
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "agentctx",
    version,
    about = "Universal CLI & GUI to export, convert, encrypt, and sync AI coding agent context across Antigravity, Claude Code, and Codex"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Launch the native desktop GUI (`agentctx-gui`)
    Ui,
    /// List discoverable sessions across Antigravity, Claude Code, and Codex
    List {
        #[arg(long, value_enum)]
        from: Option<AgentKind>,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Export project config + session into a portable (optionally encrypted) .ctx.tar.gz bundle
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
        /// Encrypt the output bundle with XChaCha20-Poly1305 + Argon2id
        #[arg(long)]
        encrypt: bool,
        /// Password for E2E encryption. Setting AGENTCTX_PASSWORD also encrypts
        #[arg(long)]
        password: Option<String>,
    },
    /// Inspect the contents and git state of a .ctx.tar.gz bundle
    Inspect {
        bundle: PathBuf,
        /// Password if the bundle is encrypted (or set AGENTCTX_PASSWORD)
        #[arg(long)]
        password: Option<String>,
    },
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
        /// Password if the bundle is encrypted (or set AGENTCTX_PASSWORD)
        #[arg(long)]
        password: Option<String>,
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
        /// Encrypt the pushed bundle with XChaCha20-Poly1305 + Argon2id
        #[arg(long)]
        encrypt: bool,
        /// Password for E2E encryption. Setting AGENTCTX_PASSWORD also encrypts
        #[arg(long)]
        password: Option<String>,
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
        /// Password if the bundle is encrypted (or set AGENTCTX_PASSWORD)
        #[arg(long)]
        password: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    if matches!(cli.command, Commands::Ui) {
        return run_gui();
    }

    let homes = AgentHomes::from_system()?;
    let cwd = std::env::current_dir()?;

    match cli.command {
        Commands::Ui => unreachable!(),
        Commands::List { from, project } => {
            let sessions = collect_sessions(&homes, from, project.as_deref())?;
            if sessions.is_empty() {
                println!("No sessions found.");
                return Ok(());
            }
            let mut table = format!(
                "{:<13} {:<38} {:<6} {:<20} TITLE\n",
                "AGENT", "SESSION_ID", "TURNS", "UPDATED"
            );
            for s in sessions {
                let ts = s
                    .updated_at
                    .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| "-".into());
                table.push_str(&format!(
                    "{:<13} {:<38} {:<6} {:<20} {}\n",
                    s.agent.to_string(),
                    s.session_id,
                    s.turn_count,
                    ts,
                    s.title
                ));
            }
            // Readers such as `head` may close the pipe early; that is not an error.
            match std::io::stdout().write_all(table.as_bytes()) {
                Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => return Err(e.into()),
                _ => {}
            }
        }
        Commands::Export {
            from,
            session,
            project,
            out,
            compact,
            no_redact,
            encrypt,
            password,
        } => {
            let proj = resolve_source_dir(project, &cwd)?;
            let pass = resolve_encrypt_password(encrypt, password)?;
            let bundle = export_bundle_to_path(
                &homes,
                from,
                session.as_deref(),
                &proj,
                &out,
                compact,
                !no_redact,
                pass.as_deref(),
            )?;
            let enc_label = if pass.is_some() {
                "E2E encrypted"
            } else {
                "plain"
            };
            println!(
                "Exported bundle `{}` [{enc_label}] ({} session(s), {} secret(s) redacted) -> {}",
                bundle.manifest.bundle_id,
                bundle.sessions.len(),
                bundle.manifest.redacted_secrets_count,
                out.display()
            );
            if !no_redact {
                print_native_notice(from, pass.is_some());
            }
        }
        Commands::Inspect { bundle, password } => {
            let pass = resolve_decrypt_password_for_file(&bundle, password)?;
            let rep = inspect_bundle_path(&bundle, pass.as_deref())?;
            let b = rep.bundle;
            println!("Bundle ID:      {}", b.manifest.bundle_id);
            println!(
                "Encrypted:      {}",
                if rep.encrypted { "Yes (E2E)" } else { "No" }
            );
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
            password,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let pass = resolve_decrypt_password_for_file(&bundle, password)?;
            let mut rep = inspect_bundle_path(&bundle, pass.as_deref())?;
            let report = import_bundle_into_target(
                &homes,
                &mut rep.bundle,
                to,
                &proj,
                title.as_deref(),
                force,
                !no_handoff,
            )?;
            print_import_report(&report);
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
            // `--project` is the destination. Without --session, look there and then in this folder.
            let session = match session {
                Some(id) => Some(id),
                None => match latest_session_id(&homes, from, &proj)? {
                    Some(id) => Some(id),
                    None => latest_session_id(&homes, from, &cwd)?,
                },
            };
            let mut b =
                create_bundle_from_local(&homes, from, session.as_deref(), &proj, compact, true)?;
            let report = import_bundle_into_target(
                &homes,
                &mut b,
                to,
                &proj,
                title.as_deref(),
                force,
                true,
            )?;
            print_import_report(&report);
        }
        Commands::Push {
            from,
            repo,
            name,
            session,
            project,
            compact,
            encrypt,
            password,
        } => {
            let proj = resolve_source_dir(project, &cwd)?;
            let pass = resolve_encrypt_password(encrypt, password)?;
            let (committed, redacted, encrypted) = push_session_to_git(
                &homes,
                from,
                &repo,
                &name,
                session.as_deref(),
                &proj,
                compact,
                pass.as_deref(),
            )?;
            let enc_label = if encrypted { "E2E encrypted" } else { "plain" };
            println!(
                "Pushed bundle `{name}` [{enc_label}] ({redacted} secret(s) redacted) -> {}",
                committed.display()
            );
            print_native_notice(from, encrypted);
        }
        Commands::Pull {
            to,
            repo,
            name,
            project,
            title,
            force,
            password,
        } => {
            let proj = resolve_project_dir(project, &cwd)?;
            let bundle = pull_bundle_from_git(&repo, &name)?;
            let pass = resolve_decrypt_password_for_file(&bundle, password)?;
            let mut rep = inspect_bundle_path(&bundle, pass.as_deref())?;
            let report = import_bundle_into_target(
                &homes,
                &mut rep.bundle,
                to,
                &proj,
                title.as_deref(),
                force,
                true,
            )?;
            print_import_report(&report);
        }
    }

    Ok(())
}

fn env_password() -> Option<String> {
    std::env::var("AGENTCTX_PASSWORD")
        .ok()
        .filter(|s| !s.is_empty())
}

fn resolve_encrypt_password(encrypt: bool, password: Option<String>) -> Result<Option<String>> {
    if let Some(p) = password.filter(|s| !s.is_empty()) {
        return Ok(Some(p));
    }
    if let Some(p) = env_password() {
        return Ok(Some(p));
    }
    if encrypt {
        let entered = rpassword::prompt_password("Encryption password: ")?;
        if entered.is_empty() {
            anyhow::bail!("Encryption password cannot be empty");
        }
        let confirm = rpassword::prompt_password("Confirm password: ")?;
        if entered != confirm {
            anyhow::bail!("Passwords do not match");
        }
        return Ok(Some(entered));
    }
    Ok(None)
}

fn resolve_decrypt_password_for_file(
    bundle_path: &Path,
    password: Option<String>,
) -> Result<Option<String>> {
    if let Some(p) = password.filter(|s| !s.is_empty()) {
        return Ok(Some(p));
    }
    if let Some(p) = env_password() {
        return Ok(Some(p));
    }
    if is_encrypted_file(bundle_path)? {
        let entered = rpassword::prompt_password("Bundle password: ")?;
        return Ok(Some(entered));
    }
    Ok(None)
}

fn print_native_notice(from: AgentKind, encrypted: bool) {
    if from != AgentKind::Antigravity {
        return;
    }
    if encrypted {
        eprintln!("Note: Antigravity's original files are included unredacted inside the encrypted bundle.");
    } else {
        eprintln!("Note: Antigravity's original files were left out because they cannot be redacted. Use --encrypt to include them and restore the native session elsewhere.");
    }
}

fn print_import_report(report: &ImportReport) {
    if let Some(warn) = &report.git_warning {
        eprintln!("Warning: {warn}");
    }
    if !report.written_configs.is_empty() {
        println!(
            "Imported project config: {}",
            report.written_configs.join(", ")
        );
    }
    for s in &report.sessions {
        println!(
            "Imported session `{}` -> {}",
            s.display_title,
            s.primary_path.display()
        );
        for note in &s.notes {
            println!("  {note}");
        }
        if let Some(cmd) = &s.resume_command {
            println!("Resume with:\n  {cmd}");
        }
    }
}
