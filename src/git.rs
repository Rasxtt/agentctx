use crate::ir::GitState;
use std::path::Path;
use std::process::Command;

/// Captures git repository metadata for the given directory if it is inside a git repo.
pub fn inspect_git_state(project_dir: &Path) -> Option<GitState> {
    let is_repo = Command::new("git")
        .arg("-C")
        .arg(project_dir)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .ok()
        .is_some_and(|o| o.status.success());

    if !is_repo {
        return None;
    }

    let branch = run_git_trim(project_dir, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let commit_sha = run_git_trim(project_dir, &["rev-parse", "HEAD"]);
    let remote = run_git_trim(project_dir, &["config", "--get", "remote.origin.url"]);
    let dirty = Command::new("git")
        .arg("-C")
        .arg(project_dir)
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .is_some_and(|o| o.status.success() && !o.stdout.is_empty());

    Some(GitState {
        remote,
        branch,
        commit_sha,
        dirty,
    })
}

fn run_git_trim(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}
