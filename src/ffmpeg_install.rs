//! Installing FFmpeg/FFprobe offline: only the binaries the app needs
//! (`ffmpeg`, `ffprobe` and, for sound preview, `ffplay`) are downloaded and
//! placed in the app's cache directory, not the whole FFmpeg suite.

use std::path::Path;
use std::process::Command;

use crate::jobs;
use crate::settings;

const BINARIES: &[&str] = &["ffmpeg", "ffprobe", "ffplay"];

/// Downloads and installs only the binaries the app uses, then points the app
/// at them via environment variables. Returns a message for the UI.
pub fn install_offline() -> Result<String, String> {
    if settings::ffmpeg_installed() {
        return Ok(crate::i18n::text("settings_tab.ffmpeg_already_installed").to_owned());
    }
    let cache = settings::cache_dir();
    let bin_dir = cache.join("bin");
    std::fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;
    let (url, kind) = archive_url();
    let archive = cache.join(format!("ffmpeg-install{}", archive_ext(kind)));
    download(&url, &archive)?;
    extract(&archive, &bin_dir, kind)?;
    let _ = std::fs::remove_file(&archive);
    for name in BINARIES {
        let exe = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        };
        let path = bin_dir.join(&exe);
        if path.is_file() {
            jobs::set_tool_override(name, path);
        }
    }
    Ok(crate::i18n::text("settings_tab.ffmpeg_installed_offline").to_owned())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Zip,
    TarXz,
}

fn archive_url() -> (String, Kind) {
    if cfg!(windows) {
        // Gyan Dev's FFmpeg release build; only bin/ffmpeg.exe, ffprobe.exe and ffplay.exe are used.
        (
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip".to_owned(),
            Kind::Zip,
        )
    } else if cfg!(target_os = "macos") {
        (
            "https://evermeet.cx/ffmpeg/ffmpeg-6.1.zip".to_owned(),
            Kind::Zip,
        )
    } else {
        (
            "https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz"
                .to_owned(),
            Kind::TarXz,
        )
    }
}

fn archive_ext(kind: Kind) -> &'static str {
    match kind {
        Kind::Zip => ".zip",
        Kind::TarXz => ".tar.xz",
    }
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let response = ureq::get(url).call().map_err(|e| e.to_string())?;
    let mut body = response.into_body();
    let bytes = body.read_to_vec().map_err(|e| e.to_string())?;
    std::fs::write(dest, &bytes).map_err(|e| format!("could not write {dest:?}: {e}"))?;
    Ok(())
}

fn extract(archive: &Path, dest: &Path, kind: Kind) -> Result<(), String> {
    match kind {
        Kind::Zip => {
            if cfg!(windows) {
                let status = Command::new("powershell")
                    .arg("-NoProfile")
                    .arg("-Command")
                    .arg("Expand-Archive")
                    .arg("-Path")
                    .arg(archive)
                    .arg("-DestinationPath")
                    .arg(dest)
                    .arg("-Force")
                    .status()
                    .map_err(|e| format!("could not run powershell: {e}"))?;
                if !status.success() {
                    return Err("powershell Expand-Archive failed".to_owned());
                }
            } else {
                let status = Command::new("unzip")
                    .arg("-o")
                    .arg(archive)
                    .arg("-d")
                    .arg(dest)
                    .status()
                    .map_err(|e| format!("could not run unzip: {e}"))?;
                if !status.success() {
                    return Err("unzip failed".to_owned());
                }
            }
        }
        Kind::TarXz => {
            let status = Command::new("tar")
                .arg("-xf")
                .arg(archive)
                .arg("-C")
                .arg(dest)
                .status()
                .map_err(|e| format!("could not run tar: {e}"))?;
            if !status.success() {
                return Err("tar failed".to_owned());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binaries_are_ffmpeg_tools() {
        assert_eq!(BINARIES, &["ffmpeg", "ffprobe", "ffplay"]);
    }
}
