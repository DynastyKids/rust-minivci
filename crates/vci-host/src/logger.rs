//! Tiny append-only file logger (no background threads: safe inside a DLL).
use log::{LevelFilter, Log, Metadata, Record};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

struct FileLogger {
    file: Mutex<Option<File>>,
    also_stderr: bool,
}

static LOGGER: OnceLock<FileLogger> = OnceLock::new();

impl Log for FileLogger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= log::max_level()
    }
    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let secs = now.as_secs();
        let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
        let line = format!(
            "{h:02}:{m:02}:{s:02}.{:03} UTC [{:5}] [pid {}] {}\n",
            now.subsec_millis(),
            r.level(),
            std::process::id(),
            r.args()
        );
        if let Ok(mut g) = self.file.lock() {
            if let Some(f) = g.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
        if self.also_stderr {
            eprint!("{line}");
        }
    }
    fn flush(&self) {
        if let Ok(mut g) = self.file.lock() {
            if let Some(f) = g.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

pub fn parse_level(s: &str) -> LevelFilter {
    s.parse().unwrap_or(LevelFilter::Info)
}

/// Install the logger once per process. Later calls only adjust the level.
pub fn init(path: Option<&Path>, level: LevelFilter, also_stderr: bool) {
    let file = path.and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok());
    let lg = LOGGER.get_or_init(|| FileLogger { file: Mutex::new(file), also_stderr });
    let _ = log::set_logger(lg);
    log::set_max_level(level);
}
