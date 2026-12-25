//! Update checking and self-updating.
//!
//! On startup the app asks GitHub for the latest release. If a newer version is
//! available, a "New Update" pop-up is shown. Clicking "Update" downloads the
//! new binary, replaces the running executable and relaunches the app.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

/// GitHub API endpoint for the latest release.
const API: &str = "https://api.github.com/repos/Rayiumir/cutlet/releases/latest";

/// A newer release available for download.
#[derive(Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
}

/// Checks whether a newer release exists on GitHub.
///
/// Failures are silent (`None`) so the app keeps working when the network or
/// GitHub is unavailable.
pub fn check_for_update() -> Option<UpdateInfo> {
    let current = env!("CARGO_PKG_VERSION");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .build()
        .into();
    let user_agent = format!("cutlet/{current}");
    let text = agent
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &user_agent)
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let version = json.get("tag_name")?.as_str()?.trim_start_matches('v');
    if version.is_empty() || !version_newer(version, current) {
        return None;
    }
    let assets = json.get("assets")?.as_array()?;
    let download_url = assets.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        let match_name = if cfg!(windows) {
            name == "cutlet-windows-x86_64.exe"
        } else if cfg!(target_os = "macos") {
            name == "cutlet-macos"
        } else {
            name == "cutlet-linux"
        };
        if !match_name {
            return None;
        }
        asset
            .get("browser_download_url")?
            .as_str()
            .map(|url| url.to_owned())
    })?;
    Some(UpdateInfo {
        version: version.to_owned(),
        download_url,
    })
}

/// The maximum size of a downloaded update binary.
const MAX_BYTES: u64 = 200 * 1024 * 1024;

/// Downloads the update binary to `path`, reporting progress as a percentage.
pub fn download_update(url: &str, path: &Path, mut progress: impl FnMut(u8)) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let total = response.body().content_length();
    let mut reader = response.body_mut().with_config().limit(MAX_BYTES).reader();
    let mut file = fs::File::create(path).map_err(|e| e.to_string())?;
    let mut buffer = vec![0u8; 64 * 1024];
    let (mut done, mut shown) = (0u64, 0u8);
    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = (done * 100 / total).min(100) as u8;
            if percent > shown {
                shown = percent;
                progress(percent);
            }
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(())
}

/// Replaces the running executable with `new` and relaunches it.
///
/// A small helper shell command is spawned first; it waits for the current
/// process to exit, moves the new binary over the running executable, and
/// relaunches it. `new` is consumed by the move.
pub fn apply_update(new: &Path) -> Result<(), String> {
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    // `new` lives in the temp directory; once this process exits, the helper
    // moves it over the running executable and relaunches it.
    let script = format!(
        "sleep 1; mv -f '{}' '{}' && chmod +x '{}' && exec '{}'",
        new.display(),
        current.display(),
        current.display(),
        current.display(),
    );
    Command::new("sh")
        .arg("-c")
        .arg(&script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::process::exit(0);
}

/// Compares two dotted version strings (`1.2.3`).
fn version_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u32> {
        v.split('.')
            .filter_map(|part| part.trim().parse::<u32>().ok())
            .collect()
    };
    parse(candidate) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(version_newer("0.2.0", "0.1.0"));
        assert!(version_newer("0.1.1", "0.1.0"));
        assert!(version_newer("1.0.0", "0.9.9"));
        assert!(!version_newer("0.1.0", "0.1.0"));
        assert!(!version_newer("0.1.0", "0.2.0"));
    }
}
