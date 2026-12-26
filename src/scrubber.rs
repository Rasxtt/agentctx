use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

struct SecretRule {
    label: &'static str,
    regex: Regex,
}

/// Rules run in order. Named groups `pre` and `post` are kept; everything else in the match is hidden.
fn rules() -> &'static [SecretRule] {
    static RULES: OnceLock<Vec<SecretRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        [
            ("PRIVATE_KEY", r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----"),
            ("ANTHROPIC_KEY", r"\bsk-ant-[A-Za-z0-9_-]{20,}"),
            ("OPENAI_KEY", r"\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}"),
            ("STRIPE_KEY", r"\b(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}|\bwhsec_[A-Za-z0-9+/=]{20,}"),
            ("GOOGLE_API_KEY", r"\bAIza[0-9A-Za-z_-]{35}"),
            ("GITHUB_TOKEN", r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}|\bgithub_pat_[A-Za-z0-9_]{20,}"),
            ("GITLAB_TOKEN", r"\bglpat-[A-Za-z0-9_-]{20,}"),
            ("SLACK_TOKEN", r"\bxox[abeoprs]-[A-Za-z0-9-]{10,}"),
            ("NPM_TOKEN", r"\bnpm_[A-Za-z0-9]{36}"),
            ("AWS_ACCESS_KEY", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}"),
            ("AWS_SECRET_KEY", r#"(?i)(?P<pre>aws_?secret_?access_?key["']?\s*[:=]\s*["']?)[A-Za-z0-9/+=]{40}"#),
            ("JWT", r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{8,}"),
            ("BEARER_TOKEN", r"(?i)\bBearer\s+[A-Za-z0-9._-]{20,}"),
            // scheme://user:password@host
            ("URL_PASSWORD", r#"(?i)(?P<pre>\b[a-z][a-z0-9+.-]*://[^\s/:@"'<>]*:)[^\s/@"'<>\[\]${}]+(?P<post>@)"#),
            // ?api_key=value
            ("URL_SECRET", r#"(?i)(?P<pre>[?&](?:[a-z0-9_-]*(?:key|token|secret|password)|k|sig|signature)=)[^&\s"'\\#<>\[\]${}]+"#),
            // DB_PASSWORD=value, as in .env files and shell exports
            ("ENV_SECRET", r#"(?P<pre>\b(?:[A-Z0-9_]*_)?(?:PASSWORD|PASSWD|SECRET|TOKEN|API_?KEY|SECRET_KEY|PRIVATE_KEY)=["']?)[^\s"'\\$<>\[\]{}&(),;]{6,}"#),
            // "password": "value"
            ("PASSWORD", r#"(?i)(?P<pre>\b(?:password|passwd|contraseña|client_?secret|api_?key|(?:access|auth)_?token)\\?["']?\s*[:=]\s*\\?["'])[^\s"'\\$<>\[\]{}]{8,}"#),
        ]
        .into_iter()
        .map(|(label, pattern)| SecretRule {
            label,
            regex: Regex::new(pattern).unwrap(),
        })
        .collect()
    })
}

/// Redacts common API keys, tokens, passwords, and private keys from text.
pub fn redact_secrets(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut total = 0usize;

    for rule in rules() {
        let mut count = 0usize;
        let replaced = rule.regex.replace_all(&current, |caps: &regex::Captures| {
            count += 1;
            let group = |name| caps.name(name).map_or("", |m| m.as_str());
            format!("{}[REDACTED:{}]{}", group("pre"), rule.label, group("post"))
        });
        if count > 0 {
            total += count;
            current = replaced.into_owned();
        }
    }

    (current, total)
}

/// Redacts secrets in place and returns how many were hidden.
pub fn redact_in_place(text: &mut String) -> usize {
    let (clean, count) = redact_secrets(text);
    if count > 0 {
        *text = clean;
    }
    count
}

/// Redacts command-line arguments, including values that only the flag name marks as secret
/// (`--token VALUE`, `--api-key=VALUE`).
pub fn redact_args(args: &mut [String]) -> usize {
    const HIDDEN: &str = "[REDACTED:ARGUMENT]";
    let mut count = 0;
    let mut value_is_secret = false;
    for arg in args {
        let flag = arg.split('=').next().unwrap_or("").to_lowercase();
        let secret_flag = flag.starts_with('-')
            && ["key", "token", "secret", "password"]
                .iter()
                .any(|word| flag.ends_with(word));
        if value_is_secret && !arg.starts_with('-') {
            *arg = HIDDEN.to_string();
            count += 1;
            value_is_secret = false;
        } else if secret_flag && arg.contains('=') {
            *arg = format!("{}={HIDDEN}", &arg[..arg.find('=').unwrap_or(0)]);
            count += 1;
            value_is_secret = false;
        } else {
            count += redact_in_place(arg);
            value_is_secret = secret_flag;
        }
    }
    count
}

/// Removes `user:token@` from an HTTP(S) Git remote.
pub fn strip_url_credentials(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.starts_with("http") {
            let host_end = rest.find('/').unwrap_or(rest.len());
            if let Some(at) = rest[..host_end].rfind('@') {
                return format!("{scheme}://{}", &rest[at + 1..]);
            }
        }
    }
    url.to_string()
}

/// Replaces source project path references (both `/` and `\` variants) with the target project path,
/// normalizing separators in the immediately following relative suffix to match `to_root`.
pub fn remap_path_text(text: &str, from_root: &str, to_root: &str) -> String {
    remap_paths_text(text, &[from_root], to_root)
}

/// Like [`remap_path_text`] for several source roots. The text is read once, so a target path that
/// contains a source path is never remapped again.
pub fn remap_paths_text(text: &str, from_roots: &[&str], to_root: &str) -> String {
    if to_root.is_empty() {
        return text.to_string();
    }
    let mut prefixes: Vec<String> = Vec::new();
    for root in from_roots {
        let fwd = root.trim_end_matches(['/', '\\']).replace('\\', "/");
        if fwd.is_empty() {
            continue;
        }
        prefixes.push(fwd.replace('/', "\\"));
        prefixes.push(fwd);
    }
    // Longest first, so a nested root wins over its parent.
    prefixes.sort_by_key(|p| std::cmp::Reverse(p.len()));
    prefixes.dedup();

    let target_sep = if to_root.contains('\\') && !to_root.contains('/') {
        '\\'
    } else {
        '/'
    };
    let to_clean = to_root.trim_end_matches(['/', '\\']);

    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some((start, len)) = find_next_root(text, pos, &prefixes) {
        out.push_str(&text[pos..start]);
        out.push_str(to_clean);
        pos = start + len;
        for ch in text[pos..].chars() {
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '"' | '\'' | '`' | ')' | ']' | '}' | ',' | ';' | ':' | '<' | '>' | '|'
                )
            {
                break;
            }
            out.push(if matches!(ch, '/' | '\\') {
                target_sep
            } else {
                ch
            });
            pos += ch.len_utf8();
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// Finds the earliest whole-path occurrence of any prefix at or after `from`.
fn find_next_root(text: &str, from: usize, prefixes: &[String]) -> Option<(usize, usize)> {
    prefixes
        .iter()
        .filter_map(|prefix| {
            text[from..]
                .match_indices(prefix.as_str())
                .map(|(idx, _)| from + idx)
                .find(|&start| is_whole_path(text, start, start + prefix.len()))
                .map(|start| (start, prefix.len()))
        })
        .min_by_key(|&(start, len)| (start, std::cmp::Reverse(len)))
}

/// `/a/app` must not match inside `/a/app-old`, `/a/application` or `/mnt/a/app`.
fn is_whole_path(text: &str, start: usize, end: usize) -> bool {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    let before_ok = !text[..start]
        .chars()
        .next_back()
        .is_some_and(|c| is_name(c) || c == '.');
    let mut after = text[end..].chars();
    let after_ok = match after.next() {
        // A dot ends a sentence, or starts a suffix such as `app.old`.
        Some('.') => !after.next().is_some_and(is_name),
        Some(c) => !is_name(c),
        None => true,
    };
    before_ok && after_ok
}

/// Encodes an absolute working directory path into Claude Code's project directory slug.
pub fn encode_claude_project_slug(path: &str) -> String {
    path.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect()
}

/// Normalizes a path string for case-insensitive / separator-insensitive comparison on Windows.
pub fn normalize_for_compare(path: &str) -> String {
    let unified = path.replace('\\', "/").trim_end_matches('/').to_string();
    if cfg!(windows) {
        unified.to_lowercase()
    } else {
        unified
    }
}

/// Whether a session recorded in `cwd` belongs to `project`. `allow_nested` also accepts subfolders.
pub fn is_same_project(cwd: &str, project: &Path, allow_nested: bool) -> bool {
    if cwd.is_empty() {
        return false;
    }
    // Compare paths as written and resolved: agents may record a symlinked or relative spelling.
    let variants = |path: &Path| {
        let strip = |p: &Path| {
            let raw = p.to_string_lossy();
            normalize_for_compare(raw.strip_prefix(r"\\?\").unwrap_or(&raw))
        };
        let mut all = vec![strip(path)];
        if let Ok(resolved) = std::fs::canonicalize(path) {
            all.push(strip(&resolved));
        }
        all
    };
    let targets = variants(project);
    variants(Path::new(cwd)).iter().any(|c| {
        targets
            .iter()
            .any(|t| c == t || (allow_nested && c.starts_with(&format!("{t}/"))))
    })
}
