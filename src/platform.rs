//! Small cross-platform OS helpers.

use std::path::Path;
use std::process::Command;

/// Keep console-subsystem helpers such as ffmpeg from opening a terminal
/// window next to the GUI app on Windows.
pub(crate) fn hide_console(command: &mut Command) {
    #[cfg(not(windows))]
    let _ = command;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Open the OS file manager with `path` selected (or its parent folder on Linux).
pub(crate) fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("That file is no longer on disk.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(|error| format!("Could not open Finder: {error}"))?;
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let escaped = format!("/select,\"{}\"", path.to_string_lossy());
        Command::new("explorer")
            .raw_arg(escaped)
            .spawn()
            .map_err(|error| format!("Could not open File Explorer: {error}"))?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = path.parent().unwrap_or(path);
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|error| format!("Could not open your file manager: {error}"))?;
        Ok(())
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = path;
        Err("Revealing files is not supported on this platform.".to_owned())
    }
}
