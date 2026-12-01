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

    const LABEL: &str = "io.github.dockbat";

    fn plist() -> Option<PathBuf> {
        Some(
            dirs::home_dir()?
                .join("Library/LaunchAgents")
                .join(format!("{LABEL}.plist")),
        )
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
    const NAME: &str = "DockBat";

    pub fn enabled() -> bool {
        hidden(Command::new("reg").args(["query", KEY, "/v", NAME]))
            .output()
            .is_ok_and(|o| o.status.success())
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
    pub fn enabled() -> bool {
        false
    }
    pub fn set(_: bool) -> std::io::Result<()> {
        Err(std::io::Error::other("unsupported platform"))
    }
}

pub use autostart_imp::{enabled as autostart_enabled, set as set_autostart};
