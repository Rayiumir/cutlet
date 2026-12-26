//! Offline setup of FFmpeg from a package file. Nothing here uses the network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROGRAMS: [&str; 3] = ["ffmpeg", "ffprobe", "ffplay"];

/// The package made for this computer, as named on the releases page.
pub fn package_name() -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    format!("cutlet-ffmpeg-{}-{arch}.tar.gz", std::env::consts::OS)
}

/// The system's name, for button labels.
pub fn system_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        _ => "Linux",
    }
}

fn program(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// Installs the programs from `package` into the folder `target`. An earlier copy stays as it
/// was unless the new one is complete and runs.
pub fn install(package: &Path, target: &Path) -> Result<(), String> {
    let unpacked = target.with_extension("unpacked");
    let staged = target.with_extension("new");
    let _ = fs::remove_dir_all(&unpacked);
    let _ = fs::remove_dir_all(&staged);
    let result = unpack(package, &unpacked)
        .and_then(|()| stage(&unpacked, &staged))
        .and_then(|()| verify(&staged))
        .and_then(|()| replace(&staged, target));
    let _ = fs::remove_dir_all(&unpacked);
    let _ = fs::remove_dir_all(&staged);
    result
}

/// Deletes the copy installed from a package.
pub fn remove(target: &Path) -> Result<(), String> {
    fs::remove_dir_all(target).map_err(save_error)
}

fn save_error(e: std::io::Error) -> String {
    trf!("ffmpeg_setup.could_not_save", e = e)
}

fn unpack(package: &Path, into: &Path) -> Result<(), String> {
    fs::create_dir_all(into).map_err(save_error)?;
    // Windows 10 and later ship tar; name it in full so that no other tar on PATH is used.
    let tar = match std::env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => PathBuf::from(root).join("System32").join("tar.exe"),
        _ => PathBuf::from("tar"),
    };
    let out = Command::new(tar)
        .arg("-xzf")
        .arg(package)
        .arg("-C")
        .arg(into)
        .output()
        .map_err(|e| trf!("ffmpeg_setup.could_not_open", e = e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(trf!(
            "ffmpeg_setup.could_not_open",
            e = String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Only ordinary files: a link in a package could point anywhere.
fn is_plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// Copies what belongs to the package, and nothing else.
fn stage(from: &Path, to: &Path) -> Result<(), String> {
    let licences = to.join("licenses");
    fs::create_dir_all(&licences).map_err(save_error)?;
    for name in PROGRAMS {
        let source = program(from, name);
        if !is_plain_file(&source) {
            return Err(trf!("ffmpeg_setup.wrong_package", package = package_name()));
        }
        fs::copy(source, program(to, name)).map_err(save_error)?;
    }
    let notice = from.join("NOTICE.txt");
    if is_plain_file(&notice) {
        fs::copy(notice, licences.join("NOTICE.txt")).map_err(save_error)?;
    }
    let texts = from.join("licenses");
    if fs::symlink_metadata(&texts).is_ok_and(|m| m.is_dir()) {
        for entry in fs::read_dir(texts).map_err(save_error)?.flatten() {
            if is_plain_file(&entry.path()) {
                fs::copy(entry.path(), licences.join(entry.file_name())).map_err(save_error)?;
            }
        }
    }
    Ok(())
}

/// Each program must run here, and FFmpeg must have what Cutlet needs.
fn verify(dir: &Path) -> Result<(), String> {
    let output = |name: &str, argument: &str| {
        Command::new(program(dir, name))
            .args(["-hide_banner", argument])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
            .ok_or_else(|| trf!("ffmpeg_setup.wrong_package", package = package_name()))
    };
    for name in PROGRAMS {
        output(name, "-version")?;
    }
    if output("ffmpeg", "-encoders")?.contains("libx264")
        && output("ffmpeg", "-filters")?.contains("drawtext")
    {
        Ok(())
    } else {
        Err(trf!("ffmpeg_setup.wrong_package", package = package_name()))
    }
}

fn replace(staged: &Path, target: &Path) -> Result<(), String> {
    let old = target.with_extension("old");
    let _ = fs::remove_dir_all(&old);
    if target.exists() {
        fs::rename(target, &old).map_err(save_error)?;
    }
    if let Err(e) = fs::rename(staged, target) {
        let _ = fs::rename(&old, target);
        return Err(save_error(e));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn installs_only_a_working_package_and_keeps_the_old_copy_otherwise() {
        let root = std::env::temp_dir().join(format!("cutlet-ffmpeg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let pack = |name: &str, programs: &[&str]| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            for program in programs {
                let path = dir.join(program);
                fs::write(&path, "#!/bin/sh\necho libx264 drawtext\n").unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            let file = root.join(format!("{name}.tar.gz"));
            let status = Command::new("tar")
                .arg("-czf")
                .arg(&file)
                .arg("-C")
                .arg(&dir)
                .arg(".")
                .status()
                .unwrap();
            assert!(status.success());
            file
        };
        let target = root.join("installed");

        install(&pack("good", &PROGRAMS), &target).unwrap();
        assert!(is_plain_file(&target.join("ffplay")));
        assert!(install(&pack("partial", &["ffmpeg"]), &target).is_err());
        assert!(is_plain_file(&target.join("ffplay")));
        remove(&target).unwrap();
        assert!(!target.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
