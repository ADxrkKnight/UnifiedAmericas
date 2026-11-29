use serde::{Deserialize, Serialize};

const RELEASES_PAGE: &str = "https://github.com/proneonn/Vertex/releases";
const RELEASE_API: &str = "https://api.github.com/repos/proneonn/Vertex/releases";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

#[derive(Serialize)]
pub struct ReleaseStatus {
    tag: String,
    has_installer: bool,
}

fn stable_version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let version = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(version)
}

fn latest_windows_release() -> Result<ReleaseStatus, String> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").ok_or("Windows system folder unavailable")?;
    let curl = std::path::PathBuf::from(root).join("System32").join("curl.exe");
    let result = std::process::Command::new(curl)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .args([
            "--disable", "--fail", "--silent", "--show-error", "--max-time", "10",
            "--max-filesize", "2097152", "--user-agent", "Vertex Launcher", RELEASE_API,
        ])
        .output()
        .map_err(|e| format!("Could not contact GitHub: {e}"))?;
    if !result.status.success() {
        return Err("GitHub release check failed. Try opening Releases.".to_owned());
    }
    let releases: Vec<Release> = serde_json::from_slice(&result.stdout)
        .map_err(|_| "GitHub returned an unreadable release list".to_owned())?;
    let release = releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let version = stable_version(&r.tag_name)?;
            let has_installer = r.assets.iter().any(|a| a.name == "Vertex-Setup.exe");
            let has_windows_build = has_installer
                || r.assets.iter().any(|a| {
                    matches!(a.name.as_str(), "Vertex-Windows-x64.zip" | "victory-standard.exe")
                });
            has_windows_build.then_some((version, ReleaseStatus { tag: r.tag_name, has_installer }))
        })
        .max_by_key(|(version, _)| *version)
        .ok_or("No stable Windows builds are published on GitHub")?;
    Ok(release.1)
}

#[tauri::command]
pub async fn check_for_updates() -> Result<ReleaseStatus, String> {
    tauri::async_runtime::spawn_blocking(latest_windows_release)
        .await
        .map_err(|e| format!("Update check failed: {e}"))?
}

#[tauri::command]
pub fn open_releases() -> Result<(), String> {
    crate::system::open(RELEASES_PAGE)
}
