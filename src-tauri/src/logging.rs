//! File logging setup for `%APPDATA%\cv.rafanuf.recnow\recnow.log`.

use std::fs::OpenOptions;
use std::path::PathBuf;

use simplelog::{Config, LevelFilter, WriteLogger};

pub const APP_IDENTIFIER: &str = "cv.rafanuf.recnow";

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_IDENTIFIER)
}

pub fn log_file_path() -> PathBuf {
    app_data_dir().join("recnow.log")
}

pub fn init_logging() {
    let dir = app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let log_path = dir.join("recnow.log");

    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = WriteLogger::init(LevelFilter::Info, Config::default(), file);
    }
}
