//! In-app updates from the project's GitHub releases.
//! All functions are blocking and are called off the UI thread.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/Rayiumir/cutlet/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/Rayiumir/cutlet/releases/latest";
/// A download is only accepted from this project's own release files.
const DOWNLOAD_PREFIX: &str = "https://github.com/Rayiumir/cutlet/releases/download/";
const MAX_BYTES: u64 = 300 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    file_name: String,
    sha256: String,
}

/// How this copy of the app was installed, which decides how it can be replaced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Install {
    /// The `.deb` package
    Deb,
    /// The Windows installer
    Setup,
    /// The portable Windows executable
    Exe,
    /// The macOS disk image
    Dmg,
    /// Built from source or copied by hand: the user updates it
    Manual,
}

pub fn install_kind() -> Install {
    let exe = std::env::current_exe().unwrap_or_default();
    if cfg!(all(windows, target_arch = "x86_64")) {
        // Inno Setup leaves its uninstaller next to the program.
        match exe.with_file_name("unins000.exe").is_file() {
            true => Install::Setup,
            false => Install::Exe,
        }
    } else if cfg!(target_os = "macos") {
        Install::Dmg
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) && exe.starts_with("/usr/bin")
    {
        Install::Deb
    } else {
        Install::Manual
    }
}

/// `v1.2.3`, `1.2.3-2` or `1.2.3.1` -> the first three numbers that can be compared.
fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut numbers = text
        .strip_prefix('v')
        .unwrap_or(text)
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .map(|digits| digits.parse::<u64>().ok());
    Some((numbers.next()??, numbers.next()??, numbers.next()??))
}

/// The release in GitHub's answer, if it is newer than `current` and has a file for `install`.
fn parse_release(json: &str, current: &str, install: Install) -> Option<Release> {
    let root: Value = serde_json::from_str(json).ok()?;
    let tag = root.get("tag_name")?.as_str()?;
    if version(tag)? <= version(current)? {
        return None;
    }
    let suffix = match install {
        Install::Deb => "_amd64.deb",
        Install::Setup => "windows-x86_64-setup.exe",
        Install::Exe => "windows-x86_64.exe",
        Install::Dmg => "macos-universal.dmg",
        // Any file will do: the user is only sent to the releases page.
        Install::Manual => "",
    };
    root.get("assets")?.as_array()?.iter().find_map(|asset| {
        let text = |key: &str| asset.get(key).and_then(Value::as_str);
        let name = text("name")?;
        let url = text("browser_download_url")?;
        // Without a checksum the file cannot be verified, so it is not offered.
        let sha256 = text("digest")?.strip_prefix("sha256:")?;
        let plain_name = !name.contains(['/', '\\']) && !name.starts_with('.');
        (plain_name && name.ends_with(suffix) && url.starts_with(DOWNLOAD_PREFIX)).then(|| {
            Release {
                version: tag.trim_start_matches('v').to_owned(),
                url: url.to_owned(),
                file_name: name.to_owned(),
                sha256: sha256.to_owned(),
            }
        })
    })
}

fn agent() -> ureq::Agent {
    // The operating system's own certificates, like curl and the browser.
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .build()
        .into()
}

fn network_error(e: ureq::Error) -> String {
    trf!("update.could_not_download", e = e)
}

/// A newer release, if there is one.
pub fn check() -> Result<Option<Release>, String> {
    let json = agent()
        .get(LATEST)
        .header("User-Agent", "cutlet")
        .call()
        .map_err(network_error)?
        .body_mut()
        .read_to_string()
        .map_err(network_error)?;
    Ok(parse_release(
        &json,
        env!("CARGO_PKG_VERSION"),
        install_kind(),
    ))
}

/// Downloads the release into `dir` and checks it against its SHA-256.
pub fn download(
    release: &Release,
    dir: &Path,
    mut progress: impl FnMut(u8),
) -> Result<PathBuf, String> {
    let mut response = agent()
        .get(&release.url)
        .header("User-Agent", "cutlet")
        .call()
        .map_err(network_error)?;
    let total = response.body().content_length();
    let reader = response.body_mut().with_config().limit(MAX_BYTES).reader();

    fs::create_dir_all(dir).map_err(save_error)?;
    let target = dir.join(&release.file_name);
    let part = dir.join(format!("{}.part", release.file_name));
    let result = save_verified(reader, &part, &release.sha256, total, &mut progress)
        .and_then(|()| fs::rename(&part, &target).map_err(save_error));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result.map(|()| target)
}

fn save_error(e: std::io::Error) -> String {
    trf!("update.could_not_save", e = e)
}

/// Writes the file and succeeds only if the SHA-256 is correct.
fn save_verified(
    mut reader: impl Read,
    path: &Path,
    expected: &str,
    total: Option<u64>,
    progress: &mut impl FnMut(u8),
) -> Result<(), String> {
    let mut file = File::create(path).map_err(save_error)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let (mut done, mut shown) = (0u64, 0u8);
    loop {
        let n = reader.read(&mut buffer).map_err(save_error)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n]).map_err(save_error)?;
        hash.update(&buffer[..n]);
        done += n as u64;
        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = (done * 100 / total).min(100) as u8;
            if percent > shown {
                shown = percent;
                progress(percent);
            }
        }
    }
    file.sync_all().map_err(save_error)?;
    // A capped reader (or a broken connection) can end the body early; that is not a
    // checksum mismatch, it is an incomplete download.
    if let Some(total) = total.filter(|t| *t > 0)
        && done < total
    {
        return Err(tr!("update.download_was_incomplete").into());
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(tr!("update.the_file_is_damaged").into())
    }
}

/// Puts the downloaded file in place and returns the program to start.
pub fn install(file: &Path, kind: Install) -> Result<PathBuf, String> {
    // Read before installing: afterwards Linux reports the replaced file as "(deleted)".
    let exe = std::env::current_exe().map_err(save_error)?;
    match kind {
        Install::Deb => install_deb(file)?,
        Install::Setup => run_setup(file, &exe)?,
        Install::Exe => replace_exe(file, &exe)?,
        Install::Dmg => return install_dmg(file),
        Install::Manual => return Err(tr!("update.install_by_hand").into()),
    }
    Ok(exe)
}

/// The system asks for the administrator password; apt also installs new dependencies.
fn install_deb(file: &Path) -> Result<(), String> {
    let out = crate::proc::command("pkexec")
        .args(["apt-get", "install", "--yes"])
        .arg(file)
        .output()
        .map_err(|e| trf!("update.could_not_install", e = e))?;
    match out.status.code() {
        Some(0) => Ok(()),
        // pkexec: the password dialog was closed or permission was refused.
        Some(126 | 127) => Err(tr!("update.permission_refused").into()),
        _ => Err(trf!(
            "update.could_not_install",
            e = crate::jobs::last_line(&out.stderr)
        )),
    }
}

/// Mounts the DMG, copies `Cutlet.app` into /Applications, then detaches it.
#[cfg(target_os = "macos")]
fn install_dmg(file: &Path) -> Result<PathBuf, String> {
    let attach = crate::proc::command("hdiutil")
        .args(["attach", "-nobrowse", "-noautoopen", "-plist"])
        .arg(file)
        .output()
        .map_err(|e| trf!("update.could_not_install", e = e))?;
    if !attach.status.success() {
        return Err(trf!(
            "update.could_not_install",
            e = crate::jobs::last_line(&attach.stderr)
        ));
    }
    // The image mounts at /Volumes/Cutlet, unless a volume of that name is already
    // mounted; find whichever volume carries the app.
    let app = std::fs::read_dir("/Volumes")
        .map_err(|e| trf!("update.could_not_install", e = e))?
        .flatten()
        .map(|entry| entry.path().join("Cutlet.app"))
        .find(|app| app.is_dir())
        .ok_or(tr!("update.dmg_missing_app"))?;
    let mount = app
        .parent()
        .map_or_else(|| PathBuf::from("/Volumes/Cutlet"), Path::to_path_buf);
    let dest = Path::new("/Applications").join("Cutlet.app");
    let _ = std::fs::remove_dir_all(&dest);
    // Copy recursively, and detach the image however the copy ends.
    let result = copy_dir(&app, &dest).map_err(|e| trf!("update.could_not_install", e = e));
    let _ = crate::proc::command("hdiutil")
        .args(["detach"])
        .arg(&mount)
        .status();
    result?;
    Ok(dest)
}

#[cfg(not(target_os = "macos"))]
fn install_dmg(_file: &Path) -> Result<PathBuf, String> {
    Err(tr!("update.install_by_hand").into())
}

/// Recursively copy a directory.
#[allow(dead_code)]
fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Windows allows renaming a running program but not overwriting it.
fn replace_exe(new: &Path, exe: &Path) -> Result<(), String> {
    let staged = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");
    fs::copy(new, &staged).map_err(save_error)?;
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(save_error)?;
    if let Err(e) = fs::rename(&staged, exe) {
        // Put the working program back.
        let _ = fs::rename(&old, exe);
        return Err(save_error(e));
    }
    Ok(())
}

/// Runs the installer over this installation, so that FFmpeg is updated too.
fn run_setup(setup: &Path, exe: &Path) -> Result<(), String> {
    // A running program can be renamed but not overwritten.
    let old = exe.with_extension("exe.old");
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(save_error)?;
    let status = crate::proc::command(setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .status();
    let failed = match status {
        Ok(status) if status.success() && exe.is_file() => return Ok(()),
        Ok(status) => status.to_string(),
        Err(e) => e.to_string(),
    };
    // Put the working program back.
    let _ = fs::rename(&old, exe);
    Err(trf!("update.could_not_install", e = failed))
}

/// Removes what an earlier update left behind.
pub fn clean_up(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("exe.old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, url: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","assets":[
              {{"name":"cutlet_9.0.0-1_amd64.deb","digest":"sha256:aa","browser_download_url":"{url}d.deb"}},
              {{"name":"cutlet-windows-x86_64-setup.exe","digest":"sha256:cc","browser_download_url":"{url}s.exe"}},
              {{"name":"cutlet-windows-x86_64.exe","digest":"sha256:bb","browser_download_url":"{url}w.exe"}}]}}"#
        )
    }

    #[test]
    fn offers_only_newer_releases_from_this_project() {
        let ours = answer("v0.10.0", DOWNLOAD_PREFIX);
        let deb = parse_release(&ours, "0.9.0", Install::Deb).unwrap();
        assert_eq!(
            (deb.version.as_str(), deb.sha256.as_str()),
            ("0.10.0", "aa")
        );
        let exe = parse_release(&ours, "0.9.0", Install::Exe).unwrap();
        assert_eq!(exe.sha256, "bb");
        let setup = parse_release(&ours, "0.9.0", Install::Setup).unwrap();
        assert_eq!(setup.sha256, "cc");
        assert_eq!(parse_release(&ours, "0.10.0", Install::Deb), None);
        assert_eq!(parse_release(&ours, "1.0.0", Install::Deb), None);
        let elsewhere = answer("v2.0.0", "https://example.com/");
        assert_eq!(parse_release(&elsewhere, "0.9.0", Install::Deb), None);
        assert_eq!(version("v1.2"), None);
        assert_eq!(version("not.a.release"), None);
        // A suffixed or four-part tag is still comparable.
        assert_eq!(version("v0.4.0-2"), Some((0, 4, 0)));
        assert_eq!(version("1.2.3.1"), Some((1, 2, 3)));
        let suffixed = answer("v0.3.1-2", DOWNLOAD_PREFIX);
        assert_eq!(
            parse_release(&suffixed, "0.3.0", Install::Deb)
                .unwrap()
                .version,
            "0.3.1-2"
        );
    }

    #[test]
    fn rejects_a_wrong_checksum() {
        let path = std::env::temp_dir().join(format!("cutlet-sum-{}", std::process::id()));
        // SHA-256 of the string "abc"
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(save_verified(&b"abc"[..], &path, abc, Some(3), &mut |_| {}).is_ok());
        assert!(save_verified(&b"abd"[..], &path, abc, None, &mut |_| {}).is_err());
        fs::remove_file(path).unwrap();
    }
}
