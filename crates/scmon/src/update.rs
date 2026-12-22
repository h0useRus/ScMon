//! Updates from GitHub releases, as in the Gobloon apps. The release channel takes final
//! releases only (GitHub's "latest release" is never a pre-release), the alpha channel the
//! newest build of `dev` too; either only when newer than this build. ScMon and ScCoPilot ship
//! together, so one update brings both:
//! - installed (Windows): the new installer runs silently, closes both apps and starts ScMon;
//! - portable (Windows): the files the zip lists are swapped (never `settings.toml`, the
//!   copy's settings) and ScMon restarts;
//! - AppImage (Linux): the file is replaced and started again.
//!
//! Downloads are checked against the SHA-256 digest GitHub keeps for every release asset. When
//! GitHub's API refuses (60 requests an hour per address without an account), the release
//! pages and their assets pages tell the versions and digests instead.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use eframe::egui::{self, RichText};
use gob_i18n::I18n;
use sc_ui::{MUTED, OK, WARN, icon};
use scmon_model::UpdateChannel;
use semver::Version;
use serde::{Deserialize, Serialize};

const LATEST: &str = "https://api.github.com/repos/h0useRus/ScMon/releases/latest";
/// The newest releases, alpha builds included (newest first).
const RECENT: &str = "https://api.github.com/repos/h0useRus/ScMon/releases?per_page=30";
/// The release pages, read when the API refuses: `/latest` redirects to the latest final
/// release's tag, `.atom` lists the newest releases (10), `/download/<tag>/<file>` serves an
/// asset.
const PAGES: &str = "https://github.com/h0useRus/ScMon/releases";
/// The release files are `ScMon-<version><suffix>`; the portable zip holds a `ScMon` folder.
const NAME: &str = "ScMon";
/// The restarted copy waits for the old process (`--wait-pid <pid>`) before the
/// single-instance check, which would otherwise hand over to the old window.
pub const WAIT_PID: &str = "--wait-pid";
/// Renamed running exe of a portable update, removed on the next start.
const OLD_SUFFIX: &str = "old";

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize, Clone)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    /// `sha256:<hex>`; missing on assets uploaded before GitHub kept digests.
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Clone)]
pub struct Release {
    pub version: Version,
    asset: GhAsset,
}

/// A downloaded update, ready to be applied (the app exits for it).
pub enum Prepared {
    /// The new installer (installed copies) or AppImage.
    Installer(PathBuf),
    /// The unpacked portable folder.
    Portable(PathBuf),
}

enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Version),
    Failed(String),
}

enum Done {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<Prepared, String>),
}

pub struct Updater {
    state: State,
    job: Option<Receiver<Done>>,
    /// Download and apply a found update without asking (the check on start).
    auto: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            state: State::Idle,
            job: None,
            auto: false,
        }
    }
}

/// Debug builds never update themselves (their exe is the developer's build).
pub fn enabled() -> bool {
    !cfg!(debug_assertions)
}

/// Managed by the system's installer (Windows: the setup's uninstaller is next to the exe;
/// Linux: started from an AppImage).
fn installed() -> bool {
    exe_dir().is_some_and(|d| crate::platform::installed_copy(&d))
}

/// Where a portable update moves a file it replaces (a running exe can be renamed, not
/// overwritten).
fn aside(file: &Path) -> PathBuf {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    file.with_file_name(format!("{name}.{OLD_SUFFIX}"))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

impl Updater {
    /// Asks GitHub for the newest release of `which` in the background. `auto`: install it
    /// right away.
    pub fn check(&mut self, ctx: &egui::Context, auto: bool, which: UpdateChannel) {
        if self.job.is_some() {
            return;
        }
        self.auto = auto;
        self.state = State::Checking;
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Done::Checked(latest(which)));
            ctx.request_repaint();
        });
        self.job = Some(rx);
    }

    /// The channel changed: what the last check found was for the other channel, and a check
    /// still running for it is dropped. A running download goes on.
    pub fn forget(&mut self) {
        if matches!(self.state, State::Downloading(_)) {
            return;
        }
        self.job = None;
        self.auto = false;
        self.state = State::Idle;
    }

    /// A newer version was found and waits for the user (the Status page says so).
    pub fn available(&self) -> Option<&Version> {
        match &self.state {
            State::Available(r) => Some(&r.version),
            State::Downloading(v) => Some(v),
            _ => None,
        }
    }

    fn download(&mut self, ctx: &egui::Context) {
        let State::Available(release) = &self.state else {
            return;
        };
        let release = release.clone();
        log::info!("update: downloading {}", release.asset.name);
        self.state = State::Downloading(release.version.clone());
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Done::Downloaded(prepare(&release)));
            ctx.request_repaint();
        });
        self.job = Some(rx);
    }

    /// Collects background work; returns an update to apply. Called every frame, also while
    /// the window is in the tray.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Prepared> {
        let done = self.job.as_ref()?.try_recv().ok()?;
        self.job = None;
        match done {
            Done::Checked(Ok(Some(release))) => {
                log::info!("update: version {} is available", release.version);
                self.state = State::Available(release);
                if self.auto && enabled() {
                    self.download(ctx);
                }
                None
            }
            Done::Checked(Ok(None)) => {
                self.state = State::UpToDate;
                None
            }
            Done::Downloaded(Ok(prepared)) => {
                self.state = State::Idle;
                Some(prepared)
            }
            Done::Checked(Err(e)) | Done::Downloaded(Err(e)) => {
                log::warn!("update: {e}");
                self.state = State::Failed(e);
                None
            }
        }
    }

    /// A failed update (the installer could not start, a file could not be swapped).
    pub fn failed(&mut self, e: String) {
        log::warn!("update: {e}");
        self.state = State::Failed(e);
    }

    /// The status line and the button (check, or update now) of the General page.
    pub fn ui(&mut self, ui: &mut egui::Ui, i18n: &I18n, which: UpdateChannel) {
        let busy = self.job.is_some();
        ui.horizontal(|ui| {
            if busy {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            } else if matches!(self.state, State::Available(_)) {
                let install = ui
                    .add_enabled(
                        enabled(),
                        egui::Button::new(
                            RichText::new(format!(
                                "{}  {}",
                                icon::DOWNLOAD_SIMPLE,
                                i18n.tr("update-install")
                            ))
                            .strong(),
                        )
                        .fill(sc_ui::ACCENT.gamma_multiply(0.85)),
                    )
                    .on_disabled_hover_text(i18n.tr("update-debug"));
                if install.clicked() {
                    self.auto = false;
                    self.download(ui.ctx());
                }
            } else if ui
                .button(format!(
                    "{}  {}",
                    icon::ARROWS_CLOCKWISE,
                    i18n.tr("update-check")
                ))
                .clicked()
            {
                self.check(ui.ctx(), false, which);
            }
            let status = match &self.state {
                State::Idle => None,
                State::Checking => Some(
                    RichText::new(format!(
                        "{}  {}",
                        icon::HOURGLASS,
                        i18n.tr("update-checking")
                    ))
                    .color(MUTED),
                ),
                State::Downloading(v) => Some(
                    RichText::new(format!(
                        "{}  {}",
                        icon::HOURGLASS,
                        i18n.trf("update-downloading", &[("version", v.to_string().into())])
                    ))
                    .color(MUTED),
                ),
                State::UpToDate => Some(
                    RichText::new(format!(
                        "{}  {}",
                        icon::CHECK_CIRCLE,
                        i18n.tr("update-latest")
                    ))
                    .color(OK),
                ),
                State::Available(r) => Some(
                    RichText::new(format!(
                        "{}  {}",
                        icon::GIFT,
                        i18n.trf(
                            "update-available",
                            &[("version", r.version.to_string().into())]
                        )
                    ))
                    .strong(),
                ),
                State::Failed(_) => Some(
                    RichText::new(format!("{}  {}", icon::WARNING, i18n.tr("update-error")))
                        .color(WARN),
                ),
            };
            if let Some(text) = status {
                let r = ui.label(text);
                if let State::Failed(e) = &self.state {
                    r.on_hover_text(e);
                }
            }
        });
    }
}

/// The HTTP client for GitHub. A generic user agent: nothing about the user is sent.
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent(format!("ScMon/{}", crate::VERSION))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent()
}

/// The newest release of `which` when it is newer than this build and has the file this copy
/// updates from (installer, portable zip or AppImage).
fn latest(which: UpdateChannel) -> Result<Option<Release>, String> {
    let Some(suffix) = crate::platform::update_asset(installed()) else {
        return Ok(None);
    };
    let current = Version::parse(crate::VERSION).map_err(|e| format!("own version: {e}"))?;
    let api = || -> Result<Vec<GhRelease>, ureq::Error> {
        let get = |url: &str| {
            agent()
                .get(url)
                .header("Accept", "application/vnd.github+json")
                .call()
        };
        Ok(match which {
            UpdateChannel::Release => vec![get(LATEST)?.body_mut().read_json()?],
            UpdateChannel::Alpha => get(RECENT)?.body_mut().read_json()?,
        })
    };
    match api() {
        Ok(releases) => Ok(newest(releases, &current, suffix, which)),
        // No final release yet: nothing to update to.
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        // GitHub refused (403/429: the request limit; the pages have none) or failed (5xx).
        // Network errors stay what they are: the pages would fail again, slowly.
        Err(e @ ureq::Error::StatusCode(403 | 429 | 500..=599)) => {
            log::debug!("update: GitHub API: {e}; reading the release pages");
            from_pages(which, &current, suffix).map_err(|p| format!("{e}; release pages: {p}"))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// [`latest`] from the release pages, which have no request limit: the tags they name, newest
/// first, each looked up on its assets page for the file and its SHA-256 digest.
fn from_pages(
    which: UpdateChannel,
    current: &Version,
    suffix: &str,
) -> Result<Option<Release>, String> {
    use ureq::ResponseExt;
    let get = |url: &str| agent().get(url).call();
    let tags = match which {
        UpdateChannel::Release => {
            let page = match get(&format!("{PAGES}/latest")) {
                Ok(page) => page,
                Err(ureq::Error::StatusCode(404)) => return Ok(None),
                Err(e) => return Err(e.to_string()),
            };
            let uri = page.get_uri().to_string();
            // No final release yet: `/latest` stays on the release list.
            tag_in(&uri).into_iter().collect()
        }
        UpdateChannel::Alpha => feed_tags(
            &get(&format!("{PAGES}.atom"))
                .map_err(|e| e.to_string())?
                .body_mut()
                .read_to_string()
                .map_err(|e| e.to_string())?,
        ),
    };
    let mut found: Vec<(Version, String)> = tags
        .into_iter()
        .filter_map(|tag| Some((Version::parse(tag.trim_start_matches('v')).ok()?, tag)))
        .filter(|(v, _)| *v > *current && (which == UpdateChannel::Alpha || v.pre.is_empty()))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    for (version, tag) in found {
        let name = format!("{NAME}-{version}{suffix}");
        let page = match get(&format!("{PAGES}/expanded_assets/{tag}")) {
            Ok(mut page) => page
                .body_mut()
                .read_to_string()
                .map_err(|e| e.to_string())?,
            Err(ureq::Error::StatusCode(404)) => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        if !page.contains(&format!("/download/{tag}/{name}\"")) {
            log::debug!("update: release {version} has no {name} (yet)");
            continue;
        }
        // Never an update without its digest.
        let Some(digest) = page_digest(&page, &name) else {
            log::warn!("update: release {version} shows no SHA-256 digest of {name}");
            continue;
        };
        let asset = GhAsset {
            browser_download_url: format!("{PAGES}/download/{tag}/{name}"),
            name,
            digest: Some(format!("sha256:{digest}")),
        };
        return Ok(Some(Release { version, asset }));
    }
    Ok(None)
}

/// The tag in a release page's address (`.../releases/tag/v1.1.0`).
fn tag_in(text: &str) -> Option<String> {
    tag_at(text.split("/releases/tag/").nth(1)?)
}

/// The tag at the start of `text`, up to the end of the address it is in.
fn tag_at(text: &str) -> Option<String> {
    let tag: String = text
        .chars()
        .take_while(|c| !matches!(c, '"' | '<' | '?' | '#' | '/') && !c.is_whitespace())
        .collect();
    (!tag.is_empty()).then_some(tag)
}

/// The tags an Atom feed of releases links to, in its order (newest first), each once.
fn feed_tags(feed: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in feed.split("/releases/tag/").skip(1).filter_map(tag_at) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// The SHA-256 digest (hex) a release's assets page shows for file `name`: in the element whose
/// label ends with the name (`aria-label="Copy to clipboard digest for <name>"`).
fn page_digest(page: &str, name: &str) -> Option<String> {
    let at = page.find(&format!("digest for {name}\""))?;
    let start = page[..at].rfind('<')?;
    let end = at + page[at..].find('>')?;
    page[start..end].split("sha256:").skip(1).find_map(|part| {
        let hex = part.get(..64)?;
        hex.chars()
            .all(|c| c.is_ascii_hexdigit())
            .then(|| hex.to_string())
    })
}

/// The newest of `releases` that `which` takes, newer than `current`, with its file. Final
/// releases only on the release channel; on the alpha channel alpha builds too (semver puts
/// `1.0.1-alpha.5` after `1.0.0` and before `1.0.1`). A release without the file (still
/// uploading, or a build that failed) is passed over for the next newest that has it.
fn newest(
    releases: Vec<GhRelease>,
    current: &Version,
    suffix: &str,
    which: UpdateChannel,
) -> Option<Release> {
    releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(r.tag_name.trim_start_matches('v')).ok()?;
            let alpha = r.prerelease || !version.pre.is_empty();
            if (alpha && which != UpdateChannel::Alpha) || version <= *current {
                return None;
            }
            let asset = r.assets.into_iter().find(|a| a.name.ends_with(suffix));
            if asset.is_none() {
                log::debug!("update: release {version} has no *{suffix} (yet)");
            }
            Some((version, asset?))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, asset)| Release { version, asset })
}

/// Downloads (and for portable copies unpacks) the update into a temporary folder.
fn prepare(release: &Release) -> Result<Prepared, String> {
    let dir = std::env::temp_dir().join(format!("{NAME}-update-{}", release.version));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let bytes = agent()
        .get(&release.asset.browser_download_url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(300 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    // Never an update without its digest (as on the release pages).
    let Some(digest) = release
        .asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
    else {
        return Err(format!("{}: no SHA-256 digest", release.asset.name));
    };
    let got = sha256_hex(&bytes);
    if !got.eq_ignore_ascii_case(digest) {
        return Err(format!(
            "{}: SHA-256 {got}, expected {digest}",
            release.asset.name
        ));
    }
    let file = dir.join(&release.asset.name);
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    if release.asset.name.ends_with(".zip") {
        let out = dir.join("unpacked");
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        unpack_zip(&file, &out)?;
        let root = out.join(NAME);
        let root = if root.is_dir() { root } else { out };
        check_portable(&root)?;
        Ok(Prepared::Portable(root))
    } else {
        Ok(Prepared::Installer(file))
    }
}

/// An unpacked portable version is complete: it has the exe, lists it and has every file it
/// lists.
fn check_portable(root: &Path) -> Result<(), String> {
    let exe = crate::platform::EXE_NAME;
    if !root.join(exe).exists() {
        return Err(format!("the portable zip has no {exe}"));
    }
    let files = new_files(root)?;
    if !files.iter().any(|n| same_name(n, Path::new(exe))) {
        return Err(format!("the portable zip's {MANIFEST} has no {exe}"));
    }
    if let Some(missing) = files.iter().find(|n| !root.join(n).is_file()) {
        return Err(format!("the portable zip has no {}", missing.display()));
    }
    Ok(())
}

/// Unpacks a zip into `to`, refusing entries that would land outside it.
fn unpack_zip(zip: &Path, to: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("zip: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("zip: {e}"))?;
        let Some(name) = entry.enclosed_name() else {
            return Err(format!(
                "zip: unsafe path {}",
                String::from_utf8_lossy(entry.name_raw())
            ));
        };
        let path = to.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out =
            std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Starts the update; the caller exits right after. Installed: the new installer runs
/// silently (UAC prompt) and starts ScMon again; AppImage: the file is replaced and started.
/// Portable: the files are swapped and the new exe starts.
pub fn apply(prepared: &Prepared) -> Result<(), String> {
    match prepared {
        Prepared::Installer(setup) => {
            log::info!("update: running {}", setup.display());
            crate::platform::run_installer(setup)
        }
        Prepared::Portable(new) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("no exe folder")?.to_path_buf();
            copy_portable(new, &dir)?;
            log::info!("update: portable files replaced, restarting");
            std::process::Command::new(dir.join(crate::platform::EXE_NAME))
                .arg(WAIT_PID)
                .arg(std::process::id().to_string())
                .spawn()
                .map(drop)
                .map_err(|e| e.to_string())
        }
    }
}

/// The list of a portable version's files (paths relative to the exe's folder, `/` between
/// folders), next to the exe: what an update replaces, and what it removes when the new
/// version no longer has it. release.yml writes it into the portable zip.
const MANIFEST: &str = "files.gob";

#[derive(Deserialize, Serialize)]
struct Manifest {
    files: Vec<String>,
}

/// What the last portable update renamed aside (paths of the `.old` files), so [`cleanup`]
/// finds them in any folder.
const ASIDE: &str = "update-aside.gob";

/// The user's own files next to the exe: an update never writes, moves or removes them, also
/// when a manifest names them. `settings.toml` (it also makes the copy portable), its
/// backups and the log.
fn kept(name: &Path) -> bool {
    let name = name.to_string_lossy().to_lowercase();
    !name.contains('/') && (name.starts_with("settings.") || name.ends_with(".log"))
}

/// The paths a list file (`files = [...]`) names; `None` when there is no such file.
fn read_list(file: &Path) -> Result<Option<Vec<PathBuf>>, String> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Ok(None);
    };
    let what = file.file_name().unwrap_or_default().to_string_lossy();
    let list: Manifest = toml::from_str(&text).map_err(|e| format!("{what}: {e}"))?;
    let mut names: Vec<PathBuf> = Vec::new();
    for name in &list.files {
        // Only plain relative paths below the folder, the same on every system: nothing outside
        // it is ever touched (no "..", roots, drives or `\`).
        if !name.split('/').all(|part| {
            !part.is_empty() && part != "." && part != ".." && !part.contains([':', '\\'])
        }) {
            return Err(format!("{what}: bad path {name:?}"));
        }
        let path = PathBuf::from(name);
        if !kept(&path) && !names.iter().any(|n| same_name(n, &path)) {
            names.push(path);
        }
    }
    Ok(Some(names))
}

/// The files `dir`'s manifest lists (the manifest itself included); `None` without a manifest.
fn manifest(dir: &Path) -> Result<Option<Vec<PathBuf>>, String> {
    let Some(mut names) = read_list(&dir.join(MANIFEST))? else {
        return Ok(None);
    };
    let suffix = format!(".{OLD_SUFFIX}");
    // Set-aside names belong to the update itself.
    if let Some(name) = names
        .iter()
        .find(|n| n.to_string_lossy().ends_with(&suffix))
    {
        return Err(format!("{MANIFEST}: bad path {:?}", name.display()));
    }
    if !names.iter().any(|n| same_name(n, Path::new(MANIFEST))) {
        names.push(PathBuf::from(MANIFEST));
    }
    Ok(Some(names))
}

/// File names compare without case, as Windows does.
fn same_name(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// The files of the new version: its manifest, or (without one) every file next to its exe
/// but the user's own ([`kept`]).
fn new_files(from: &Path) -> Result<Vec<PathBuf>, String> {
    if let Some(names) = manifest(from)? {
        return Ok(names);
    }
    let mut names = Vec::new();
    for entry in std::fs::read_dir(from)
        .map_err(|e| format!("{}: {e}", from.display()))?
        .flatten()
    {
        let name = PathBuf::from(entry.file_name());
        if entry.path().is_file() && !kept(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// Copies the new version's files over the old ones and removes the old version's files the
/// new one no longer lists. Each old file is renamed aside first (a running exe, also a
/// running ScCoPilot, can be renamed, not overwritten) and removed by [`cleanup`] on the next
/// start. All or nothing: when a file fails, every file and folder is put back as it was.
fn copy_portable(from: &Path, to: &Path) -> Result<(), String> {
    copy_portable_with(from, to, |a, b| std::fs::copy(a, b).map(drop))
}

fn copy_portable_with(
    from: &Path,
    to: &Path,
    copy: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let names = new_files(from)?;
    // A broken old manifest only means nothing is removed.
    let gone: Vec<PathBuf> = manifest(to)
        .ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter(|n| !names.iter().any(|m| same_name(m, n)) && to.join(n).is_file())
        .collect();
    let mut undo = Undo::default();
    let mut failed = None;
    for (name, replace) in names
        .iter()
        .map(|n| (n, true))
        .chain(gone.iter().map(|n| (n, false)))
    {
        let target = to.join(name);
        let step = undo.step(to, &target).and_then(|()| {
            if replace {
                copy(&from.join(name), &target)
            } else {
                Ok(())
            }
        });
        if let Err(e) = step {
            failed = Some(format!("{}: {e}", name.display()));
            break;
        }
    }
    if let Some(e) = failed {
        undo.run();
        return Err(e);
    }
    // What an earlier cleanup could not remove stays listed with what this update set aside.
    let mut set_aside: Vec<String> = read_list(&to.join(ASIDE))
        .ok()
        .flatten()
        .unwrap_or_default()
        .iter()
        .map(|a| a.to_string_lossy().replace('\\', "/"))
        .collect();
    for a in undo
        .files
        .iter()
        .filter_map(|(_, a)| a.as_ref()?.strip_prefix(to).ok())
        .map(|a| a.to_string_lossy().replace('\\', "/"))
    {
        if !set_aside.contains(&a) {
            set_aside.push(a);
        }
    }
    let list = toml::to_string(&Manifest { files: set_aside }).unwrap_or_default();
    let _ = std::fs::write(to.join(ASIDE), list);
    Ok(())
}

/// What a portable update changed so far, to put it back when a file fails.
#[derive(Default)]
struct Undo {
    /// Files written or set aside, with where their old version went.
    files: Vec<(PathBuf, Option<PathBuf>)>,
    /// Folders made for new files, outer ones first.
    folders: Vec<PathBuf>,
}

impl Undo {
    /// Makes `target`'s missing folders below `to` and renames an existing `target` to its
    /// `.old` name, remembering both.
    fn step(&mut self, to: &Path, target: &Path) -> std::io::Result<()> {
        if let Some(parent) = target.parent() {
            let mut missing: Vec<&Path> = parent
                .ancestors()
                .take_while(|a| *a != to && !a.exists())
                .collect();
            missing.reverse();
            for folder in missing {
                std::fs::create_dir(folder)?;
                self.folders.push(folder.to_path_buf());
            }
        }
        let moved = if target.exists() {
            // The `.old` of an earlier update may still be in use (that ScCoPilot still open):
            // then a numbered `.<n>.old` name, so the rename never has to replace it.
            let mut moved = aside(target);
            let mut n = 1;
            while moved.exists() && std::fs::remove_file(&moved).is_err() && n <= 9 {
                let name = target.file_name().unwrap_or_default().to_string_lossy();
                moved = target.with_file_name(format!("{name}.{n}.{OLD_SUFFIX}"));
                n += 1;
            }
            std::fs::rename(target, &moved)?;
            Some(moved)
        } else {
            None
        };
        self.files.push((target.to_path_buf(), moved));
        Ok(())
    }

    fn run(self) {
        for (target, moved) in self.files.into_iter().rev() {
            let _ = std::fs::remove_file(&target);
            if let Some(moved) = moved {
                let _ = std::fs::rename(moved, &target);
            }
        }
        for folder in self.folders.into_iter().rev() {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

/// Removes the files a portable update renamed aside, and the folders that leaves empty.
pub fn cleanup() {
    if let Some(dir) = exe_dir() {
        cleanup_in(&dir);
    }
}

fn cleanup_in(dir: &Path) {
    let list = dir.join(ASIDE);
    let Some(names) = read_list(&list).ok().flatten() else {
        return;
    };
    let suffix = format!(".{OLD_SUFFIX}");
    // A file still in use (the old ScCoPilot, still open) stays listed for the next start.
    let mut left = Vec::new();
    for name in names {
        if !name.to_string_lossy().ends_with(&suffix) {
            continue;
        }
        let file = dir.join(&name);
        if file.exists() && std::fs::remove_file(&file).is_err() {
            left.push(name.to_string_lossy().replace('\\', "/"));
            continue;
        }
        // Only folders left empty go, never the exe's folder itself.
        for folder in file.ancestors().skip(1) {
            if folder == dir || !folder.starts_with(dir) || std::fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
    if left.is_empty() {
        let _ = std::fs::remove_file(list);
    } else {
        let _ = std::fs::write(
            list,
            toml::to_string(&Manifest { files: left }).unwrap_or_default(),
        );
    }
}

/// `--wait-pid <pid>`: waits (at most 15 s) for the process this one replaces to exit.
pub fn wait_for_previous(args: &[String]) {
    let Some(pid) = args
        .iter()
        .position(|a| a == WAIT_PID)
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse::<u32>().ok())
    else {
        return;
    };
    crate::platform::wait_for_process(pid, Duration::from_secs(15));
}

#[cfg(test)]
mod tests;
