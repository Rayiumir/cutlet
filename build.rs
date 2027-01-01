//! Embeds the application icon in cutlet.exe, so that the desktop shortcut, the taskbar and
//! Explorer show it.

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/cutlet.res");
    let is = |key: &str, value: &str| std::env::var(key).is_ok_and(|v| v == value);
    // The MSVC linker takes a compiled resource file as it is. `cutlet.res` is made from
    // cutlet.rc: llvm-rc /FO cutlet.res cutlet.rc  (or rc.exe)
    if is("CARGO_CFG_TARGET_OS", "windows") && is("CARGO_CFG_TARGET_ENV", "msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
        println!("cargo:rustc-link-arg-bins={dir}/packaging/windows/cutlet.res");
    }
}
