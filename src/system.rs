//! Launch at login, done with built-in OS mechanisms (a LaunchAgent on macOS, the `Run`
//! registry key on Windows) so no extra libraries are needed.

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(target_os = "macos")]
mod autostart_imp {
    use std::path::PathBuf;

    const LABEL: &str = "io.github.halodock";
    /// The launch agent of versions up to 0.2, when the app was called DockBat.
    const LEGACY_LABEL: &str = "io.github.dockbat";

    fn agent(label: &str) -> Option<PathBuf> {
        Some(
            dirs::home_dir()?
                .join("Library/LaunchAgents")
                .join(format!("{label}.plist")),
        )
    }

    fn plist() -> Option<PathBuf> {
        agent(LABEL)
    }

    /// Replaces the old name's launch agent with one for this app.
    pub fn migrate() {
        if let Some(old) = agent(LEGACY_LABEL).filter(|p| p.exists()) {
            let _ = std::fs::remove_file(old);
            let _ = set(true);
        }
    }

    pub fn enabled() -> bool {
        plist().is_some_and(|p| p.exists())
    }

    pub fn set(on: bool) -> std::io::Result<()> {
        let path = plist().ok_or_else(|| std::io::Error::other("no home directory"))?;
        if !on {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let exe = std::env::current_exe()?;
        let exe = exe
            .to_string_lossy()
            .replace('&', "&amp;")
            .replace('<', "&lt;");
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(
            &path,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{LABEL}</string>
    <key>ProgramArguments</key><array><string>{exe}</string></array>
    <key>RunAtLoad</key><true/>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
            ),
        )
    }
}

#[cfg(windows)]
mod autostart_imp {
    use super::hidden;
    use std::process::Command;

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "HaloDock";
    /// The entry of versions up to 0.2, when the app was called DockBat.
    const LEGACY_NAME: &str = "DockBat";

    fn exists(name: &str) -> bool {
        hidden(Command::new("reg").args(["query", KEY, "/v", name]))
            .output()
            .is_ok_and(|o| o.status.success())
    }

    pub fn enabled() -> bool {
        exists(NAME)
    }

    /// Replaces the old name's entry with one for this app.
    pub fn migrate() {
        if exists(LEGACY_NAME) {
            let _ =
                hidden(Command::new("reg").args(["delete", KEY, "/v", LEGACY_NAME, "/f"])).status();
            let _ = set(true);
        }
    }

    pub fn set(on: bool) -> std::io::Result<()> {
        let status = if on {
            let exe = std::env::current_exe()?;
            let value = format!("\"{}\"", exe.display());
            hidden(
                Command::new("reg")
                    .args(["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &value, "/f"]),
            )
            .status()?
        } else {
            hidden(Command::new("reg").args(["delete", KEY, "/v", NAME, "/f"])).status()?
        };
        if status.success() || !on {
            Ok(())
        } else {
            Err(std::io::Error::other("reg.exe failed"))
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod autostart_imp {
    pub fn migrate() {}
    pub fn enabled() -> bool {
        false
    }
    pub fn set(_: bool) -> std::io::Result<()> {
        Err(std::io::Error::other("unsupported platform"))
    }
}

/// Makes this the only running copy. Returns false if another copy is running, after asking
/// it (through a named event) to call its `on_activate`, which shows the settings window.
#[cfg(windows)]
pub fn single_instance(on_activate: impl Fn() + Send + 'static) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
    };
    let name: Vec<u16> = "Local\\HaloDock.ShowSettings\0".encode_utf16().collect();
    // Auto-reset, initially unset. If the event exists, another copy created it.
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if handle.is_null() {
        return true;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { SetEvent(handle) };
        return false;
    }
    let handle = handle as usize; // the handle lives as long as the process
    std::thread::spawn(move || {
        while unsafe { WaitForSingleObject(handle as _, INFINITE) } == WAIT_OBJECT_0 {
            on_activate();
        }
    });
    true
}

/// Size in pixels of a notification area icon at the current display scale.
#[cfg(windows)]
pub fn tray_icon_size() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) };
    if (12..=64).contains(&n) { n as u32 } else { 16 }
}

/// Whether the taskbar uses the dark theme (the default on Windows 10 and 11).
#[cfg(windows)]
pub fn taskbar_is_dark() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let name: Vec<u16> = "SystemUsesLightTheme\0".encode_utf16().collect();
    let mut value: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut len,
        )
    };
    status != 0 || value == 0
}

pub use autostart_imp::{
    enabled as autostart_enabled, migrate as migrate_autostart, set as set_autostart,
};
