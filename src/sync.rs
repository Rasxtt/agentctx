use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Copies a `.ctx.tar.gz` bundle into a Git repository (under `bundles/<name>`), commits, and pushes if remote exists.
pub fn push_bundle_to_git(
    bundle_file: &Path,
    repo_dir: &Path,
    bundle_name: &str,
) -> Result<PathBuf> {
    let safe_name = sanitize_name(bundle_name)?;
    ensure_git_repo(repo_dir)?;
    let has_remote = has_origin_remote(repo_dir);
    if has_remote {
        // Start from what other computers pushed, so our push is not rejected.
        sync_with_remote(repo_dir)?;
    }
    let bundles_dir = repo_dir.join("bundles");
    fs::create_dir_all(&bundles_dir)?;

    let dest = bundles_dir.join(format!("{safe_name}.ctx.tar.gz"));
    fs::copy(bundle_file, &dest)
        .with_context(|| format!("Failed copying bundle to {}", dest.display()))?;

    // Touch only the bundle: the folder may hold unrelated files.
    let rel = format!("bundles/{safe_name}.ctx.tar.gz");
    run_git(repo_dir, &["add", "--force", "--", &rel])?;
    if !git_ok(repo_dir, &["diff", "--cached", "--quiet", "--", &rel]) {
        let msg = format!("agentctx: update bundle {safe_name}");
        run_git(repo_dir, &["commit", "-m", &msg, "--", &rel])?;
    }

    if has_remote {
        if git_ok(
            repo_dir,
            &["rev-parse", "--verify", "--quiet", "@{upstream}"],
        ) {
            run_git(repo_dir, &["push"])?;
        } else {
            run_git(repo_dir, &["push", "--set-upstream", "origin", "HEAD"])?;
        }
    }

    Ok(dest)
}

/// Pulls updates from a Git repository (if remote exists) and returns the path to the requested bundle.
pub fn pull_bundle_from_git(repo_dir: &Path, bundle_name: &str) -> Result<PathBuf> {
    if !repo_dir.join(".git").exists() {
        anyhow::bail!("Not a git repository: {}", repo_dir.display());
    }
    if has_origin_remote(repo_dir) {
        sync_with_remote(repo_dir)?;
    }
    let safe_name = sanitize_name(bundle_name)?;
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

/// Brings in commits from `origin`, replaying local ones on top.
fn sync_with_remote(repo_dir: &Path) -> Result<()> {
    run_git(repo_dir, &["fetch", "origin"])?;

    if !git_ok(repo_dir, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        // New local repository: adopt the remote's default branch if it has one.
        let refs = git_text(repo_dir, &["ls-remote", "--symref", "origin", "HEAD"])?;
        let branch = refs.lines().find_map(|l| {
            l.strip_prefix("ref: refs/heads/")?
                .split_whitespace()
                .next()
        });
        if let Some(branch) = branch {
            let remote = format!("origin/{branch}");
            run_git(repo_dir, &["checkout", "-B", branch, "--track", &remote])?;
        }
        return Ok(());
    }

    let upstream = if git_ok(
        repo_dir,
        &["rev-parse", "--verify", "--quiet", "@{upstream}"],
    ) {
        "@{upstream}".to_string()
    } else {
        let branch = git_text(repo_dir, &["symbolic-ref", "--short", "HEAD"])?;
        format!("refs/remotes/origin/{}", branch.trim())
    };
    if !git_ok(repo_dir, &["rev-parse", "--verify", "--quiet", &upstream])
        || git_ok(
            repo_dir,
            &["merge-base", "--is-ancestor", &upstream, "HEAD"],
        )
    {
        return Ok(());
    }
    if let Err(err) = run_git(repo_dir, &["rebase", "--autostash", &upstream]) {
        let _ = run_git(repo_dir, &["rebase", "--abort"]);
        return Err(err.context(format!(
            "The same bundle changed here and on the remote. Resolve it in {} and try again",
            repo_dir.display()
        )));
    }
    Ok(())
}

fn has_origin_remote(repo_dir: &Path) -> bool {
    git_ok(repo_dir, &["remote", "get-url", "origin"])
}

fn git_ok(repo_dir: &Path, args: &[&str]) -> bool {
    git_output(repo_dir, args).is_ok_and(|o| o.status.success())
}

fn git_output(repo_dir: &Path, args: &[&str]) -> std::io::Result<Output> {
    Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(args)
        .output()
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<()> {
    git_text(repo_dir, args).map(|_| ())
}

fn git_text(repo_dir: &Path, args: &[&str]) -> Result<String> {
    let out = git_output(repo_dir, args).context("Could not run git. Is it installed?")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("git {} failed: {}", args.join(" "), err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn sanitize_name(name: &str) -> Result<String> {
    let trimmed = name
        .trim()
        .trim_end_matches(".ctx.tar.gz")
        .trim_end_matches(".tar.gz");
    if trimmed.is_empty() {
        anyhow::bail!("Bundle name cannot be empty");
    }
    Ok(trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect())
}
