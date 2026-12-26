use crate::adapters::write_with_backup;
use crate::ir::{AgentKind, McpServer, ProjectConfig, RelativeFile, RuleFile, SkillDir};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const IMPORTED_HEADER: &str = "# Imported Project Rules (via agentctx)";

/// Reads project-scoped rules, skills, and MCP configs from the given project root.
pub fn read_project_config(project_dir: &Path, source: AgentKind) -> Result<ProjectConfig> {
    let mut cfg = ProjectConfig::default();
    let mut seen_rules = HashSet::new();

    let rule_candidates: Vec<(&str, &str)> = match source {
        AgentKind::Antigravity => vec![("GEMINI.md", "GEMINI.md"), ("AGENTS.md", "AGENTS.md")],
        AgentKind::ClaudeCode => vec![("CLAUDE.md", "CLAUDE.md"), ("AGENTS.md", "AGENTS.md")],
        AgentKind::Codex => vec![("AGENTS.md", "AGENTS.md"), ("CLAUDE.md", "CLAUDE.md")],
    };

    for (name, rel) in rule_candidates {
        let path = project_dir.join(rel);
        if path.is_file() && seen_rules.insert(rel.to_string()) {
            if let Ok(content) = fs::read_to_string(&path) {
                push_rules(&mut cfg.rules, name, rel, content);
            }
        }
    }

    let rules_dirs = match source {
        AgentKind::Antigravity => vec![".agents/rules", ".agent/rules"],
        AgentKind::ClaudeCode => vec![".claude/rules"],
        AgentKind::Codex => vec![".codex/rules"],
    };

    for rel_dir in rules_dirs {
        let dir = project_dir.join(rel_dir);
        if dir.is_dir() {
            for entry in WalkDir::new(&dir).into_iter().filter_map(|e| e.ok()) {
                // `imported-handoff.md` is a conversation summary, not a project rule.
                if entry.file_type().is_file() && entry.file_name() != "imported-handoff.md" {
                    let rel = entry
                        .path()
                        .strip_prefix(project_dir)
                        .unwrap_or(entry.path())
                        .to_string_lossy()
                        .replace('\\', "/");
                    if seen_rules.insert(rel.clone()) {
                        if let Ok(content) = fs::read_to_string(entry.path()) {
                            let name = entry.file_name().to_string_lossy().to_string();
                            push_rules(&mut cfg.rules, &name, &rel, content);
                        }
                    }
                }
            }
        }
    }

    let skill_dirs = match source {
        AgentKind::Antigravity => vec![".agents/skills", ".agent/skills"],
        AgentKind::ClaudeCode => vec![".claude/skills"],
        AgentKind::Codex => vec![".codex/skills"],
    };

    let mut seen_skills = HashSet::new();
    for rel_skills in skill_dirs {
        let base = project_dir.join(rel_skills);
        if !base.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.filter_map(|e| e.ok()) {
                if !entry.path().is_dir() {
                    continue;
                }
                let skill_name = entry.file_name().to_string_lossy().to_string();
                if !seen_skills.insert(skill_name.clone()) {
                    continue;
                }
                let mut files = Vec::new();
                for sub in WalkDir::new(entry.path())
                    .into_iter()
                    .filter_map(|e| e.ok())
                {
                    if sub.file_type().is_file() {
                        if let Ok(content) = fs::read_to_string(sub.path()) {
                            let rel = sub
                                .path()
                                .strip_prefix(entry.path())
                                .unwrap_or(sub.path())
                                .to_string_lossy()
                                .replace('\\', "/");
                            files.push(RelativeFile {
                                relative_path: rel,
                                content,
                            });
                        }
                    }
                }
                if !files.is_empty() {
                    cfg.skills.push(SkillDir {
                        name: skill_name,
                        files,
                    });
                }
            }
        }
    }

    cfg.mcp_servers = read_project_mcps(project_dir, source);
    Ok(cfg)
}

fn read_project_mcps(project_dir: &Path, source: AgentKind) -> Vec<McpServer> {
    let mut servers = Vec::new();
    match source {
        AgentKind::ClaudeCode => {
            if let Ok(text) = fs::read_to_string(project_dir.join(".mcp.json")) {
                servers.extend(parse_mcp_json(&text));
            }
        }
        AgentKind::Antigravity => {
            for rel in ["mcp_config.json", ".agents/mcp_config.json"] {
                if let Ok(text) = fs::read_to_string(project_dir.join(rel)) {
                    servers.extend(parse_mcp_json(&text));
                }
            }
        }
        AgentKind::Codex => {
            if let Ok(text) = fs::read_to_string(project_dir.join(".codex/config.toml")) {
                servers.extend(parse_codex_toml_mcps(&text));
            }
        }
    }
    servers
}

fn parse_mcp_json(raw: &str) -> Vec<McpServer> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(obj) = val.get("mcpServers").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    obj.iter()
        .map(|(name, cfg)| {
            let command = cfg
                .get("command")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let args = cfg
                .get("args")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let url = cfg.get("url").and_then(|v| v.as_str()).map(str::to_string);
            let env_keys = cfg
                .get("env")
                .and_then(|v| v.as_object())
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            McpServer {
                name: name.clone(),
                command,
                args,
                url,
                env_keys,
            }
        })
        .collect()
}

fn parse_codex_toml_mcps(raw: &str) -> Vec<McpServer> {
    let Ok(val) = toml::from_str::<toml::Value>(raw) else {
        return Vec::new();
    };
    let Some(table) = val.get("mcp_servers").and_then(|v| v.as_table()) else {
        return Vec::new();
    };
    table
        .iter()
        .map(|(name, cfg)| {
            let command = cfg
                .get("command")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let args = cfg
                .get("args")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let url = cfg.get("url").and_then(|v| v.as_str()).map(str::to_string);
            let env_keys = cfg
                .get("env")
                .and_then(|v| v.as_table())
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            McpServer {
                name: name.clone(),
                command,
                args,
                url,
                env_keys,
            }
        })
        .collect()
}

/// Adds a rule file, splitting files written by a previous import back into their original rules.
fn push_rules(rules: &mut Vec<RuleFile>, name: &str, rel: &str, content: String) {
    let mut add = |source: &str, text: &str| {
        let text = text.trim();
        if !text.is_empty() && !rules.iter().any(|r| r.content.trim() == text) {
            rules.push(RuleFile {
                name: name.to_string(),
                relative_source: source.to_string(),
                content: text.to_string(),
            });
        }
    };
    match content.strip_prefix(IMPORTED_HEADER) {
        Some(body) => {
            for part in body.split("<!-- Source: ") {
                match part.split_once(" -->") {
                    Some((source, text)) => add(source, text),
                    None => add(rel, part),
                }
            }
        }
        None => add(rel, &content),
    }
}

/// Text of every rule file the target agent already loads from this project.
fn existing_rules_text(project_dir: &Path, primary: &str, rules_dir: &Path) -> String {
    let mut files: Vec<PathBuf> = vec![project_dir.join(primary)];
    files.extend(
        WalkDir::new(rules_dir)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path()),
    );
    files
        .iter()
        .filter_map(|p| fs::read_to_string(p).ok())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes normalized rules, skills, and MCP placeholders into the target project directory.
/// With `force`, existing files are replaced after saving a `.agentctx-bak` copy.
pub fn write_project_config(
    project_dir: &Path,
    target: AgentKind,
    cfg: &ProjectConfig,
    force: bool,
) -> Result<Vec<String>> {
    let mut written = Vec::new();

    let (primary_file, rules_subdir, skills_root, mcp_file) = match target {
        AgentKind::ClaudeCode => (
            "CLAUDE.md",
            ".claude/rules/imported-ctx.md",
            ".claude/skills",
            ".mcp.json",
        ),
        AgentKind::Codex => (
            "AGENTS.md",
            ".codex/rules/imported-ctx.md",
            ".codex/skills",
            ".codex/config.toml",
        ),
        AgentKind::Antigravity => (
            "GEMINI.md",
            ".agents/rules/imported-ctx.md",
            ".agents/skills",
            ".agents/mcp_config.json",
        ),
    };

    let fallback = project_dir.join(rules_subdir);
    let rules_dir = fallback.parent().unwrap_or(project_dir);
    let existing = existing_rules_text(project_dir, primary_file, rules_dir).replace("\r\n", "\n");
    let new_rules: Vec<&RuleFile> = cfg
        .rules
        .iter()
        .filter(|r| !existing.contains(r.content.replace("\r\n", "\n").trim()))
        .collect();
    if !new_rules.is_empty() {
        let primary_path = project_dir.join(primary_file);
        if !primary_path.exists() || force {
            write_with_backup(&primary_path, &combine_rules(&cfg.rules))?;
            written.push(primary_file.to_string());
        } else {
            fs::create_dir_all(rules_dir)?;
            write_with_backup(&fallback, &combine_rules(new_rules))?;
            written.push(rules_subdir.to_string());
        }
    }

    for skill in &cfg.skills {
        for file in &skill.files {
            let dest = project_dir
                .join(skills_root)
                .join(&skill.name)
                .join(&file.relative_path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            if !dest.exists() || force {
                write_with_backup(&dest, &file.content)?;
                written.push(format!(
                    "{}/{}/{}",
                    skills_root, skill.name, file.relative_path
                ));
            }
        }
    }

    let mcp_path = project_dir.join(mcp_file);
    if !cfg.mcp_servers.is_empty() && (!mcp_path.exists() || force) {
        if let Some(parent) = mcp_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let current = fs::read_to_string(&mcp_path).unwrap_or_default();
        let content = if target == AgentKind::Codex {
            merge_codex_toml(&current, &cfg.mcp_servers)?
        } else {
            // Antigravity does not expand `${VAR}` placeholders, so env is only written for Claude.
            merge_mcp_json(&current, &cfg.mcp_servers, target == AgentKind::ClaudeCode)?
        };
        write_with_backup(&mcp_path, &content)?;
        written.push(mcp_file.to_string());
    }

    Ok(written)
}

/// Adds the servers to an existing MCP JSON file, keeping its other settings.
fn merge_mcp_json(current: &str, servers: &[McpServer], with_env: bool) -> Result<String> {
    let mut root = serde_json::from_str::<Value>(current)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    if !root["mcpServers"].is_object() {
        root["mcpServers"] = json!({});
    }
    for srv in servers {
        let mut entry = serde_json::Map::new();
        if let Some(cmd) = &srv.command {
            entry.insert("command".into(), json!(cmd));
        }
        if !srv.args.is_empty() {
            entry.insert("args".into(), json!(srv.args));
        }
        if let Some(url) = &srv.url {
            entry.insert("url".into(), json!(url));
        }
        if with_env && !srv.env_keys.is_empty() {
            let env: serde_json::Map<String, Value> = srv
                .env_keys
                .iter()
                .map(|k| (k.clone(), json!(format!("${{{k}}}"))))
                .collect();
            entry.insert("env".into(), Value::Object(env));
        }
        root["mcpServers"][&srv.name] = Value::Object(entry);
    }
    Ok(serde_json::to_string_pretty(&root)?)
}

/// Adds the servers to an existing Codex `config.toml`, keeping its other settings.
fn merge_codex_toml(current: &str, servers: &[McpServer]) -> Result<String> {
    let mut root = toml::from_str::<toml::Table>(current).unwrap_or_default();
    let mut table = match root.remove("mcp_servers") {
        Some(toml::Value::Table(t)) => t,
        _ => toml::Table::new(),
    };
    for srv in servers {
        let mut entry = toml::Table::new();
        if let Some(cmd) = &srv.command {
            entry.insert("command".into(), cmd.clone().into());
        }
        if !srv.args.is_empty() {
            entry.insert("args".into(), srv.args.clone().into());
        }
        if let Some(url) = &srv.url {
            entry.insert("url".into(), url.clone().into());
        }
        if !srv.env_keys.is_empty() {
            let env: toml::Table = srv
                .env_keys
                .iter()
                .map(|k| (k.clone(), format!("${{{k}}}").into()))
                .collect();
            entry.insert("env".into(), env.into());
        }
        table.insert(srv.name.clone(), entry.into());
    }
    root.insert("mcp_servers".into(), table.into());
    Ok(toml::to_string_pretty(&root)?)
}

fn combine_rules<'a>(rules: impl IntoIterator<Item = &'a RuleFile>) -> String {
    let mut out = format!("{IMPORTED_HEADER}\n\n");
    for rule in rules {
        out.push_str(&format!("<!-- Source: {} -->\n", rule.relative_source));
        out.push_str(rule.content.trim());
        out.push_str("\n\n");
    }
    out
}
