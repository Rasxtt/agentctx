use regex::Regex;
use std::sync::OnceLock;

struct SecretRule {
    label: &'static str,
    regex: Regex,
}

fn rules() -> &'static [SecretRule] {
    static RULES: OnceLock<Vec<SecretRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            SecretRule {
                label: "ANTHROPIC_KEY",
                regex: Regex::new(r"sk-ant-[A-Za-z0-9_-]{20,}").unwrap(),
            },
            SecretRule {
                label: "OPENAI_KEY",
                regex: Regex::new(r"sk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}").unwrap(),
            },
            SecretRule {
                label: "GOOGLE_API_KEY",
                regex: Regex::new(r"AIza[0-9A-Za-z_-]{35}").unwrap(),
            },
            SecretRule {
                label: "GITHUB_TOKEN",
                regex: Regex::new(
                    r"(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}",
                )
                .unwrap(),
            },
            SecretRule {
                label: "AWS_ACCESS_KEY",
                regex: Regex::new(r"AKIA[0-9A-Z]{16}").unwrap(),
            },
            SecretRule {
                label: "BEARER_TOKEN",
                regex: Regex::new(r"(?i)Bearer\s+[A-Za-z0-9._-]{20,}").unwrap(),
            },
            SecretRule {
                label: "PRIVATE_KEY",
                regex: Regex::new(
                    r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
                )
                .unwrap(),
            },
        ]
    })
}

/// Redacts common API keys, tokens, and private keys from text.
pub fn redact_secrets(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut total = 0usize;

    for rule in rules() {
        let mut count = 0usize;
        let replaced = rule.regex.replace_all(&current, |_: &regex::Captures| {
            count += 1;
            format!("[REDACTED:{}]", rule.label)
        });
        if count > 0 {
            total += count;
            current = replaced.into_owned();
        }
    }

    (current, total)
}

/// Replaces source project path references (both `/` and `\` variants) with the target project path,
/// normalizing separators in the immediately following relative suffix to match `to_root`.
pub fn remap_path_text(text: &str, from_root: &str, to_root: &str) -> String {
    if from_root.is_empty() || to_root.is_empty() || from_root == to_root {
        return text.to_string();
    }

    let from_fwd = from_root.trim_end_matches(['/', '\\']).replace('\\', "/");
    let from_back = from_fwd.replace('/', "\\");
    let target_sep = if to_root.contains('\\') && !to_root.contains('/') {
        '\\'
    } else {
        '/'
    };
    let to_clean = to_root.trim_end_matches(['/', '\\']);

    let mut out = replace_prefix_and_suffix_sep(text, &from_back, to_clean, target_sep);
    if from_fwd != from_back {
        out = replace_prefix_and_suffix_sep(&out, &from_fwd, to_clean, target_sep);
    }
    out
}

fn replace_prefix_and_suffix_sep(
    text: &str,
    from_prefix: &str,
    to_prefix: &str,
    target_sep: char,
) -> String {
    if from_prefix.is_empty() {
        return text.to_string();
    }
    let mut result = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(idx) = rest.find(from_prefix) {
        result.push_str(&rest[..idx]);
        result.push_str(to_prefix);
        rest = &rest[idx + from_prefix.len()..];

        let mut consumed = 0usize;
        for (byte_pos, ch) in rest.char_indices() {
            if ch.is_whitespace() || matches!(ch, '"' | '\'' | '`' | ')' | ']' | '}' | ',' | ';') {
                break;
            }
            let mapped = if ch == '/' || ch == '\\' {
                target_sep
            } else {
                ch
            };
            result.push(mapped);
            consumed = byte_pos + ch.len_utf8();
        }
        rest = &rest[consumed..];
    }

    result.push_str(rest);
    result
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
