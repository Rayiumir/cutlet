//! Offline installation of FFmpeg from the packages in the `ffmpeg` folder, and the check that
//! tells a complete installation from a defective one. Nothing here uses the network.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

const PROGRAMS: [&str; 3] = ["ffmpeg", "ffprobe", "ffplay"];
/// Lists what was installed: SHA-256, size and name of each program.
const MANIFEST: &str = "manifest.txt";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum System {
    Windows,
    Linux,
    Macos,
}

impl System {
    pub const ALL: [System; 3] = [System::Windows, System::Linux, System::Macos];

    pub fn current() -> System {
        match std::env::consts::OS {
            "windows" => System::Windows,
            "macos" => System::Macos,
            _ => System::Linux,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            System::Windows => "Windows",
            System::Linux => "Linux",
            System::Macos => "macOS",
        }
    }
}

/// Where the FFmpeg that Cutlet runs comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    /// Installed from a package in the settings
    Cutlet,
    /// Shipped inside the installer
    Included,
    /// Installed on the computer by other means (a package manager, `PATH`)
    System,
    /// Named by the `FFMPEG`, `FFPROBE` or `FFPLAY` environment variables
    Custom,
}

/// The state of the FFmpeg that Cutlet would use.
#[derive(Clone, PartialEq, Debug)]
pub enum Health {
    /// Not found anywhere
    Missing,
    /// Complete and working
    Installed(Source),
    /// Incomplete or damaged, with the reason
    Defective(String),
}

/// The package made for this computer, as named on the releases page.
pub fn package_name() -> String {
    let os = match System::current() {
        System::Windows => "windows",
        System::Linux => "linux",
        System::Macos => "macos",
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    format!("cutlet-ffmpeg-{os}-{arch}.tar.gz")
}

/// The package in the `ffmpeg` folder that comes with the app, if it is there.
pub fn find_package() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut folders = vec![
        // Windows installer and portable copy
        dir.join("ffmpeg"),
        // .deb
        dir.join("../lib/cutlet/ffmpeg"),
        // macOS app
        dir.join("../Resources/ffmpeg"),
    ];
    // `cargo run`: the project's own folder.
    if cfg!(debug_assertions) {
        folders.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("ffmpeg"));
    }
    let name = package_name();
    folders
        .into_iter()
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

fn program(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn unpack_dir(target: &Path) -> PathBuf {
    target.with_extension("unpacked")
}

fn stage_dir(target: &Path) -> PathBuf {
    target.with_extension("new")
}

/// Judges exactly what Cutlet would run. `commands` are ffmpeg, ffprobe and ffplay as resolved
/// for running them, `target` is where packages are installed, and `included` is the folder
/// shipped with the app. Runs the programs, so call it off the UI thread.
pub fn check(
    target: &Path,
    included: Option<&Path>,
    commands: &[PathBuf; 3],
    custom: bool,
) -> Health {
    let interrupted = unpack_dir(target).exists() || stage_dir(target).exists();
    let (source, sound) = if custom {
        (Source::Custom, Ok(()))
    } else if target.exists() {
        (Source::Cutlet, check_manifest(target))
    } else if interrupted {
        return Health::Defective(tr!("ffmpeg_setup.interrupted").to_string());
    } else if included.is_some() {
        (Source::Included, Ok(()))
    } else if commands.iter().all(|command| is_absent(command)) {
        return Health::Missing;
    } else {
        (Source::System, Ok(()))
    };
    match sound.and_then(|()| verify(commands, |_| {})) {
        Ok(()) => Health::Installed(source),
        Err(reason) => Health::Defective(reason),
    }
}

/// Whether there is no such program at all.
fn is_absent(command: &Path) -> bool {
    Command::new(command)
        .arg("-version")
        .stdin(Stdio::null())
        .output()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

fn programs_in(dir: &Path) -> [PathBuf; 3] {
    PROGRAMS.map(|name| program(dir, name))
}

/// Installs the programs from `package` into the folder `target`, reporting progress from 0
/// to 1. An earlier copy stays as it was unless the new one is complete and runs.
pub fn install(package: &Path, target: &Path, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let unpacked = unpack_dir(target);
    let staged = stage_dir(target);
    let _ = fs::remove_dir_all(&unpacked);
    let _ = fs::remove_dir_all(&staged);
    let result = unpack(package, &unpacked, |done| progress(done * 0.6))
        .and_then(|()| stage(&unpacked, &staged, |done| progress(0.6 + done * 0.2)))
        .and_then(|()| verify(&programs_in(&staged), |done| progress(0.8 + done * 0.2)))
        .and_then(|()| replace(&staged, target));
    let _ = fs::remove_dir_all(&unpacked);
    let _ = fs::remove_dir_all(&staged);
    result
}

fn save_error(e: std::io::Error) -> String {
    trf!("ffmpeg_setup.could_not_save", e = e)
}

fn open_error(e: impl std::fmt::Display) -> String {
    trf!("ffmpeg_setup.could_not_open", e = e)
}

fn wrong_package() -> String {
    trf!("ffmpeg_setup.wrong_package", package = package_name())
}

/// Feeds the package to `tar`, so that the part already read is the progress.
fn unpack(package: &Path, into: &Path, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let mut file = File::open(package).map_err(open_error)?;
    let total = file.metadata().map_err(open_error)?.len().max(1);
    fs::create_dir_all(into).map_err(save_error)?;
    // Windows 10 and later ship tar; name it in full so that no other tar on PATH is used.
    let tar = match std::env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => PathBuf::from(root).join("System32").join("tar.exe"),
        _ => PathBuf::from("tar"),
    };
    let mut child = Command::new(tar)
        .args(["-xzf", "-", "-C"])
        .arg(into)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(open_error)?;
    let mut buffer = vec![0; 64 * 1024];
    let mut fed = 0;
    let mut read_error = None;
    if let Some(mut input) = child.stdin.take() {
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    // A failed write means tar stopped; its message says why.
                    if input.write_all(&buffer[..count]).is_err() {
                        break;
                    }
                    fed += count as u64;
                    progress(fed as f32 / total as f32);
                }
                Err(e) => {
                    read_error = Some(e);
                    break;
                }
            }
        }
    }
    let out = child.wait_with_output().map_err(open_error)?;
    match read_error {
        Some(e) => Err(open_error(e)),
        None if out.status.success() => Ok(()),
        None => Err(open_error(String::from_utf8_lossy(&out.stderr).trim())),
    }
}

/// Only ordinary files: a link in a package could point anywhere.
fn is_plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// Size and SHA-256 of a file.
fn fingerprint(path: &Path) -> std::io::Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        size += count as u64;
    }
    let digest = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((size, digest))
}

/// Copies what belongs to the package, and nothing else, and writes the manifest.
fn stage(from: &Path, to: &Path, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let licences = to.join("licenses");
    fs::create_dir_all(&licences).map_err(save_error)?;
    let mut manifest = String::new();
    for (index, name) in PROGRAMS.into_iter().enumerate() {
        let source = program(from, name);
        if !is_plain_file(&source) {
            return Err(wrong_package());
        }
        let copy = program(to, name);
        fs::copy(source, &copy).map_err(save_error)?;
        let (size, digest) = fingerprint(&copy).map_err(save_error)?;
        manifest.push_str(&format!("{digest} {size} {name}\n"));
        progress((index + 1) as f32 / PROGRAMS.len() as f32);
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
    fs::write(to.join(MANIFEST), manifest).map_err(save_error)
}

/// Every program listed at installation is still there, unchanged.
fn check_manifest(dir: &Path) -> Result<(), String> {
    let manifest = fs::read_to_string(dir.join(MANIFEST))
        .map_err(|_| tr!("ffmpeg_setup.interrupted").to_string())?;
    for name in PROGRAMS {
        let expected = manifest.lines().find_map(|line| {
            let mut fields = line.split(' ');
            let (digest, size) = (fields.next()?, fields.next()?.parse::<u64>().ok()?);
            (fields.next()? == name).then(|| (size, digest.to_string()))
        });
        let actual = fingerprint(&program(dir, name)).ok();
        if actual.is_none() {
            return Err(trf!("ffmpeg_setup.file_missing", name = name));
        }
        if actual != expected {
            return Err(trf!("ffmpeg_setup.file_changed", name = name));
        }
    }
    Ok(())
}

/// Each program must run here, and FFmpeg must have what Cutlet needs.
fn verify(commands: &[PathBuf; 3], mut progress: impl FnMut(f32)) -> Result<(), String> {
    // (program, argument, what its output must mention)
    let checks = [
        (0, "-version", ""),
        (1, "-version", ""),
        (2, "-version", ""),
        (0, "-encoders", "libx264"),
        (0, "-filters", "drawtext"),
    ];
    for (done, (index, argument, needed)) in checks.into_iter().enumerate() {
        let name = PROGRAMS[index];
        let out = Command::new(&commands[index])
            .args(["-hide_banner", argument])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => trf!("ffmpeg_setup.file_missing", name = name),
                _ => trf!("ffmpeg_setup.does_not_work", name = name),
            })?;
        if !out.status.success() {
            return Err(trf!("ffmpeg_setup.does_not_work", name = name));
        }
        if !String::from_utf8_lossy(&out.stdout).contains(needed) {
            return Err(trf!("ffmpeg_setup.lacks", name = name, feature = needed));
        }
        progress((done + 1) as f32 / checks.len() as f32);
    }
    Ok(())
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
    fn tells_installed_from_missing_and_defective() {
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
        let good = pack("good", &PROGRAMS);
        let installed = Health::Installed(Source::Cutlet);
        let check_copy = |target: &Path| check(target, None, &programs_in(target), false);
        assert_eq!(check_copy(&target), Health::Missing);

        // Programs that are on the computer already count as installed.
        let system = programs_in(&root.join("good"));
        assert_eq!(
            check(&target, None, &system, false),
            Health::Installed(Source::System)
        );
        fs::remove_file(&system[2]).unwrap();
        assert!(matches!(
            check(&target, None, &system, false),
            Health::Defective(_)
        ));

        let mut steps = Vec::new();
        install(&good, &target, |p| steps.push(p)).unwrap();
        assert_eq!(check_copy(&target), installed);
        assert!(steps.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(steps.last(), Some(&1.0));

        // A failed installation leaves the working copy alone.
        assert!(install(&pack("partial", &["ffmpeg"]), &target, |_| {}).is_err());
        assert_eq!(check_copy(&target), installed);

        fs::remove_file(target.join("ffplay")).unwrap();
        assert!(matches!(check_copy(&target), Health::Defective(_)));
        install(&good, &target, |_| {}).unwrap();
        fs::write(target.join("ffprobe"), "cut short").unwrap();
        assert!(matches!(check_copy(&target), Health::Defective(_)));

        // Interrupted before anything was put in place.
        fs::remove_dir_all(&target).unwrap();
        fs::create_dir_all(unpack_dir(&target)).unwrap();
        assert!(matches!(check_copy(&target), Health::Defective(_)));
        let _ = fs::remove_dir_all(&root);
    }
}
