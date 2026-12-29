use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, ResourceId, Runtime, State, Url, WebviewWindow, ipc::Channel};
use tauri_plugin_http::reqwest;
use tauri_plugin_updater::{Update, UpdaterExt};
use tracing::{debug, error, info, warn};

use crate::{
    SentryState, error,
    error::{Error, ErrorKind, PassToSentry},
    secret,
    utils::{ENVIRONMENT, ORIGIN},
};

#[tracing::instrument]
#[tauri::command]
pub fn get_authorization_token() -> Option<String> {
    secret::get_authorization_token()
}

/// Sets the Exam Environment Authorization Token, after ensuring it is valid
// `new_authorization_token` is the secret itself - never record it as a span field.
// Keyring errors are already captured to Sentry in `secret`, so no `err` here.
#[tracing::instrument(skip(new_authorization_token))]
#[tauri::command]
pub fn set_authorization_token(new_authorization_token: String) -> Result<(), Error> {
    secret::set_authorization_token(&new_authorization_token)
}

#[tracing::instrument]
#[tauri::command]
pub fn remove_authorization_token() -> Result<(), Error> {
    secret::remove_authorization_token()
}

#[tracing::instrument(skip(app))]
#[tauri::command]
pub fn restart_app(app: AppHandle) {
    app.restart()
}

/// Records the id of the frontend's session replay, so backend errors captured
/// from here on are linked to the recording of the session that hit them.
#[tracing::instrument]
#[tauri::command]
pub fn set_replay_id(replay_id: Option<String>) {
    error::set_replay_id(replay_id);
}

/// Passes the error string to Sentry as a `Client` error, and flushes the Sentry client.
#[tracing::instrument(skip(sentry_state, app))]
#[tauri::command]
pub fn emit_to_sentry(error_str: String, sentry_state: State<SentryState>, app: AppHandle) {
    let error = Error::new(ErrorKind::Client, error_str, "Client error");
    let _ = error.capture().emit(&app);

    if let Some(client) = &sentry_state.client {
        client.flush(None);
    }
}

/// "node_id": "RE_kwDONN3_Oc4OnRwu",
/// "tag_name": "staging/0.5.3",
/// "target_commitish": "main",
/// "name": "v0.5.3/staging",
/// "draft": false,
/// "immutable": false,
/// "prerelease": true,
/// "created_at": "2025-09-05T11:30:13Z",
/// "updated_at": "2025-09-05T20:59:23Z",
/// "published_at": "2025-09-05T20:59:23Z",
#[derive(Deserialize, Debug)]
struct GitHubRelease {
    name: String,
    draft: bool,
    assets: Vec<GitHubReleaseAsset>,
}

#[derive(Deserialize, Debug)]
struct GitHubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    rid: ResourceId,
    current_version: String,
    version: String,
    date: Option<String>,
    body: Option<String>,
    raw_json: serde_json::Value,
}

/// Dynamically uses the api location to determine what environment the app release comes from.
///
/// Then, fetches the latest release for that environment from GitHub, and constructs update metadata from it.
// A failed update check is an expected, recoverable "no update right now" path
// (offline, timeout, 5xx, fallback exhausted), not a bug. Log the returned error
// at WARN so it lands in Sentry Logs for visibility but never becomes an issue.
#[tracing::instrument(skip(app, webview), err(level = "warn"))]
#[tauri::command]
pub async fn check<R: Runtime>(
    app: AppHandle<R>,
    webview: WebviewWindow<R>,
) -> Result<Option<Metadata>, Error> {
    let update = get_update(app).await?;

    // https://github.com/tauri-apps/plugins-workspace/blob/d3d290ab8a8913981a98e2eb7f2c5d4aba3bc36c/plugins/updater/src/commands.rs#L74
    if let Some(update) = update {
        let formatted_date = if let Some(date) = update.date {
            let formatted_date = date
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|e| {
                    error!(error = ?e, date = ?date, "failed to format update date as rfc3339");
                    Error::new(
                        ErrorKind::Serialization,
                        format!("failed to format date: {e}"),
                        "Unable to download latest update",
                    )
                })?;
            Some(formatted_date)
        } else {
            None
        };
        let metadata = Metadata {
            current_version: update.current_version.clone(),
            version: update.version.clone(),
            date: formatted_date,
            body: update.body.clone(),
            raw_json: update.raw_json.clone(),
            rid: webview.resources_table().add(update),
        };
        Ok(Some(metadata))
    } else {
        Ok(None)
    }
}

/// Progress of [`download_and_install`], mirroring the shape the updater plugin's
/// JS API used to emit so the frontend can render the same progress bar.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all_fields = "camelCase", tag = "event", content = "data")]
pub enum DownloadProgress {
    Started { content_length: Option<u64> },
    Progress { chunk_length: usize },
    Finished,
}

#[test]
fn download_progress_matches_frontend_events() {
    use serde_json::{json, to_value};

    assert_eq!(
        to_value(DownloadProgress::Started {
            content_length: Some(100),
        })
        .unwrap(),
        json!({"event": "Started", "data": {"contentLength": 100}})
    );
    assert_eq!(
        to_value(DownloadProgress::Progress { chunk_length: 25 }).unwrap(),
        json!({"event": "Progress", "data": {"chunkLength": 25}})
    );
    assert_eq!(
        to_value(DownloadProgress::Finished).unwrap(),
        json!({"event": "Finished"})
    );
}

/// Downloads and installs the update found by [`check`].
///
/// The updater plugin exposes this to JS directly, but then the failure is
/// produced inside the plugin and reaches the frontend as a bare string: no
/// status, no endpoint, and nothing captured. Driving it from here keeps the
/// report where the context is - the download url, the version, and the response
/// status are all in hand - and keeps to one capture per failure.
#[tracing::instrument(skip(webview, on_progress))]
#[tauri::command]
pub async fn download_and_install<R: Runtime>(
    webview: WebviewWindow<R>,
    rid: ResourceId,
    on_progress: Channel<DownloadProgress>,
) -> Result<(), Error> {
    let update = webview.resources_table().get::<Update>(rid).map_err(|e| {
        // The rid comes straight from `check`'s metadata, so a missing resource
        // means the frontend called this with a stale or fabricated id.
        error!(error = ?e, rid = ?rid, "no pending update for resource id");
        Error::new(
            ErrorKind::Request,
            format!("failed to get update resource {rid:?}: {e}"),
            "Unable to download the latest update",
        )
        .adopt_last_event_id()
    })?;

    let host = update
        .download_url
        .host_str()
        .unwrap_or("unknown")
        .to_string();
    let version = update.version.clone();
    debug!(%host, %version, "downloading update");

    let mut started = false;
    update
        .download_and_install(
            |chunk_length, content_length| {
                if !started {
                    started = true;
                    let _ = on_progress.send(DownloadProgress::Started { content_length });
                }
                let _ = on_progress.send(DownloadProgress::Progress { chunk_length });
            },
            || {
                let _ = on_progress.send(DownloadProgress::Finished);
            },
        )
        .await
        .map_err(|e| {
            error!(error = ?e, %host, %version, "failed to download and install update");
            Error::new(
                ErrorKind::Request,
                format!("failed to download and install update {version} from {host}: {e}"),
                "Unable to download the latest update",
            )
            .adopt_last_event_id()
        })?;

    info!(%version, "update installed");
    Ok(())
}

#[tracing::instrument]
async fn get_gh_latest_json() -> Result<Option<Url>, Error> {
    let client = reqwest::Client::new();
    let response = client
        .get("https://api.github.com/repos/freeCodeCamp/exam-env/releases")
        .header("User-Agent", "Exam-Environment")
        .header("Origin", ORIGIN)
        .send()
        .await
        .map_err(|e| {
            warn!(error = ?e, origin = ORIGIN, "failed to request releases");
            Error::new(
                ErrorKind::Request,
                format!("failed to request releases: {e}"),
                "Unable to fetch releases to check for updates",
            )
        })?
        .error_for_status()
        .map_err(|e| {
            warn!(error = ?e, status = ?e.status(), "releases request returned a non-success status");
            Error::new(
                ErrorKind::Request,
                format!("failed to request releases, non-200 status code: {e}"),
                "Unable to fetch releases to check for updates",
            )
        })?;

    let status = response.status();
    let body = response.text().await.map_err(|e| {
        warn!(error = ?e, %status, "failed to read releases response body");
        Error::new(
            ErrorKind::Request,
            format!("failed to read releases response body, status {status}: {e}"),
            "Unable to fetch releases to check for updates",
        )
    })?;

    let releases: Vec<GitHubRelease> = serde_json::from_str(&body).map_err(|e| {
        // The body snippet distinguishes an interstitial (Cloudflare page, HTML
        // redirect, truncated response) from an actual GitHub schema change.
        let snippet: String = body.chars().take(200).collect();
        warn!(
            error = ?e,
            %status,
            body_snippet = %snippet,
            body_len = body.len(),
            "failed to deserialize releases as json"
        );
        Error::new(
            ErrorKind::Serialization,
            format!("failed to deserialize releases as json, status {status}, body starts: {snippet:?}: {e}"),
            "Unable to fetch releases to check for updates",
        )
    })?;

    let release = match releases
        .iter()
        .find(|r| !r.draft && r.name.ends_with(&format!("/{ENVIRONMENT}")))
    {
        Some(release) => release,
        None => {
            info!(
                "no release found for environment {ENVIRONMENT} in last {} releases",
                releases.len()
            );
            return Ok(None);
        }
    };

    let assets = &release.assets;
    let asset = assets
        .iter()
        .find(|a| a.name == "latest.json")
        .ok_or_else(|| {
            error!(
                release = %release.name,
                assets = ?assets.iter().map(|a| &a.name).collect::<Vec<_>>(),
                "no latest.json asset in release"
            );
            Error::new(
                ErrorKind::Request,
                "failed to find latest.json asset in release".to_string(),
                "Unable to fetch releases to check for updates",
            )
        })?;

    let update_url = Url::parse(&asset.browser_download_url).map_err(|e| {
        error!(
            error = ?e,
            url = %asset.browser_download_url,
            release = %release.name,
            "failed to parse latest.json asset url"
        );
        Error::new(
            ErrorKind::Serialization,
            format!("failed to parse latest.json url: {e}"),
            "Unable to fetch release to check for updates",
        )
    })?;

    Ok(Some(update_url))
}

fn get_r2_latest_json() -> Result<Url, Error> {
    let raw_url =
        format!("https://exam-environment-downloads.freecodecamp.org/{ENVIRONMENT}/latest.json");
    let update_url = Url::parse(&raw_url).map_err(|e| {
        error!(error = ?e, url = %raw_url, environment = ENVIRONMENT, "failed to parse r2 latest.json url");
        Error::new(
            ErrorKind::Serialization,
            format!("failed to parse latest.json url: {e}"),
            "Unable to fetch release to check for updates",
        )
    })?;

    Ok(update_url)
}

/// Default to R2 update url. If that fails, fallback to GitHub Releases url
async fn get_update<R: Runtime>(app: AppHandle<R>) -> Result<Option<Update>, Error> {
    let r2_update_url = get_r2_latest_json()?;

    match try_update_url(&app, r2_update_url).await {
        Ok(update) => Ok(update),
        Err(e) => {
            // R2 failing then falling back to GitHub is an expected, recoverable
            // path, not an error worth a Sentry issue. Log at warn so it stays
            // out of the error-event stream.
            warn!(error = ?e, "error checking update from r2, falling back to GitHub");
            let gh_update_url = if let Some(url) = get_gh_latest_json().await? {
                url
            } else {
                return Ok(None);
            };

            try_update_url(&app, gh_update_url).await
        }
    }
}

async fn try_update_url<R: Runtime>(
    app: &AppHandle<R>,
    update_url: Url,
) -> Result<Option<Update>, Error> {
    let mut update_builder = app.updater_builder();

    if let Some(t) = tauri_plugin_updater::target() {
        debug!("detected target: {t}");
        if t == "windows-aarch64" {
            update_builder = update_builder.target("windows-x86_64");
        }
    }

    let host = update_url.host_str().unwrap_or("unknown").to_string();

    update_builder
        .endpoints(vec![update_url])
        .map_err(|e| {
            error!(error = ?e, %host, "failed to set updater endpoint");
            Error::new(
                ErrorKind::Request,
                format!("failed to create updater builder: {e}"),
                "Unable to download latest update",
            )
        })?
        .header("Origin", ORIGIN)
        .map_err(|e| {
            error!(error = ?e, origin = ORIGIN, "failed to add origin header to updater builder");
            Error::new(
                ErrorKind::Request,
                format!("failed to add origin header to updater builder: {e}"),
                "Unable to download latest update",
            )
        })?
        .build()
        .map_err(|e| {
            error!(error = ?e, %host, "failed to build updater");
            Error::new(
                ErrorKind::Request,
                format!("failed to build updater: {e}"),
                "Unable to download latest update",
            )
        })?
        .check()
        .await
        .map_err(|e| {
            warn!(error = ?e, %host, "failed to check for updates");
            Error::new(
                ErrorKind::Request,
                format!("failed to check for updates: {e}"),
                "Unable to download latest update",
            )
        })
}

#[cfg(target_os = "windows")]
fn has_visible_browser_window() -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
    };

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let len = GetWindowTextLengthW(hwnd);
            if len == 0 {
                return 1;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if copied > 0 {
                let title = OsString::from_wide(&buf[..copied as usize])
                    .to_string_lossy()
                    .to_lowercase();
                let browser_titles = [
                    "google chrome",
                    "microsoft edge",
                    "mozilla firefox",
                    "brave",
                    "opera",
                    "vivaldi",
                    "tor browser",
                ];
                if browser_titles
                    .iter()
                    .any(|&b| title == b || title.ends_with(&format!(" - {b}")) || title.ends_with(&format!(" — {b}")))
                {
                    let found = &mut *(lparam as *mut bool);
                    *found = true;
                    return 0;
                }
            }
            1
        }
    }

    let mut found = false;
    unsafe {
        EnumWindows(Some(enum_proc), &mut found as *mut bool as LPARAM);
    }
    found
}

#[cfg(target_os = "windows")]
fn has_visible_browser_window() -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
    };

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let len = GetWindowTextLengthW(hwnd);
            if len == 0 {
                return 1;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if copied > 0 {
                let title = OsString::from_wide(&buf[..copied as usize])
                    .to_string_lossy()
                    .to_lowercase();
                let browser_titles = [
                    "google chrome",
                    "microsoft edge",
                    "mozilla firefox",
                    "brave",
                    "opera",
                    "vivaldi",
                    "tor browser",
                ];
                if browser_titles
                    .iter()
                    .any(|&b| title == b || title.ends_with(&format!(" - {b}")) || title.ends_with(&format!(" — {b}")))
                {
                    let found = &mut *(lparam as *mut bool);
                    *found = true;
                    return 0;
                }
            }
            1
        }
    }

    let mut found = false;
    unsafe {
        EnumWindows(Some(enum_proc), &mut found as *mut bool as LPARAM);
    }
    found
}

#[tauri::command]
pub fn has_open_browser() -> bool {
    #[cfg(target_os = "windows")]
    {
        return has_visible_browser_window();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut sys = sysinfo::System::new().unwrap();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let browsers = ["chrome", "chromium", "firefox", "msedge", "brave", "opera", "vivaldi", "safari"];
        sys.processes().values().any(|p| {
            let name = p.name().to_string_lossy().to_lowercase();
            browsers.iter().any(|&b| name.contains(b))
        })
    }
}

fn get_recordings_dir() -> Result<std::path::PathBuf, String> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    let dir = std::path::PathBuf::from(home).join("exam-env").join("exam-recordings");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[cfg(target_os = "windows")]
pub fn find_windows_ffmpeg() -> String {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let app_ffmpeg = std::path::PathBuf::from(&local_app_data)
            .join("exam-env")
            .join("ffmpeg")
            .join("bin")
            .join("ffmpeg.exe");
        if app_ffmpeg.exists() {
            return app_ffmpeg.to_string_lossy().to_string();
        }
        let winget_link = std::path::PathBuf::from(&local_app_data)
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join("ffmpeg.exe");
        if winget_link.exists() {
            return winget_link.to_string_lossy().to_string();
        }
        let winget_pkgs = std::path::PathBuf::from(&local_app_data)
            .join("Microsoft")
            .join("WinGet")
            .join("Packages");
        if let Ok(entries) = std::fs::read_dir(&winget_pkgs) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("Gyan.FFmpeg") {
                    if let Ok(sub) = std::fs::read_dir(entry.path()) {
                        for s in sub.flatten() {
                            let exe = s.path().join("bin").join("ffmpeg.exe");
                            if exe.exists() {
                                return exe.to_string_lossy().to_string();
                            }
                        }
                    }
                }
            }
        }
    }
    let c_ffmpeg = std::path::Path::new("C:\\ffmpeg\\bin\\ffmpeg.exe");
    if c_ffmpeg.exists() {
        return "C:\\ffmpeg\\bin\\ffmpeg.exe".to_string();
    }
    "ffmpeg".to_string()
}

#[cfg(target_os = "windows")]
pub fn is_windows_ffmpeg_available() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let bin = find_windows_ffmpeg();
    if bin != "ffmpeg" && std::path::Path::new(&bin).exists() {
        return true;
    }
    Command::new("ffmpeg")
        .creation_flags(CREATE_NO_WINDOW)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
pub fn ensure_windows_ffmpeg() {
    if is_windows_ffmpeg_available() {
        return;
    }
    let ps_script = r#"
$Host.UI.RawUI.WindowTitle = "Exam Environment - Installing FFmpeg"
Write-Host "Checking FFmpeg installation for camera recording..." -ForegroundColor Cyan
$installed = $false
if (Get-Command winget -ErrorAction SilentlyContinue) {
    Write-Host "Downloading and installing FFmpeg via WinGet..." -ForegroundColor Yellow
    winget install --id Gyan.FFmpeg -e --silent --accept-package-agreements --accept-source-agreements
    if ($LASTEXITCODE -eq 0) { $installed = $true }
}
if (-not $installed) {
    Write-Host "Downloading portable FFmpeg package..." -ForegroundColor Yellow
    $destDir = Join-Path $env:LOCALAPPDATA "exam-envfmpeg"
    $binDir = Join-Path $destDir "bin"
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    $zipPath = Join-Path $env:TEMP "ffmpeg-essentials.zip"
    $extractPath = Join-Path $env:TEMP "ffmpeg-extract"
    $ffUrl = "https://www.gyan." + "dev/ffmpeg/builds/ffmpeg-release-essentials.zip"
    Invoke-WebRequest -Uri $ffUrl -OutFile $zipPath -UseBasicParsing
    if (Test-Path $extractPath) { Remove-Item -Recurse -Force $extractPath }
    Expand-Archive -Path $zipPath -DestinationPath $extractPath -Force
    $exe = Get-ChildItem -Path $extractPath -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
    if ($exe) {
        Copy-Item $exe.FullName -Destination (Join-Path $binDir "ffmpeg.exe") -Force
        Write-Host "FFmpeg installed successfully!" -ForegroundColor Green
    }
    Remove-Item -Force $zipPath -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $extractPath -ErrorAction SilentlyContinue
}
Start-Sleep -Seconds 2
"#;
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps_script])
        .status();
}

#[cfg(target_os = "windows")]
#[allow(dead_code)]
fn _unused_find_windows_ffmpeg_old() -> String {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let winget_link = std::path::PathBuf::from(&local_app_data)
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join("ffmpeg.exe");
        if winget_link.exists() {
            return winget_link.to_string_lossy().to_string();
        }
        let winget_pkgs = std::path::PathBuf::from(&local_app_data)
            .join("Microsoft")
            .join("WinGet")
            .join("Packages");
        if let Ok(entries) = std::fs::read_dir(&winget_pkgs) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("Gyan.FFmpeg") {
                    if let Ok(sub) = std::fs::read_dir(entry.path()) {
                        for s in sub.flatten() {
                            let exe = s.path().join("bin").join("ffmpeg.exe");
                            if exe.exists() {
                                return exe.to_string_lossy().to_string();
                            }
                        }
                    }
                }
            }
        }
    }
    let c_ffmpeg = std::path::Path::new("C:\\ffmpeg\\bin\\ffmpeg.exe");
    if c_ffmpeg.exists() {
        return "C:\\ffmpeg\\bin\\ffmpeg.exe".to_string();
    }
    "ffmpeg".to_string()
}

#[cfg(target_os = "windows")]
fn get_windows_camera_name(ffmpeg_bin: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let output = Command::new(ffmpeg_bin)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .output()
        .map_err(|e| format!("Failed to run ffmpeg ({ffmpeg_bin}): {e}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut devices = Vec::new();
    for line in stderr.lines() {
        if line.contains("(video)") {
            if let Some(start) = line.find('"') {
                if let Some(end) = line[start + 1..].find('"') {
                    devices.push(line[start + 1..start + 1 + end].to_string());
                }
            }
        }
    }
    if let Some(droid) = devices.iter().find(|d| d.to_lowercase().contains("droidcam")) {
        return Ok(droid.clone());
    }
    devices.into_iter().next().ok_or_else(|| "No DirectShow video camera found on Windows".to_string())
}

fn build_ffmpeg_command() -> Result<Command, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ffmpeg_bin = find_windows_ffmpeg();
        let cam = get_windows_camera_name(&ffmpeg_bin)?;
        let mut cmd = Command::new(&ffmpeg_bin);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args(["-f", "dshow", "-rtbufsize", "100M", "-i", &format!("video={}", cam)]);
        Ok(cmd)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-f", "v4l2", "-i", "/dev/video0"]);
        Ok(cmd)
    }
}

#[tauri::command]
pub fn save_exam_video(filename: String, video_bytes: Vec<u8>) -> Result<String, String> {
    let dir = get_recordings_dir()?;
    let file_path = dir.join(filename);
    std::fs::write(&file_path, video_bytes).map_err(|e| e.to_string())?;
    Ok(file_path.to_string_lossy().to_string())
}

use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use base64::{engine::general_purpose, Engine as _};

static RECORDING_PROCESS: Mutex<Option<Child>> = Mutex::new(None);

#[tauri::command]
pub fn get_camera_frame() -> Result<String, String> {
    let mut cmd = build_ffmpeg_command()?;
    let output = cmd
        .args([
            "-frames:v", "1",
            "-vf", "scale=480:-1",
            "-f", "image2pipe",
            "-vcodec", "mjpeg",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;

    if output.stdout.is_empty() {
        return Err("No frame captured from camera".to_string());
    }

    let b64 = general_purpose::STANDARD.encode(&output.stdout);
    Ok(format!("data:image/jpeg;base64,{}", b64))
}

#[tauri::command]
pub fn start_exam_recording(exam_id: String) -> Result<String, String> {
    let mut guard = RECORDING_PROCESS.lock().map_err(|e| e.to_string())?;
    if guard.is_some() {
        return Ok("Already recording".to_string());
    }

    let dir = get_recordings_dir()?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let file_path = dir.join(format!("exam-{}-{}.mp4", exam_id, timestamp));

    let mut cmd = build_ffmpeg_command()?;
    let child = cmd
        .args([
            "-y",
            "-c:v", "libx264",
            "-preset", "ultrafast",
            "-pix_fmt", "yuv420p",
            file_path.to_str().unwrap_or("exam.mp4"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;

    *guard = Some(child);
    Ok(file_path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn stop_exam_recording() -> Result<(), String> {
    let mut guard = RECORDING_PROCESS.lock().map_err(|e| e.to_string())?;
    if let Some(mut child) = guard.take() {
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(b"q");
        }
        let _ = child.wait();
    }
    Ok(())
}
