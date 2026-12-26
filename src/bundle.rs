use crate::adapters::is_safe_rel_path;
use crate::crypto::{decrypt_bytes, encrypt_bytes, is_encrypted_bytes};
use crate::handoff::generate_handoff;
use crate::ir::{Manifest, NativeFile, ProjectConfig, UniversalSession};
use crate::scrubber::{
    redact_args, redact_in_place, remap_path_text, remap_paths_text, strip_url_credentials,
};
use anyhow::{Context, Result};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::io::{Cursor, Read};
use std::path::Path;
use tar::{Archive, Builder, Header};

#[derive(Debug, Clone)]
pub struct ContextBundle {
    pub manifest: Manifest,
    pub config: ProjectConfig,
    pub sessions: Vec<UniversalSession>,
    pub handoff: String,
    pub native_files: Vec<NativeFile>,
}

/// Applies secret redaction across config, sessions, and artifacts, updating manifest count.
pub fn scrub_bundle(bundle: &mut ContextBundle) -> usize {
    let mut count = 0usize;

    if let Some(remote) = bundle.manifest.git.as_mut().and_then(|g| g.remote.as_mut()) {
        let clean = strip_url_credentials(remote);
        if clean != *remote {
            *remote = clean;
            count += 1;
        }
        count += redact_in_place(remote);
    }
    for rule in &mut bundle.config.rules {
        count += redact_in_place(&mut rule.content);
    }
    for file in bundle.config.skills.iter_mut().flat_map(|s| &mut s.files) {
        count += redact_in_place(&mut file.content);
    }
    for server in &mut bundle.config.mcp_servers {
        count += redact_args(&mut server.args);
        for text in server.command.iter_mut().chain(&mut server.url) {
            count += redact_in_place(text);
        }
    }
    for session in &mut bundle.sessions {
        if let Some(title) = &mut session.title {
            count += redact_in_place(title);
        }
        for turn in &mut session.turns {
            count += redact_in_place(&mut turn.text);
            for tool in &mut turn.tool_summaries {
                count += redact_in_place(&mut tool.summary);
                for file in &mut tool.files_touched {
                    count += redact_in_place(file);
                }
            }
        }
        for art in &mut session.artifacts {
            count += redact_in_place(&mut art.content);
        }
    }
    count += redact_in_place(&mut bundle.handoff);
    bundle.manifest.redacted_secrets_count = count;
    count
}

/// Rejects bundles whose names would write outside the folders chosen for the import.
pub fn validate_bundle_paths(bundle: &ContextBundle) -> Result<()> {
    let is_name = |name: &str| is_safe_rel_path(name) && !name.contains(['/', '\\']);
    let check = |ok: bool, what: &str, value: &str| {
        if ok {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Unsafe {what} in bundle: `{value}`. Nothing was imported."
            ))
        }
    };
    for skill in &bundle.config.skills {
        check(is_name(&skill.name), "skill name", &skill.name)?;
        for file in &skill.files {
            let path = &file.relative_path;
            check(is_safe_rel_path(path), "skill file path", path)?;
        }
    }
    for session in &bundle.sessions {
        check(
            is_name(&session.session_id),
            "session id",
            &session.session_id,
        )?;
        for art in &session.artifacts {
            let path = &art.relative_path;
            check(is_safe_rel_path(path), "artifact path", path)?;
        }
    }
    for file in &bundle.native_files {
        let path = &file.relative_path;
        check(is_safe_rel_path(path), "native file path", path)?;
    }
    Ok(())
}

/// Remaps source project paths inside sessions, rules, and handoff text to `target_root`.
pub fn remap_bundle_paths(bundle: &mut ContextBundle, target_root: &str) {
    let from = bundle.manifest.source_project_path.clone();
    if from.is_empty() || target_root.is_empty() {
        return;
    }

    for rule in &mut bundle.config.rules {
        rule.content = remap_path_text(&rule.content, &from, target_root);
    }
    for session in &mut bundle.sessions {
        let session_from = if session.source_cwd.is_empty() {
            from.clone()
        } else {
            session.source_cwd.clone()
        };
        session.source_cwd = target_root.to_string();
        let roots = [session_from.as_str(), from.as_str()];
        let remap = |text: &str| remap_paths_text(text, &roots, target_root);
        for turn in &mut session.turns {
            turn.text = remap(&turn.text);
            for tool in &mut turn.tool_summaries {
                tool.summary = remap(&tool.summary);
                for f in &mut tool.files_touched {
                    *f = remap(f);
                }
            }
        }
        for art in &mut session.artifacts {
            art.content = remap(&art.content);
        }
    }
    bundle.handoff = remap_handoff_preserving_origin(&bundle.handoff, &from, target_root);
}

fn remap_handoff_preserving_origin(handoff: &str, from_root: &str, target_root: &str) -> String {
    let mut lines = Vec::new();
    let mut has_target_line = handoff.lines().any(|l| l.starts_with("- **Target Path:**"));

    for line in handoff.lines() {
        if line.starts_with("- **Source Path:**") {
            lines.push(line.to_string());
            if !has_target_line && from_root != target_root {
                lines.push(format!("- **Target Path:** `{target_root}`"));
                has_target_line = true;
            }
        } else {
            lines.push(remap_path_text(line, from_root, target_root));
        }
    }

    let mut out = lines.join("\n");
    if handoff.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn build_bundle(
    mut manifest: Manifest,
    config: ProjectConfig,
    sessions: Vec<UniversalSession>,
    redact: bool,
) -> ContextBundle {
    manifest.session_ids = sessions.iter().map(|s| s.session_id.clone()).collect();

    let mut bundle = ContextBundle {
        manifest,
        config,
        sessions,
        handoff: String::new(),
        native_files: Vec::new(),
    };

    if redact {
        scrub_bundle(&mut bundle);
    }

    bundle.handoff = bundle
        .sessions
        .first()
        .map(|s| generate_handoff(&bundle.manifest, s, &bundle.config))
        .unwrap_or_else(|| "# Empty Context Bundle\n".to_string());

    bundle
}

pub fn write_bundle_file(bundle: &ContextBundle, out_path: &Path) -> Result<()> {
    write_bundle_file_encrypted(bundle, out_path, None)
}

pub fn write_bundle_file_encrypted(
    bundle: &ContextBundle,
    out_path: &Path,
    password: Option<&str>,
) -> Result<()> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut tar = Builder::new(encoder);

    append_bytes(
        &mut tar,
        "manifest.json",
        serde_json::to_string_pretty(&bundle.manifest)?.as_bytes(),
    )?;
    append_bytes(
        &mut tar,
        "config.json",
        serde_json::to_string_pretty(&bundle.config)?.as_bytes(),
    )?;
    append_bytes(&mut tar, "handoff.md", bundle.handoff.as_bytes())?;

    for session in &bundle.sessions {
        let entry_path = format!("sessions/{}.json", session.session_id);
        append_bytes(
            &mut tar,
            &entry_path,
            serde_json::to_string_pretty(session)?.as_bytes(),
        )?;
    }

    for nf in &bundle.native_files {
        let clean_rel = nf.relative_path.trim_start_matches(['/', '\\']);
        let entry_path = format!("native/{clean_rel}");
        append_bytes(&mut tar, &entry_path, &nf.bytes)?;
    }

    let encoder = tar.into_inner()?;
    let tar_gz_bytes = encoder.finish()?;

    let final_bytes = match password {
        Some(pass) if !pass.is_empty() => encrypt_bytes(&tar_gz_bytes, pass)?,
        _ => tar_gz_bytes,
    };

    std::fs::write(out_path, final_bytes)
        .with_context(|| format!("Could not write bundle file {}", out_path.display()))?;
    Ok(())
}

pub fn read_bundle_file(path: &Path) -> Result<ContextBundle> {
    read_bundle_file_with_password(path, None)
}

pub fn read_bundle_file_with_password(
    path: &Path,
    password: Option<&str>,
) -> Result<ContextBundle> {
    let raw = std::fs::read(path)
        .with_context(|| format!("Could not open bundle file {}", path.display()))?;
    let tar_gz_bytes = if is_encrypted_bytes(&raw) {
        let pass = password.ok_or_else(|| {
            anyhow::anyhow!(
                "Bundle `{}` is encrypted. Provide --password or set AGENTCTX_PASSWORD.",
                path.display()
            )
        })?;
        decrypt_bytes(&raw, pass)?
    } else {
        raw
    };

    let decoder = GzDecoder::new(Cursor::new(tar_gz_bytes));
    let mut archive = Archive::new(decoder);

    let mut manifest: Option<Manifest> = None;
    let mut config: Option<ProjectConfig> = None;
    let mut handoff = String::new();
    let mut sessions = Vec::new();
    let mut native_files = Vec::new();

    for entry in archive.entries()? {
        let mut entry = entry?;
        let entry_path = entry.path()?.to_string_lossy().replace('\\', "/");

        if let Some(rel) = entry_path.strip_prefix("native/") {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            native_files.push(NativeFile {
                relative_path: rel.to_string(),
                bytes,
            });
            continue;
        }

        let mut contents = String::new();
        entry.read_to_string(&mut contents)?;

        if entry_path == "manifest.json" {
            manifest = Some(serde_json::from_str(&contents)?);
        } else if entry_path == "config.json" {
            config = Some(serde_json::from_str(&contents)?);
        } else if entry_path == "handoff.md" {
            handoff = contents;
        } else if entry_path.starts_with("sessions/") && entry_path.ends_with(".json") {
            let sess: UniversalSession = serde_json::from_str(&contents)?;
            sessions.push(sess);
        }
    }

    let manifest =
        manifest.ok_or_else(|| anyhow::anyhow!("Invalid bundle: missing manifest.json"))?;
    if manifest.schema_version.split('.').next() != Some("1") {
        anyhow::bail!(
            "Unsupported bundle format version `{}`. Update agentctx to open it.",
            manifest.schema_version
        );
    }
    let config = config.unwrap_or_default();

    Ok(ContextBundle {
        manifest,
        config,
        sessions,
        handoff,
        native_files,
    })
}

fn append_bytes<W: std::io::Write>(
    builder: &mut Builder<W>,
    path: &str,
    data: &[u8],
) -> Result<()> {
    let mut header = Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder.append_data(&mut header, path, data)?;
    Ok(())
}
