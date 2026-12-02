//! A small log file next to the settings (`halodock.log`), for sleep/wake events and errors.
//! Kept under `MAX` bytes: when it grows past that it starts over.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const MAX: u64 = 256 * 1024;

pub fn path() -> PathBuf {
    crate::config::Config::path().with_file_name("halodock.log")
}

pub fn write(msg: &str) {
    eprintln!("{msg}");
    let path = path();
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX) {
        let _ = fs::remove_file(&path);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(
            f,
            "{} {msg}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        );
    }
}

/// `log!("...", args)` formats and writes a line.
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(&format!($($arg)*)) };
}
pub(crate) use log;
