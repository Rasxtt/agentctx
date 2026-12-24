use crate::crypto::{decrypt_bytes, encrypt_bytes, is_encrypted_bytes};
use crate::handoff::generate_handoff;
use crate::ir::{Manifest, NativeFile, ProjectConfig, UniversalSession};
use crate::scrubber::{redact_secrets, remap_path_text};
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

    for rule in &mut bundle.config.rules {
        let (clean, n) = redact_secrets(&rule.content);
        rule.content = clean;
        count += n;
    }
    for skill in &mut bundle.config.skills {
        for file in &mut skill.files {
            let (clean, n) = redact_secrets(&file.content);
            file.content = clean;
            count += n;
        }
    }
    for session in &mut bundle.sessions {
        for turn in &mut session.turns {
            let (clean, n) = redact_secrets(&turn.text);
            turn.text = clean;
            count += n;
            for tool in &mut turn.tool_summaries {
                let (clean_sum, n2) = redact_secrets(&tool.summary);
                tool.summary = clean_sum;
                count += n2;
            }
        }
        for art in &mut session.artifacts {
            let (clean, n) = redact_secrets(&art.content);
            art.content = clean;
            count += n;
        }
    }

    let (clean_handoff, n_h) = redact_secrets(&bundle.handoff);
    bundle.handoff = clean_handoff;
    count += n_h;
    bundle.manifest.redacted_secrets_count = count;
    count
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
        for turn in &mut session.turns {
            turn.text = remap_path_text(&turn.text, &session_from, target_root);
            turn.text = remap_path_text(&turn.text, &from, target_root);
            for tool in &mut turn.tool_summaries {
                tool.summary = remap_path_text(&tool.summary, &session_from, target_root);
                for f in &mut tool.files_touched {
                    *f = remap_path_text(f, &session_from, target_root);
                }
            }
        }
        for art in &mut session.artifacts {
            art.content = remap_path_text(&art.content, &session_from, target_root);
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
