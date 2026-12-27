//! "Check for updates": asks GitHub which Gigapair releases exist and
//! whether one is newer than this version.
//!
//! Only when the user asks (Settings → Check for updates, `gigapair
//! check-update`) or once a day if they turned that on (`auto_check_updates`,
//! off by default): besides contacts and relays, Gigapair never contacts
//! anything on its own (no telemetry). The request carries no data about this
//! device beyond what any HTTPS request does (the IP address and a
//! `gigapair/<version>` user agent).
//!
//! A copy installed with the Windows MSI can also update itself, again only
//! when asked ([`download`], then [`start_installer`]): the service downloads
//! the release's MSI and checks its SHA-256, and Windows installs it after
//! its usual administrator prompt. Elsewhere the user gets the release's page.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::dirs::AppDirs;

/// This program's version.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// `https://github.com/<owner>/<repo>`, from the workspace manifest.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The result of a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    /// The version that answered (the service's; every Gigapair program is
    /// built from one workspace version).
    pub current: String,
    /// The newest release after `current`, if any.
    pub newer: Option<Release>,
    /// The page that lists every release.
    pub releases_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Without the tag's `v`, e.g. `0.1.0-beta.5`.
    pub version: String,
    /// The release's page, with its notes and downloads.
    pub url: String,
    pub prerelease: bool,
    /// Whether this copy of Gigapair can install it by itself.
    #[serde(default)]
    pub installable: bool,
}

/// The installer of an update, ready to run ([`start_installer`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReady {
    pub version: String,
    pub path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error(
        "could not reach GitHub to check for updates ({0}); check the internet connection and try again"
    )]
    Network(String),
    #[error("GitHub answered {status} when asked for releases; try again later or see {url}")]
    Status { status: u16, url: String },
    #[error("could not read GitHub's list of releases ({error}); try again later or see {url}")]
    Parse { error: String, url: String },
    #[error("there is no update that can be installed from here; download it from {0}")]
    NotInstallable(String),
    #[error("could not download the update ({0}); check the internet connection and try again")]
    Download(String),
    #[error(
        "the downloaded update is damaged or isn't the published file, so it was deleted; try again or download it from {0}"
    )]
    Damaged(String),
    #[error("could not save the update in {}: {source}", path.display())]
    Save {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not start the installer: {0}")]
    Start(std::io::Error),
}

/// One entry of GitHub's `GET /repos/{owner}/{repo}/releases`.
#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// `sha256:<hex>`, computed by GitHub when the file was uploaded.
    #[serde(default)]
    digest: Option<String>,
}

/// The installer among a release's files.
const INSTALLER: &str = "gigapair-x86_64-pc-windows-msvc.msi";
/// Far above any real installer (24 MB); a limit on what is written to disk.
const MAX_INSTALLER: u64 = 1_000_000_000;

impl GhRelease {
    /// The MSI and its SHA-256, if it can be checked.
    fn installer(&self) -> Option<(&GhAsset, String)> {
        let asset = self.assets.iter().find(|a| a.name == INSTALLER)?;
        let sha256 = asset.digest.as_deref()?.strip_prefix("sha256:")?;
        let valid = sha256.len() == 64 && asset.size <= MAX_INSTALLER;
        valid.then(|| (asset, sha256.to_ascii_lowercase()))
    }
}

pub fn releases_url() -> String {
    format!("{REPOSITORY}/releases")
}

/// Asks GitHub for the releases and compares them with [`CURRENT`].
pub async fn check() -> Result<UpdateInfo, UpdateError> {
    let releases = fetch_releases().await?;
    let newer = pick_newer(CURRENT, &releases).map(|(version, r)| Release {
        prerelease: is_prerelease(&version, r),
        version: version.to_string(),
        url: r.html_url.clone(),
        installable: installed_by_msi() && r.installer().is_some(),
    });
    tracing::info!(
        current = CURRENT,
        newer = newer.as_ref().map(|r| r.version.as_str()),
        "checked for updates"
    );
    Ok(UpdateInfo {
        current: CURRENT.to_owned(),
        newer,
        releases_url: releases_url(),
    })
}

/// Downloads the newest release's installer into `dirs` and checks it.
pub async fn download(dirs: &AppDirs) -> Result<UpdateReady, UpdateError> {
    if !installed_by_msi() {
        return Err(UpdateError::NotInstallable(releases_url()));
    }
    let releases = fetch_releases().await?;
    let Some((version, release)) = pick_newer(CURRENT, &releases) else {
        return Err(UpdateError::NotInstallable(releases_url()));
    };
    let Some((asset, sha256)) = release.installer() else {
        return Err(UpdateError::NotInstallable(release.html_url.clone()));
    };
    tracing::info!(%version, size = asset.size, "downloading an update");
    let response = client(None)?
        .get(&asset.browser_download_url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| UpdateError::Download(causes(&e)))?;

    // One folder, emptied each time, so old installers don't pile up.
    let dir = dirs.data.join("updates");
    let path = dir.join(format!("gigapair-{version}.msi"));
    let save = |source| UpdateError::Save {
        path: path.clone(),
        source,
    };
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(save)?;
    match save_checked(response, &path, asset.size, &sha256).await {
        Ok(true) => {
            tracing::info!(path = %path.display(), "update downloaded and checked");
            Ok(UpdateReady {
                version: version.to_string(),
                path,
            })
        }
        other => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(match other {
                Ok(_) => UpdateError::Damaged(release.html_url.clone()),
                Err(SaveError::Net(e)) => UpdateError::Download(causes(&e)),
                Err(SaveError::Disk(e)) => save(e),
            })
        }
    }
}

enum SaveError {
    Net(reqwest::Error),
    Disk(std::io::Error),
}

/// Writes the body to `path`. False if it isn't the file expected.
async fn save_checked(
    mut response: reqwest::Response,
    path: &Path,
    size: u64,
    sha256: &str,
) -> Result<bool, SaveError> {
    let mut file = std::fs::File::create(path).map_err(SaveError::Disk)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut received = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(SaveError::Net)? {
        received += chunk.len() as u64;
        if received > size {
            return Ok(false);
        }
        hash.update(&chunk);
        file.write_all(&chunk).map_err(SaveError::Disk)?;
    }
    file.sync_all().map_err(SaveError::Disk)?;
    let actual = data_encoding::HEXLOWER.encode(hash.finish().as_ref());
    Ok(received == size && actual == sha256)
}

/// Whether this program was installed by the Windows MSI: the notifications'
/// icon it registers is in this program's folder.
#[cfg(windows)]
fn installed_by_msi() -> bool {
    let icon = registry::local_machine_string(
        r"Software\Classes\AppUserModelId\dev.gigapair.Gigapair",
        "IconUri",
    );
    let exe = std::env::current_exe().ok();
    match (&icon, &exe) {
        (Some(icon), Some(exe)) => {
            let folder = |p: &Path| p.parent().map(|d| d.to_string_lossy().to_lowercase());
            folder(Path::new(icon)) == folder(exe)
        }
        _ => false,
    }
}

#[cfg(not(windows))]
fn installed_by_msi() -> bool {
    false
}

#[cfg(windows)]
mod registry {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    pub fn local_machine_string(key: &str, value: &str) -> Option<String> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, value) = (wide(key), wide(value));
        let mut buf = [0u16; 1024];
        let mut bytes = std::mem::size_of_val(&buf) as u32;
        // SAFETY: the strings are NUL-terminated, and `bytes` is the size of
        // `buf`; all of them outlive the call.
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        let text = &buf[..(bytes as usize / 2).min(buf.len())];
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
    }
}

/// Runs the installer on its own, so that this program can exit and be
/// replaced, and then `then` (a program and its arguments, plain words),
/// whether or not the update was installed. Windows asks for administrator
/// rights; the installer closes the app and the service.
#[cfg(windows)]
pub fn start_installer(
    update: &UpdateReady,
    dirs: &AppDirs,
    then: (&Path, &[&str]),
) -> Result<(), UpdateError> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    crate::ipc::stop_std_handle_inheritance();
    // Paths go in variables, so nothing in them is read as a command.
    std::process::Command::new("cmd.exe")
        .raw_arg(format!(
            r#"/d /s /c "start "" /wait msiexec.exe /i "%GP_MSI%" /passive /norestart /l*v "%GP_LOG%" & start "" /b "%GP_THEN%" {}""#,
            then.1.join(" ")
        ))
        .env("GP_MSI", &update.path)
        .env("GP_LOG", dirs.logs.join("update.log"))
        .env("GP_THEN", then.0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map_err(UpdateError::Start)?;
    tracing::info!(version = %update.version, "installer started");
    Ok(())
}

#[cfg(not(windows))]
pub fn start_installer(
    _update: &UpdateReady,
    _dirs: &AppDirs,
    _then: (&Path, &[&str]),
) -> Result<(), UpdateError> {
    Err(UpdateError::NotInstallable(releases_url()))
}

/// `timeout`: for the whole request. Without one, only silence ends it.
fn client(timeout: Option<Duration>) -> Result<reqwest::Client, UpdateError> {
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(tls()?)
        .user_agent(concat!("gigapair/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30));
    if let Some(t) = timeout {
        builder = builder.timeout(t);
    }
    builder.build().map_err(network)
}

fn tls() -> Result<rustls::ClientConfig, UpdateError> {
    // The same TLS stack iroh already uses (rustls with ring and the
    // Mozilla roots), set up here rather than through a process-wide
    // default provider.
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| UpdateError::Network(e.to_string()))?
    .with_root_certificates(rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    })
    .with_no_client_auth())
}

async fn fetch_releases() -> Result<Vec<GhRelease>, UpdateError> {
    let response = client(Some(Duration::from_secs(15)))?
        .get(api_url())
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(network)?;
    let status = response.status();
    if !status.is_success() {
        return Err(UpdateError::Status {
            status: status.as_u16(),
            url: releases_url(),
        });
    }
    let body = response.text().await.map_err(network)?;
    serde_json::from_str(&body).map_err(|e| UpdateError::Parse {
        error: e.to_string(),
        url: releases_url(),
    })
}

fn api_url() -> String {
    let repo = REPOSITORY
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/');
    format!("https://api.github.com/repos/{repo}/releases?per_page=30")
}

fn network(e: reqwest::Error) -> UpdateError {
    UpdateError::Network(causes(&e))
}

/// reqwest's own message is only the outermost error ("error sending
/// request"); the cause (DNS, TLS, timeout) is in its sources.
fn causes(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        source = s.source();
    }
    msg
}

/// The newest published release after `current`. Someone on a stable
/// version is only told about stable releases; someone on a pre-release
/// (a beta) about both.
fn pick_newer<'a>(
    current: &str,
    releases: &'a [GhRelease],
) -> Option<(semver::Version, &'a GhRelease)> {
    let current = semver::Version::parse(current).ok()?;
    let stable_only = current.pre.is_empty();
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = semver::Version::parse(r.tag_name.trim_start_matches('v')).ok()?;
            let skip = stable_only && is_prerelease(&version, r);
            (version > current && !skip).then_some((version, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
}

fn is_prerelease(version: &semver::Version, r: &GhRelease) -> bool {
    r.prerelease || !version.pre.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, prerelease: bool, draft: bool) -> GhRelease {
        GhRelease {
            tag_name: tag.into(),
            html_url: format!("https://example.com/{tag}"),
            draft,
            prerelease,
            assets: Vec::new(),
        }
    }

    fn newer(current: &str, list: &[GhRelease]) -> Option<String> {
        pick_newer(current, list).map(|(v, _)| v.to_string())
    }

    #[test]
    fn newest_beta_for_a_beta() {
        let list = [
            rel("v0.1.0-beta.5", true, false),
            rel("v0.1.0-beta.4", true, false),
            rel("v0.1.0-beta.10", true, false),
        ];
        // Numeric pre-release parts compare as numbers: 10 > 5.
        assert_eq!(newer("0.1.0-beta.4", &list), Some("0.1.0-beta.10".into()));
    }

    #[test]
    fn nothing_newer() {
        let list = [
            rel("v0.1.0-beta.4", true, false),
            rel("v0.1.0-beta.3", true, false),
        ];
        assert_eq!(newer("0.1.0-beta.4", &list), None);
    }

    #[test]
    fn stable_after_beta() {
        let list = [
            rel("v0.1.0", false, false),
            rel("v0.1.0-beta.5", true, false),
        ];
        assert_eq!(newer("0.1.0-beta.4", &list), Some("0.1.0".into()));
    }

    #[test]
    fn stable_users_skip_prereleases() {
        let list = [
            rel("v0.3.0-beta.1", true, false),
            rel("v0.2.1", false, false),
            // Marked as a pre-release on GitHub without a semver suffix.
            rel("v0.4.0", true, false),
        ];
        assert_eq!(newer("0.2.0", &list), Some("0.2.1".into()));
    }

    #[test]
    fn drafts_and_odd_tags_are_ignored() {
        let list = [
            rel("v9.0.0", false, true),
            rel("nightly", false, false),
            rel("0.2.0", false, false),
        ];
        assert_eq!(newer("0.1.0", &list), Some("0.2.0".into()));
    }

    #[test]
    fn reads_githubs_json() {
        let body = r#"[{"tag_name":"v0.1.0-beta.5","html_url":"https://github.com/o/r/releases/tag/v0.1.0-beta.5","draft":false,"prerelease":true,"assets":[]}]"#;
        let list: Vec<GhRelease> = serde_json::from_str(body).unwrap();
        let r = pick_newer("0.1.0-beta.4", &list).unwrap();
        assert_eq!(r.0.to_string(), "0.1.0-beta.5");
        assert!(is_prerelease(&r.0, r.1));
        assert!(r.1.html_url.ends_with("v0.1.0-beta.5"));
        assert!(r.1.installer().is_none(), "no files, nothing to install");
    }

    #[test]
    fn api_url_comes_from_the_repository() {
        assert!(api_url().starts_with("https://api.github.com/repos/"));
        assert!(api_url().ends_with("/releases?per_page=30"));
        assert!(!api_url().contains("github.com/repos/https"));
    }

    #[test]
    fn installer_needs_a_hash() {
        let hash = "AB".repeat(32);
        let with = |name: &str, digest: Option<String>, size: u64| GhRelease {
            assets: vec![GhAsset {
                name: name.into(),
                browser_download_url: "u".into(),
                size,
                digest,
            }],
            ..rel("v1.0.0", false, false)
        };
        let good = Some(format!("sha256:{hash}"));
        let r = with(INSTALLER, good.clone(), 10);
        assert_eq!(r.installer().map(|(_, h)| h), Some(hash.to_lowercase()));
        assert!(with("other.msi", good.clone(), 10).installer().is_none());
        assert!(with(INSTALLER, None, 10).installer().is_none());
        assert!(
            with(INSTALLER, Some("md5:x".into()), 10)
                .installer()
                .is_none()
        );
        assert!(with(INSTALLER, good, u64::MAX).installer().is_none());
    }

    /// Only the published file passes: same size and same SHA-256.
    #[tokio::test]
    async fn only_the_published_file_is_kept() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let _ = s.read(&mut [0u8; 2048]).await;
                let _ = s
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc",
                    )
                    .await;
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.msi");
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        for (size, hash, ok) in [
            (3, abc, true),
            (3, "00", false),
            (2, abc, false),
            (4, abc, false),
        ] {
            let request = reqwest::Client::builder()
                .no_proxy()
                .tls_backend_preconfigured(tls().unwrap())
                .build()
                .unwrap()
                .get(&url);
            let response = request.send().await.unwrap();
            let kept = save_checked(response, &path, size, hash).await;
            assert_eq!(kept.ok(), Some(ok), "{size} {hash}");
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    }
}
