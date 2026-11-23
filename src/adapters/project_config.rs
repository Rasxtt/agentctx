use crate::ir::{AgentKind, McpServer, ProjectConfig, RelativeFile, RuleFile, SkillDir};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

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
                cfg.rules.push(RuleFile {
                    name: name.to_string(),
                    relative_source: rel.to_string(),
                    content,
                });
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
                if entry.file_type().is_file() {
                    let rel = entry
                        .path()
                        .strip_prefix(project_dir)
                        .unwrap_or(entry.path())
                        .to_string_lossy()
                        .replace('\\', "/");
                    if seen_rules.insert(rel.clone()) {
                        if let Ok(content) = fs::read_to_string(entry.path()) {
                            let name = entry.file_name().to_string_lossy().to_string();
                            cfg.rules.push(RuleFile {
                                name,
                                relative_source: rel,
                                content,
                            });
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

/// Writes normalized rules, skills, and MCP placeholders into the target project directory.
pub fn write_project_config(
    project_dir: &Path,
    target: AgentKind,
    cfg: &ProjectConfig,
    force: bool,
) -> Result<Vec<String>> {
    let mut written = Vec::new();

    if !cfg.rules.is_empty() {
        let combined = combine_rules(&cfg.rules);
        let (primary_file, rules_subdir) = match target {
            AgentKind::ClaudeCode => ("CLAUDE.md", ".claude/rules/imported-ctx.md"),
            AgentKind::Codex => ("AGENTS.md", ".codex/rules/imported-ctx.md"),
            AgentKind::Antigravity => ("GEMINI.md", ".agents/rules/imported-ctx.md"),
        };

        let primary_path = project_dir.join(primary_file);
        if !primary_path.exists() || force {
            fs::write(&primary_path, &combined)?;
            written.push(primary_file.to_string());
        } else {
            let fallback = project_dir.join(rules_subdir);
            if let Some(parent) = fallback.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&fallback, &combined)?;
            written.push(rules_subdir.to_string());
        }
    }

    let skills_root = match target {
        AgentKind::ClaudeCode => ".claude/skills",
        AgentKind::Codex => ".codex/skills",
        AgentKind::Antigravity => ".agents/skills",
    };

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
                fs::write(&dest, &file.content)?;
                written.push(format!(
                    "{}/{}/{}",
                    skills_root, skill.name, file.relative_path
                ));
            }
        }
    }

    if !cfg.mcp_servers.is_empty() {
        match target {
            AgentKind::ClaudeCode => {
                let path = project_dir.join(".mcp.json");
                if !path.exists() || force {
                    let mut map = serde_json::Map::new();
                    for srv in &cfg.mcp_servers {
                        let mut entry = serde_json::Map::new();
                        if let Some(cmd) = &srv.command {
                            entry.insert("command".into(), Value::String(cmd.clone()));
                        }
                        if !srv.args.is_empty() {
                            entry.insert(
                                "args".into(),
                                Value::Array(srv.args.iter().cloned().map(Value::String).collect()),
                            );
                        }
                        if let Some(url) = &srv.url {
                            entry.insert("url".into(), Value::String(url.clone()));
                        }
                        if !srv.env_keys.is_empty() {
                            let env_obj: serde_json::Map<String, Value> = srv
                                .env_keys
                                .iter()
                                .map(|k| (k.clone(), Value::String(format!("${{{k}}}"))))
                                .collect();
                            entry.insert("env".into(), Value::Object(env_obj));
                        }
                        map.insert(srv.name.clone(), Value::Object(entry));
                    }
                    let root = json!({ "mcpServers": map });
                    fs::write(&path, serde_json::to_string_pretty(&root)?)?;
                    written.push(".mcp.json".to_string());
                }
            }
            AgentKind::Codex => {
                let path = project_dir.join(".codex/config.toml");
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                if !path.exists() || force {
                    let mut mcp_toml = toml::map::Map::new();
                    for srv in &cfg.mcp_servers {
                        let mut entry = toml::map::Map::new();
                        if let Some(cmd) = &srv.command {
                            entry.insert("command".into(), toml::Value::String(cmd.clone()));
                        }
                        if !srv.args.is_empty() {
                            entry.insert(
                                "args".into(),
                                toml::Value::Array(
                                    srv.args.iter().cloned().map(toml::Value::String).collect(),
                                ),
                            );
                        }
                        if let Some(url) = &srv.url {
                            entry.insert("url".into(), toml::Value::String(url.clone()));
                        }
                        if !srv.env_keys.is_empty() {
                            let mut env_tbl = toml::map::Map::new();
                            for k in &srv.env_keys {
                                env_tbl.insert(k.clone(), toml::Value::String(format!("${{{k}}}")));
                            }
                            entry.insert("env".into(), toml::Value::Table(env_tbl));
                        }
                        mcp_toml.insert(srv.name.clone(), toml::Value::Table(entry));
                    }
                    let mut root = toml::map::Map::new();
                    root.insert("mcp_servers".into(), toml::Value::Table(mcp_toml));
                    fs::write(&path, toml::to_string_pretty(&toml::Value::Table(root))?)?;
                    written.push(".codex/config.toml".to_string());
                }
            }
            AgentKind::Antigravity => {
                let path = project_dir.join(".agents/mcp_config.json");
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                if !path.exists() || force {
                    let mut map = serde_json::Map::new();
                    for srv in &cfg.mcp_servers {
                        let mut entry = serde_json::Map::new();
                        if let Some(cmd) = &srv.command {
                            entry.insert("command".into(), Value::String(cmd.clone()));
                        }
                        if !srv.args.is_empty() {
                            entry.insert(
                                "args".into(),
                                Value::Array(srv.args.iter().cloned().map(Value::String).collect()),
                            );
                        }
                        if let Some(url) = &srv.url {
                            entry.insert("url".into(), Value::String(url.clone()));
                        }
                        map.insert(srv.name.clone(), Value::Object(entry));
                    }
                    let root = json!({ "mcpServers": map });
                    fs::write(&path, serde_json::to_string_pretty(&root)?)?;
                    written.push(".agents/mcp_config.json".to_string());
                }
            }
        }
    }

    Ok(written)
}

fn combine_rules(rules: &[RuleFile]) -> String {
    let mut out = String::from("# Imported Project Rules (via agentctx)\n\n");
    for rule in rules {
        out.push_str(&format!("<!-- Source: {} -->\n", rule.relative_source));
        out.push_str(rule.content.trim());
        out.push_str("\n\n");
    }
    out
}
