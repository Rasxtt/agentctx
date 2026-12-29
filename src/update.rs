//! Finds newer releases on GitHub and installs them over the current copy.
//!
//! The installers are not code-signed, so trust rests on HTTPS to this repository's releases plus
//! the SHA-256 that GitHub publishes for each file. Nothing runs unless both checks pass.

use anyhow::{bail, Context, Result};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE: &str = "https://github.com/Rasxtt/agentctx/releases/latest";

/// Set to any value to stop the check made when the window opens.
pub const DISABLE_VAR: &str = "AGENTCTX_NO_UPDATE_CHECK";

const LATEST_API: &str = "https://api.github.com/repos/Rasxtt/agentctx/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/Rasxtt/agentctx/releases/download/";
const MAX_INSTALLER_BYTES: u64 = 300 * 1024 * 1024;
const TEMP_PREFIX: &str = "agentctx-update-";

/// Must match the names produced by `packaging/`.
#[cfg(windows)]
const INSTALLER_NAME: &str = "AgentCTX-Setup-x64.exe";
#[cfg(target_os = "macos")]
const INSTALLER_NAME: &str = "AgentCTX-macos-universal.dmg";
#[cfg(not(any(windows, target_os = "macos")))]
const INSTALLER_NAME: &str = "agentctx-linux-amd64.deb";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Missing when the release has no verifiable installer for this system.
    pub installer: Option<Installer>,
}

/// How this copy was installed, which decides whether it can replace itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// Installed by the Windows setup.
    WindowsSetup,
    /// Path of the `.app` bundle.
    MacApp(PathBuf),
    /// Installed from the `.deb` package.
    Deb,
    /// Built from source or copied by hand: the user updates it the same way.
    Manual,
}

/// What the window must do, right before closing, to end up on the new version.
#[derive(Debug)]
pub enum Restart {
    /// The setup replaces the files once this process is gone, then opens the app.
    RunSetup(PathBuf),
    /// The files are already replaced.
    Reopen(InstallKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Downloading(u8),
    Installing,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

pub fn check_disabled() -> bool {
    std::env::var_os(DISABLE_VAR).is_some()
}

/// Debug builds can point to a local server to rehearse an update. Release builds never do.
fn test_api() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("AGENTCTX_TEST_UPDATE_API").ok()
    } else {
        None
    }
}

/// Returns the latest published release when it is newer than this version.
pub fn check() -> Result<Option<Release>> {
    let test_api = test_api();
    let url = test_api.as_deref().unwrap_or(LATEST_API);
    let mut res = match agent(Duration::from_secs(20))
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(res) => res,
        // GitHub answers 404 while no release has been published.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e).context("Could not reach GitHub"),
    };
    let body = res.body_mut().read_to_string()?;
    let prefix = if test_api.is_some() {
        ""
    } else {
        DOWNLOAD_PREFIX
    };
    parse_release(&body, &Version::parse(CURRENT_VERSION)?, prefix)
}

fn parse_release(json: &str, current: &Version, url_prefix: &str) -> Result<Option<Release>> {
    let api: ApiRelease = serde_json::from_str(json).context("Unexpected answer from GitHub")?;
    let tag = api.tag_name.strip_prefix('v').unwrap_or(&api.tag_name);
    let version = Version::parse(tag).context("The release has an invalid version")?;
    if api.draft || api.prerelease || version <= *current {
        return Ok(None);
    }
    let installer = api
        .assets
        .into_iter()
        .find(|a| a.name == INSTALLER_NAME)
        .and_then(|a| {
            let sha256 = a.digest?.strip_prefix("sha256:")?.to_lowercase();
            let valid = sha256.len() == 64
                && sha256.bytes().all(|b| b.is_ascii_hexdigit())
                && a.size <= MAX_INSTALLER_BYTES
                && a.browser_download_url.starts_with(url_prefix);
            valid.then_some(Installer {
                url: a.browser_download_url,
                size: a.size,
                sha256,
            })
        });
    Ok(Some(Release { version, installer }))
}

fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(test_api().is_none())
        .timeout_global(Some(timeout))
        .user_agent("agentctx")
        .build()
        .into()
}

pub fn install_kind() -> InstallKind {
    match std::env::current_exe() {
        Ok(exe) => detect_install(&exe),
        Err(_) => InstallKind::Manual,
    }
}

fn detect_install(exe: &Path) -> InstallKind {
    let Some(dir) = exe.parent() else {
        return InstallKind::Manual;
    };
    if cfg!(windows) {
        if dir.join("unins000.exe").is_file() {
            return InstallKind::WindowsSetup;
        }
    } else if cfg!(target_os = "macos") {
        // Run from the disk image or before being moved, the app sits on a read-only volume.
        let read_only =
            exe.starts_with("/Volumes") || exe.to_string_lossy().contains("/AppTranslocation/");
        let bundle = dir
            .parent()
            .filter(|_| dir.ends_with("Contents/MacOS"))
            .and_then(Path::parent)
            .filter(|b| b.extension().is_some_and(|e| e == "app"));
        if let Some(bundle) = bundle.filter(|_| !read_only) {
            return InstallKind::MacApp(bundle.to_path_buf());
        }
    } else if dir == Path::new("/usr/bin")
        && Path::new("/var/lib/dpkg/info/agentctx.list").exists()
        && Path::new("/usr/bin/pkexec").exists()
    {
        return InstallKind::Deb;
    }
    InstallKind::Manual
}

/// Downloads, verifies and, except on Windows, installs the release. Blocks: call it from a thread.
pub fn install(
    installer: &Installer,
    kind: InstallKind,
    mut progress: impl FnMut(Progress),
) -> Result<Restart> {
    let dir = tempfile::Builder::new().prefix(TEMP_PREFIX).tempdir()?;
    let file = dir.path().join(INSTALLER_NAME);
    download(installer, &file, |pct| progress(Progress::Downloading(pct)))?;
    progress(Progress::Installing);
    match &kind {
        InstallKind::WindowsSetup => {
            // The setup outlives this process, so the folder is removed by a later start.
            let _ = dir.keep();
            return Ok(Restart::RunSetup(file));
        }
        InstallKind::MacApp(bundle) => replace_mac_app(&file, bundle, dir.path())?,
        InstallKind::Deb => install_deb(&file)?,
        InstallKind::Manual => bail!("This copy was not installed with an installer"),
    }
    Ok(Restart::Reopen(kind))
}

fn download(installer: &Installer, dest: &Path, mut progress: impl FnMut(u8)) -> Result<()> {
    progress(0);
    let mut res = agent(Duration::from_secs(30 * 60))
        .get(&installer.url)
        .call()
        .context("Could not download the update")?;
    // Reads one byte past the expected size so that a longer file is noticed.
    let mut body = res.body_mut().as_reader().take(installer.size + 1);
    let mut out = File::create(dest)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let (mut done, mut last_pct) = (0u64, 0u8);
    loop {
        let n = body.read(&mut buf).context("The download was cut off")?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        done += n as u64;
        let pct = (done * 100 / installer.size.max(1)).min(100) as u8;
        if pct != last_pct {
            last_pct = pct;
            progress(pct);
        }
    }
    out.sync_all()?;
    if done != installer.size || format!("{:x}", hasher.finalize()) != installer.sha256 {
        bail!("The downloaded file does not match the one published, so it was not installed");
    }
    Ok(())
}

fn run(cmd: &mut Command) -> Result<()> {
    let name = cmd.get_program().to_string_lossy().to_string();
    let out = cmd
        .output()
        .with_context(|| format!("Could not run {name}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err
            .trim()
            .lines()
            .last()
            .unwrap_or("no details")
            .to_string();
        bail!("{name} failed: {last}");
    }
    Ok(())
}

/// Installs through the system's own password prompt.
fn install_deb(deb: &Path) -> Result<()> {
    let out = Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/apt-get", "install", "-y"])
        .arg(deb)
        .output()
        .context("Could not ask for permission to install")?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) => bail!("The update was cancelled"),
        Some(127) => bail!("The system did not give permission to install"),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            bail!(
                "apt failed: {}",
                err.trim().lines().last().unwrap_or("no details")
            )
        }
    }
}

/// Swaps the bundle for the one in the disk image, and puts the old one back if that fails.
fn replace_mac_app(dmg: &Path, bundle: &Path, work: &Path) -> Result<()> {
    let mount = work.join("mount");
    std::fs::create_dir(&mount)?;
    run(Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount)
        .arg(dmg))?;
    let result = swap_mac_app(&mount.join("AgentCTX.app"), bundle);
    let _ = run(Command::new("/usr/bin/hdiutil")
        .args(["detach", "-force"])
        .arg(&mount));
    result
}

fn swap_mac_app(new_app: &Path, bundle: &Path) -> Result<()> {
    let parent = bundle.parent().context("The app has no parent folder")?;
    // Staged next to the app so that the swap is a rename inside one volume.
    let stage = tempfile::Builder::new()
        .prefix(".agentctx-update-")
        .tempdir_in(parent)
        .with_context(|| format!("No permission to write in {}", parent.display()))?;
    let staged = stage.path().join("new.app");
    let old = stage.path().join("old.app");
    run(Command::new("/usr/bin/ditto").arg(new_app).arg(&staged))?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&staged))?;
    std::fs::rename(bundle, &old).context("Could not replace the app")?;
    if let Err(e) = std::fs::rename(&staged, bundle) {
        if std::fs::rename(&old, bundle).is_err() {
            // Dropping the folder would delete the only copy left.
            let kept = stage.keep();
            bail!("Could not replace the app. It is now in {}", kept.display());
        }
        return Err(e).context("Could not replace the app");
    }
    Ok(())
}

/// Starts the setup or the new version. The caller closes the window when this succeeds.
pub fn restart(restart: &Restart) -> Result<()> {
    let mut cmd = match restart {
        Restart::RunSetup(setup) => {
            let mut cmd = Command::new(setup);
            // Errors stay visible because the app is already closed by then.
            cmd.args(["/SILENT", "/NORESTART", "/CLOSEAPPLICATIONS", "/RELAUNCH=1"]);
            cmd
        }
        Restart::Reopen(InstallKind::MacApp(bundle)) => {
            let mut cmd = Command::new("/usr/bin/open");
            cmd.arg("-n").arg(bundle);
            cmd
        }
        // The path of the running program now points to a deleted file.
        Restart::Reopen(_) => Command::new("/usr/bin/agentctx-gui"),
    };
    cmd.spawn().context("Could not open the new version")?;
    Ok(())
}

/// Removes installers left by updates made more than a day ago.
pub fn remove_old_downloads() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX);
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(86_400)));
        if ours && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const SHA: &str = "90dbc38900cf65eb60a160d8a9ebba272a2187491857e692ca7d32b470c5b922";

    fn release_json(tag: &str, url: &str, digest: &str) -> String {
        serde_json::json!({
            "tag_name": tag,
            "assets": [
                { "name": "SHA256SUMS.txt", "size": 1, "browser_download_url": "x", "digest": null },
                { "name": INSTALLER_NAME, "size": 10, "browser_download_url": url, "digest": digest },
            ],
        })
        .to_string()
    }

    fn parse(json: &str) -> Option<Release> {
        parse_release(json, &Version::new(0, 9, 0), DOWNLOAD_PREFIX).unwrap()
    }

    #[test]
    fn only_newer_published_versions_are_offered() {
        let url = format!("{DOWNLOAD_PREFIX}v0.10.0/{INSTALLER_NAME}");
        let digest = format!("sha256:{SHA}");
        let newer = parse(&release_json("v0.10.0", &url, &digest)).unwrap();
        assert_eq!(newer.version, Version::new(0, 10, 0));
        assert_eq!(newer.installer.unwrap().sha256, SHA);

        assert_eq!(parse(&release_json("v0.9.0", &url, &digest)), None);
        assert_eq!(parse(&release_json("v0.8.9", &url, &digest)), None);
        let draft = release_json("v0.10.0", &url, &digest).replacen('{', "{\"draft\":true,", 1);
        assert_eq!(parse(&draft), None);
    }

    #[test]
    fn installers_that_cannot_be_verified_are_not_used() {
        let good = format!("{DOWNLOAD_PREFIX}v0.10.0/{INSTALLER_NAME}");
        let digest = format!("sha256:{SHA}");
        for (url, digest) in [
            ("https://example.com/setup.exe", digest.as_str()),
            (good.as_str(), "md5:abc"),
            (good.as_str(), "sha256:abc"),
        ] {
            let release = parse(&release_json("v0.10.0", url, digest)).unwrap();
            assert_eq!(release.installer, None, "{url} {digest}");
        }
    }

    fn serve_once(body: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let _ = conn.read(&mut [0u8; 4096]);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            conn.write_all(head.as_bytes()).unwrap();
            let _ = conn.write_all(body);
        });
        url
    }

    #[test]
    fn altered_downloads_are_rejected() {
        // Allows plain HTTP; the address itself is not used here.
        std::env::set_var("AGENTCTX_TEST_UPDATE_API", "local");
        std::env::set_var("NO_PROXY", "127.0.0.1");
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("f");
        let sha256 = format!("{:x}", Sha256::digest(b"installer"));
        let get = |body: &'static [u8]| {
            let installer = Installer {
                url: serve_once(body),
                size: 9,
                sha256: sha256.clone(),
            };
            download(&installer, &dest, |_| {})
        };
        get(b"installer").unwrap();
        for bad in [&b"instal1er"[..], b"install", b"installer+more"] {
            let err = get(bad).unwrap_err().to_string();
            assert!(err.contains("does not match"), "{err}");
        }
    }

    /// A broken secure connection would silently hide every update, so CI runs this on each system.
    #[test]
    #[ignore = "needs network access"]
    fn reaches_github_securely() {
        if let Err(e) = check() {
            // Shared CI machines can hit GitHub's rate limit; that is still an answer.
            let answered = matches!(e.downcast_ref(), Some(ureq::Error::StatusCode(_)));
            assert!(answered, "{e:#}");
        }
    }

    #[test]
    fn copies_built_from_source_are_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("agentctx-gui");
        assert_eq!(detect_install(&exe), InstallKind::Manual);
    }

    #[cfg(windows)]
    #[test]
    fn detects_the_windows_setup() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("unins000.exe"), "").unwrap();
        let exe = dir.path().join("agentctx-gui.exe");
        assert_eq!(detect_install(&exe), InstallKind::WindowsSetup);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn detects_the_mac_app() {
        let at = |root: &str| {
            detect_install(&Path::new(root).join("AgentCTX.app/Contents/MacOS/agentctx-gui"))
        };
        let bundle = PathBuf::from("/Applications/AgentCTX.app");
        assert_eq!(at("/Applications"), InstallKind::MacApp(bundle));
        assert_eq!(at("/Volumes/AgentCTX"), InstallKind::Manual);
        assert_eq!(
            at("/private/var/x/AppTranslocation/y/d"),
            InstallKind::Manual
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn replaces_the_mac_app_from_a_disk_image() {
        let dir = tempfile::tempdir().unwrap();
        let make_app = |root: &Path, version: &str| {
            let contents = root.join("AgentCTX.app/Contents");
            std::fs::create_dir_all(contents.join("MacOS")).unwrap();
            std::fs::copy("/usr/bin/true", contents.join("MacOS/agentctx-gui")).unwrap();
            std::fs::write(
                contents.join("Info.plist"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
                    <key>CFBundleIdentifier</key><string>test.agentctx</string>
                    <key>CFBundleExecutable</key><string>agentctx-gui</string>
                    <key>CFBundleShortVersionString</key><string>{version}</string>
                    </dict></plist>"#
                ),
            )
            .unwrap();
            let app = root.join("AgentCTX.app");
            run(Command::new("codesign")
                .args(["--force", "--sign", "-"])
                .arg(&app))
            .unwrap();
            app
        };
        let image = dir.path().join("image");
        let apps = dir.path().join("apps");
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        make_app(&image, "2.0.0");
        let installed = make_app(&apps, "1.0.0");
        let dmg = dir.path().join("a.dmg");
        run(Command::new("hdiutil")
            .args(["create", "-volname", "AgentCTX", "-srcfolder"])
            .arg(&image)
            .arg(&dmg))
        .unwrap();

        replace_mac_app(&dmg, &installed, &work).unwrap();

        let plist = std::fs::read_to_string(installed.join("Contents/Info.plist")).unwrap();
        assert!(plist.contains("2.0.0"));
        assert_eq!(std::fs::read_dir(&apps).unwrap().count(), 1, "no leftovers");
        assert_eq!(std::fs::read_dir(work.join("mount")).unwrap().count(), 0);
    }
}
