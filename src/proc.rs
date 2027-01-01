//! Starting other programs (ffmpeg, ffprobe, tar, …) without flashing a console window.

use std::ffi::OsStr;
use std::process::Command;

/// Like [`Command::new`], but on Windows the child gets no console window of its own.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
