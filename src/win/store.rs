//! `%APPDATA%\jackflip\config.ini`, written atomically (temp file + rename).

use jackflip::settings::{Settings, parse, serialize};
use std::path::PathBuf;

pub fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(PathBuf::from))
        })
        .unwrap_or_default();
    base.join("jackflip").join("config.ini")
}

/// `None` means first run (no file yet).
pub fn load() -> Option<Settings> {
    let bytes = std::fs::read(path()).ok()?;
    Some(parse(&String::from_utf8_lossy(&bytes)))
}

pub fn save(s: &Settings) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("ini.tmp");
    if std::fs::write(&tmp, serialize(s)).is_ok() && std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
