use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Copies a `.ctx.tar.gz` bundle into a Git repository (under `bundles/<name>`), commits, and pushes if remote exists.
pub fn push_bundle_to_git(
    bundle_file: &Path,
    repo_dir: &Path,
    bundle_name: &str,
) -> Result<PathBuf> {
    ensure_git_repo(repo_dir)?;
    let bundles_dir = repo_dir.join("bundles");
    fs::create_dir_all(&bundles_dir)?;

    let safe_name = sanitize_name(bundle_name);
    let dest = bundles_dir.join(format!("{safe_name}.ctx.tar.gz"));
    fs::copy(bundle_file, &dest)
        .with_context(|| format!("Failed copying bundle to {}", dest.display()))?;

    run_git(repo_dir, &["add", "."])?;
    let status = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["diff", "--cached", "--quiet"])
        .status()?;

    if !status.success() {
        let msg = format!("agentctx: update bundle {safe_name}");
        run_git(repo_dir, &["commit", "-m", &msg])?;
    }

    if has_origin_remote(repo_dir) {
        run_git(repo_dir, &["push"])?;
    }

    Ok(dest)
}

/// Pulls updates from a Git repository (if remote exists) and returns the path to the requested bundle.
pub fn pull_bundle_from_git(repo_dir: &Path, bundle_name: &str) -> Result<PathBuf> {
    if !repo_dir.join(".git").exists() {
        anyhow::bail!("Not a git repository: {}", repo_dir.display());
    }
    if has_origin_remote(repo_dir) {
        run_git(repo_dir, &["pull", "--ff-only"])?;
    }
    let safe_name = sanitize_name(bundle_name);
    let target = repo_dir
        .join("bundles")
        .join(format!("{safe_name}.ctx.tar.gz"));
    if !target.is_file() {
        anyhow::bail!("Bundle `{safe_name}` not found at {}", target.display());
    }
    Ok(target)
}

fn ensure_git_repo(repo_dir: &Path) -> Result<()> {
    if !repo_dir.exists() {
        fs::create_dir_all(repo_dir)?;
    }
    if !repo_dir.join(".git").exists() {
        run_git(repo_dir, &["init"])?;
    }
    Ok(())
}

fn has_origin_remote(repo_dir: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["remote", "get-url", "origin"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<()> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(args)
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("git {} failed: {}", args.join(" "), err.trim());
    }
    Ok(())
}

fn sanitize_name(name: &str) -> String {
    let trimmed = name
        .trim()
        .trim_end_matches(".ctx.tar.gz")
        .trim_end_matches(".tar.gz");
    trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}
