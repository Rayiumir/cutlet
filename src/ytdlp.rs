//! نسخه‌ی مستقل yt-dlp (بدون پایتون و pipx) که خود برنامه دانلود و نگه می‌دارد.
//! همه‌ی توابع مسدودکننده‌اند و بیرون از ترد UI صدا زده می‌شوند.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use sha2::{Digest, Sha256};

const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const MAX_BYTES: u64 = 200 * 1024 * 1024;

/// در هر لحظه فقط یک دانلود.
static DOWNLOAD: Mutex<()> = Mutex::new(());

/// نام فایل رسمی هر سیستم‌عامل در صفحه‌ی release.
fn asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Ok("yt-dlp_linux"),
        ("linux", "aarch64") => Ok("yt-dlp_linux_aarch64"),
        ("windows", "x86_64") => Ok("yt-dlp.exe"),
        ("macos", _) => Ok("yt-dlp_macos"),
        (os, arch) => Err(trf!(
            "ytdlp.automatic_yt_dlp_download_is",
            os = os,
            arch = arch
        )),
    }
}

fn file_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// پوشه‌ی `tools` کنار فایل اجرایی برنامه؛ اگر آنجا قابل نوشتن نباشد
/// (مثلا نصب در `/usr/bin`)، پوشه‌ی داده‌ی کاربر.
fn candidates() -> Vec<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("tools")));
    let data = std::env::var_os("XDG_DATA_HOME")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
        .map(|dir| dir.join("kick-clipper"));
    beside.into_iter().chain(data).collect()
}

fn installed_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(file_name()))
        .find(|path| path.is_file())
}

/// نسخه‌ی دانلودشده، اگر هست.
pub fn installed() -> Option<PathBuf> {
    installed_in(&candidates())
}

/// مسیر yt-dlp برای اجرا: متغیر `YTDLP`، سپس نسخه‌ی موجود، وگرنه دانلود.
pub fn ensure(proxy: Option<&str>, progress: impl FnMut(u8)) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("YTDLP") {
        return Ok(path.into());
    }
    let _guard = DOWNLOAD.lock().unwrap_or_else(|e| e.into_inner());
    match installed() {
        Some(path) => Ok(path),
        None => download(proxy, progress),
    }
}

/// دانلود آخرین نسخه، حتی اگر نسخه‌ای موجود باشد.
pub fn update(proxy: Option<&str>, progress: impl FnMut(u8)) -> Result<PathBuf, String> {
    let _guard = DOWNLOAD.lock().unwrap_or_else(|e| e.into_inner());
    download(proxy, progress)
}

fn writable_dir() -> Result<PathBuf, String> {
    candidates()
        .into_iter()
        .find(|dir| {
            let probe = dir.join(".write-test");
            let ok = fs::create_dir_all(dir).is_ok() && File::create(&probe).is_ok();
            let _ = fs::remove_file(probe);
            ok
        })
        .ok_or_else(|| tr!("ytdlp.no_writable_folder_found_to").into())
}

/// پروکسی فیلد برنامه، وگرنه متغیرهای محیطی سیستم (پیش‌فرض ureq).
fn agent(proxy: Option<&str>) -> Result<ureq::Agent, String> {
    // گواهی‌های خود سیستم‌عامل، مثل curl و مرورگر.
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let mut config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(15 * 60)));
    if let Some(proxy) = proxy {
        let proxy = ureq::Proxy::new(proxy).map_err(|e| trf!("ytdlp.proxy", e = e))?;
        config = config.proxy(Some(proxy));
    }
    Ok(config.build().into())
}

fn network_error(e: ureq::Error) -> String {
    trf!("ytdlp.could_not_download_yt_dlp", e = e)
}

/// خط `<sha256>  <name>` از فایل `SHA2-256SUMS`
fn expected_hash<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim() == name && hash.len() == 64).then_some(hash)
    })
}

fn download(proxy: Option<&str>, mut progress: impl FnMut(u8)) -> Result<PathBuf, String> {
    let name = asset()?;
    let agent = agent(proxy)?;
    let sums = agent
        .get(format!("{RELEASE}/SHA2-256SUMS"))
        .call()
        .map_err(network_error)?
        .body_mut()
        .read_to_string()
        .map_err(network_error)?;
    let expected = expected_hash(&sums, name).ok_or(tr!("ytdlp.no_checksum_found_for_the"))?;

    let mut response = agent
        .get(format!("{RELEASE}/{name}"))
        .call()
        .map_err(network_error)?;
    let total = response.body().content_length();
    let reader = response.body_mut().with_config().limit(MAX_BYTES).reader();

    let dir = writable_dir()?;
    let part = dir.join(format!("{}.part", file_name()));
    let target = dir.join(file_name());
    let result = save_verified(reader, &part, expected, total, &mut progress).and_then(|()| {
        make_executable(&part)
            .and_then(|()| fs::rename(&part, &target))
            .map_err(|e| trf!("ytdlp.could_not_save_yt_dlp", e = e))
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result.map(|()| target)
}

/// فایل را می‌نویسد و فقط اگر SHA-256 درست باشد موفق است.
fn save_verified(
    mut reader: impl Read,
    path: &Path,
    expected: &str,
    total: Option<u64>,
    progress: &mut impl FnMut(u8),
) -> Result<(), String> {
    let io = |e: std::io::Error| trf!("ytdlp.the_yt_dlp_download_was", e = e);
    let mut file = File::create(path).map_err(io)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let (mut done, mut shown) = (0u64, 0u8);
    loop {
        let n = reader.read(&mut buffer).map_err(io)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n]).map_err(io)?;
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
    file.sync_all().map_err(io)?;
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(tr!("ytdlp.the_downloaded_file_is_incomplete").into())
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_exact_asset_hash() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let sums = format!("{a}  yt-dlp_linux_aarch64\n{b}  yt-dlp_linux\n");
        assert_eq!(expected_hash(&sums, "yt-dlp_linux"), Some(b.as_str()));
        assert_eq!(expected_hash(&sums, "yt-dlp.exe"), None);
    }

    #[test]
    fn rejects_a_wrong_checksum() {
        let path = std::env::temp_dir().join(format!("kc-sum-{}", std::process::id()));
        // SHA-256 رشته‌ی "abc"
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(save_verified(&b"abc"[..], &path, abc, Some(3), &mut |_| {}).is_ok());
        assert!(save_verified(&b"abd"[..], &path, abc, None, &mut |_| {}).is_err());
        fs::remove_file(path).unwrap();
    }

    /// دانلود واقعی از GitHub: `cargo test -- --ignored downloads`
    #[test]
    #[ignore]
    fn downloads_the_real_release() {
        let mut last = 0;
        let path = update(None, |p| last = p).unwrap();
        let out = std::process::Command::new(&path)
            .arg("--list-impersonate-targets")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("curl_cffi"));
        assert_eq!(last, 100);
        fs::remove_file(path).unwrap();
    }
}
