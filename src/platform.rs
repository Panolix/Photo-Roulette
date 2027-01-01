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

/// Human-readable path without the Windows verbatim `\\?\` prefix.
pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    {
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return rest.to_owned();
        }
    }
    text.into_owned()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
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
        let target = display_path(path);
        let escaped = format!("/select,\"{target}\"");
        Command::new("explorer")
            .raw_arg(escaped)
            .spawn()
            .map_err(|error| format!("Could not open File Explorer: {error}"))?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Stdio;
        let uri = file_uri(path);
        let dbus = Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
            ])
            .arg(format!("array:string:{uri}"))
            .arg("string:")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if dbus.is_ok_and(|status| status.success()) {
            return Ok(());
        }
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

#[cfg(all(test, windows))]
mod tests {
    use super::display_path;
    use std::path::Path;

    #[test]
    fn display_path_has_no_verbatim_prefix() {
        let text = display_path(Path::new(r"\\?\C:\photos\clip.jpg"));
        assert!(!text.starts_with(r"\\?\"));
        assert!(text.ends_with(r"C:\photos\clip.jpg"));
        let unc = display_path(Path::new(r"\\?\UNC\server\share\clip.jpg"));
        assert_eq!(unc, r"\\server\share\clip.jpg");
    }
}

/// Check that a restored window rectangle overlaps a connected display enough
/// to stay reachable. On Windows this enumerates the real monitors.
pub(crate) fn window_rect_visible(pos: [f32; 2], size: [f32; 2]) -> bool {
    if !pos.iter().all(|value| value.is_finite()) {
        return false;
    }
    // `size` is only consulted by the Windows monitor enumeration and the
    // Linux xrandr overlap check; macOS uses the sane-bounds fallback.
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = size;
    #[cfg(windows)]
    {
        use std::ffi::c_void;

        type Hmonitor = *mut c_void;
        type Hdc = *mut c_void;

        #[repr(C)]
        struct NativeRect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }

        #[repr(C)]
        struct MonitorInfo {
            cb_size: u32,
            rc_monitor: NativeRect,
            rc_work: NativeRect,
            dw_flags: u32,
        }

        type MonitorProc = unsafe extern "system" fn(Hmonitor, Hdc, *mut NativeRect, isize) -> i32;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn EnumDisplayMonitors(
                hdc: Hdc,
                clip: *const NativeRect,
                callback: Option<MonitorProc>,
                lparam: isize,
            ) -> i32;
            fn GetMonitorInfoW(monitor: Hmonitor, info: *mut MonitorInfo) -> i32;
        }

        unsafe extern "system" fn check_monitor(
            monitor: Hmonitor,
            _hdc: Hdc,
            _clip: *mut NativeRect,
            lparam: isize,
        ) -> i32 {
            let search = unsafe { &mut *(lparam as *mut (NativeRect, bool)) };
            let mut info = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: NativeRect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                rc_work: NativeRect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                dw_flags: 0,
            };
            let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
            if ok != 0 {
                let w = search.0.right.min(info.rc_monitor.right)
                    - search.0.left.max(info.rc_monitor.left);
                let h = search.0.bottom.min(info.rc_monitor.bottom)
                    - search.0.top.max(info.rc_monitor.top);
                if w >= 120 && h >= 60 {
                    search.1 = true;
                    return 0;
                }
            }
            1
        }

        let monitor = NativeRect {
            left: pos[0].round() as i32,
            top: pos[1].round() as i32,
            right: (pos[0] + size[0].max(200.0)).round() as i32,
            bottom: (pos[1] + size[1].max(120.0)).round() as i32,
        };
        let mut search = (monitor, false);
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(check_monitor),
                &mut search as *mut _ as isize,
            );
        }
        search.1
    }
    #[cfg(not(windows))]
    {
        let within_sane_bounds =
            pos[0] > -10_000.0 && pos[1] > -10_000.0 && pos[0] < 20_000.0 && pos[1] < 20_000.0;
        if !within_sane_bounds {
            return false;
        }
        #[cfg(target_os = "linux")]
        {
            // On X11 query active monitor geometry so a window saved on a
            // disconnected external display is re-centered instead. Wayland
            // compositors own placement, so leave the sane-bounds value.
            let on_x11 = std::env::var_os("DISPLAY").is_some()
                && std::env::var_os("WAYLAND_DISPLAY").is_none();
            if on_x11
                && let Ok(output) = Command::new("xrandr").arg("--listmonitors").output()
                && output.status.success()
            {
                let text = String::from_utf8_lossy(&output.stdout);
                let monitors = parse_xrandr_monitors(&text);
                if !monitors.is_empty() {
                    let left = pos[0].round() as i32;
                    let top = pos[1].round() as i32;
                    let right = (pos[0] + size[0].max(200.0)).round() as i32;
                    let bottom = (pos[1] + size[1].max(120.0)).round() as i32;
                    return monitors.iter().any(|&(ml, mt, mr, mb)| {
                        let w = right.min(mr) - left.max(ml);
                        let h = bottom.min(mb) - top.max(mt);
                        w >= 120 && h >= 60
                    });
                }
            }
        }
        true
    }
}

#[cfg(target_os = "linux")]
fn parse_signed(value: &str) -> Option<i32> {
    let bytes = value.as_bytes();
    let (sign, digits) = match bytes.first()? {
        b'+' => (1, &value[1..]),
        b'-' => (-1, &value[1..]),
        _ => (1, value),
    };
    digits.parse::<i32>().ok().map(|number| number * sign)
}

#[cfg(target_os = "linux")]
fn parse_xrandr_monitors(output: &str) -> Vec<(i32, i32, i32, i32)> {
    let mut monitors = Vec::new();
    for line in output.lines().skip(1) {
        let Some(token) = line
            .split_whitespace()
            .find(|token| token.contains('x') && token.contains('/'))
        else {
            continue;
        };
        let Some((width_part, rest)) = token.split_once('x') else {
            continue;
        };
        let Some((height_part, after_slash)) = rest.split_once('/') else {
            continue;
        };
        let (Ok(width), Ok(height)) = (
            width_part.split('/').next().unwrap_or("").parse::<i32>(),
            height_part.parse::<i32>(),
        ) else {
            continue;
        };
        let mut offset = 0usize;
        let bytes = after_slash.as_bytes();
        while offset < bytes.len() && bytes[offset].is_ascii_digit() {
            offset += 1;
        }
        let coords = &after_slash[offset..];
        let Some(second_sign) = coords[1..].find(['+', '-']).map(|index| index + 1) else {
            continue;
        };
        let (Some(x), Some(y)) = (
            parse_signed(&coords[..second_sign]),
            parse_signed(&coords[second_sign..]),
        ) else {
            continue;
        };
        monitors.push((x, y, x.saturating_add(width), y.saturating_add(height)));
    }
    monitors
}
