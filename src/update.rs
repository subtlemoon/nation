//! Self-updates from GitHub Releases.
//!
//! On startup (and every few hours) a background thread asks GitHub for the latest release. If it's
//! newer than this build, the installer (`nation_<version>_x64-setup.exe`) is downloaded to a temp
//! folder and checked against the size and SHA-256 digest GitHub reports. The app then shows
//! "Update ready"; clicking it saves, runs the installer in passive mode with `/NS` (no new
//! shortcuts) and `/R` (relaunch Nation when done), and quits.
//!
//! Network access goes through Windows' built-in `curl.exe`, so no HTTP/TLS code lives in Nation
//! and nothing extra stays in memory between checks. Copies that weren't installed with the
//! installer (no `uninstall.exe` next to them) only get a link to the release page.

use eframe::egui;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REPO: &str = "subtlemoon/nation";
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    /// A newer version exists but this copy can't install it (not installed via the installer).
    Available { version: String, page: String },
    Downloading { version: String },
    Ready { version: String, installer: PathBuf },
    Failed(String),
}

#[derive(Clone)]
pub struct Updater {
    status: Arc<Mutex<Status>>,
    busy: Arc<Mutex<bool>>,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// True when running from an installed copy (the installer puts `uninstall.exe` next to the app).
pub fn is_installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("uninstall.exe").exists()))
        .unwrap_or(false)
}

fn download_dir() -> PathBuf {
    std::env::temp_dir().join("nation-update")
}

/// "v1.2.3" → [1, 2, 3]; anything after a '-' or '+' (pre-release/build) is ignored.
fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|x| x.parse().unwrap_or(0))
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_version(latest), parse_version(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

fn curl() -> Command {
    let mut c = Command::new("curl.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: don't flash a console window
    }
    c.args(["--fail", "--silent", "--show-error", "--location", "--max-time", "600"]);
    c.args(["--user-agent", "nation-updater"]);
    c
}

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(serde::Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// e.g. "sha256:ab12…" (GitHub provides this for release assets).
    #[serde(default)]
    digest: Option<String>,
}

fn fetch_latest() -> Result<Release, String> {
    // NATION_UPDATE_URL lets a test point the updater at a local file:// manifest (only file://).
    let url = std::env::var("NATION_UPDATE_URL")
        .ok()
        .filter(|u| u.starts_with("file:///"))
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"));
    let out = curl()
        .args(["--header", "Accept: application/vnd.github+json", &url])
        .output()
        .map_err(|e| format!("couldn't run curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("unexpected response from GitHub: {e}"))
}

fn sha256_file(path: &PathBuf) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn download(asset: &Asset, version: &str) -> Result<PathBuf, String> {
    let dir = download_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("nation_{version}_x64-setup.exe"));
    let part = dest.with_extension("part");
    let out = curl()
        .args(["--output"])
        .arg(&part)
        .arg(&asset.browser_download_url)
        .output()
        .map_err(|e| format!("couldn't run curl: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(format!("download failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len != asset.size {
        let _ = std::fs::remove_file(&part);
        return Err(format!("download was {len} bytes, expected {}", asset.size));
    }
    if let Some(expected) = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
        let got = sha256_file(&part).map_err(|e| e.to_string())?;
        if !got.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&part);
            return Err("downloaded installer failed its checksum".into());
        }
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

impl Updater {
    /// Starts the background checker: shortly after launch, then every few hours.
    pub fn start(ctx: egui::Context) -> Self {
        // Installers from earlier updates are no longer needed once we're running.
        let _ = std::fs::remove_dir_all(download_dir());
        let up = Updater { status: Arc::new(Mutex::new(Status::Idle)), busy: Arc::new(Mutex::new(false)) };
        let bg = up.clone();
        std::thread::Builder::new()
            .name("updater".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                loop {
                    bg.run_check(&ctx);
                    std::thread::sleep(CHECK_EVERY);
                }
            })
            .ok();
        up
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or(Status::Idle)
    }

    fn set(&self, ctx: &egui::Context, s: Status) {
        if let Ok(mut g) = self.status.lock() {
            *g = s;
        }
        ctx.request_repaint();
    }

    /// "Check for updates" from the UI.
    pub fn check_now(&self, ctx: &egui::Context) {
        let me = self.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || me.run_check(&ctx));
    }

    fn run_check(&self, ctx: &egui::Context) {
        {
            let Ok(mut busy) = self.busy.lock() else { return };
            if *busy {
                return;
            }
            *busy = true;
        }
        // Keep a finished download instead of fetching it again.
        if !matches!(self.status(), Status::Ready { .. }) {
            self.set(ctx, Status::Checking);
            let result = self.check_and_download(ctx);
            match result {
                Ok(s) => self.set(ctx, s),
                Err(e) => self.set(ctx, Status::Failed(e)),
            }
        }
        if let Ok(mut busy) = self.busy.lock() {
            *busy = false;
        }
    }

    fn check_and_download(&self, ctx: &egui::Context) -> Result<Status, String> {
        let rel = fetch_latest()?;
        let latest = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
        if rel.draft || rel.prerelease || !is_newer(&latest, current_version()) {
            return Ok(Status::UpToDate);
        }
        if !is_installed() {
            return Ok(Status::Available { version: latest, page: rel.html_url });
        }
        let asset = rel
            .assets
            .iter()
            .find(|a| a.name.ends_with("-setup.exe"))
            .ok_or("the latest release has no installer")?;
        self.set(ctx, Status::Downloading { version: latest.clone() });
        let installer = download(asset, &latest)?;
        Ok(Status::Ready { version: latest, installer })
    }

    /// Run the downloaded installer: passive (progress bar only), no shortcuts, relaunch after.
    /// The caller saves and closes the app right after this returns `true`.
    pub fn install(&self) -> bool {
        let Status::Ready { installer, .. } = self.status() else { return false };
        Command::new(&installer).args(["/P", "/R", "/NS"]).spawn().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.99.99"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.1"));
        assert!(!is_newer("0.3.0-beta.1", "0.3.0"));
    }
}
