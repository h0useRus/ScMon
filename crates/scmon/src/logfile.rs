//! Technical log `ScMon.log` next to the settings; the previous run is kept as
//! `ScMon.old.log`. Messages are English. How much is written follows `general.log_level`.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use log::{LevelFilter, Log, Metadata, Record};
use scmon_model::LogLevel;

static LEVEL: AtomicU8 = AtomicU8::new(1);

struct FileLog(Mutex<File>);

/// Most detailed level for our code and for libraries (which stay one step quieter).
fn filters(level: LogLevel) -> (LevelFilter, LevelFilter) {
    match level {
        LogLevel::All => (LevelFilter::Debug, LevelFilter::Info),
        LogLevel::Important => (LevelFilter::Info, LevelFilter::Warn),
        LogLevel::Critical => (LevelFilter::Warn, LevelFilter::Warn),
    }
}

fn level() -> LogLevel {
    match LEVEL.load(Ordering::Relaxed) {
        0 => LogLevel::All,
        1 => LogLevel::Important,
        _ => LogLevel::Critical,
    }
}

pub fn set_level(level: LogLevel) {
    LEVEL.store(level as u8, Ordering::Relaxed);
    log::set_max_level(filters(level).0);
}

fn enabled(level: LogLevel, metadata: &Metadata) -> bool {
    let ours = metadata.target().starts_with("scmon") || metadata.target().starts_with("ScMon");
    let (own, libraries) = filters(level);
    metadata.level() <= if ours { own } else { libraries }
}

impl Log for FileLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        enabled(level(), metadata)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {}: {}\r\n",
            timestamp(),
            record.level(),
            record.target(),
            record.args()
        );
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        if let Ok(mut f) = self.0.lock() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut f) = self.0.lock() {
            let _ = f.flush();
        }
    }
}

pub fn path() -> Option<PathBuf> {
    crate::settings::data_dir().map(|d| d.join("ScMon.log"))
}

pub fn init(level: LogLevel) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::rename(&path, path.with_extension("old.log"));
    let Ok(mut file) = File::create(&path) else {
        return;
    };
    let _ = write!(
        file,
        "{} INFO  ScMon: ScMon {} started, log level {level:?}\r\n",
        timestamp(),
        crate::VERSION
    );
    if log::set_boxed_logger(Box::new(FileLog(Mutex::new(file)))).is_ok() {
        set_level(level);
    }
}

/// UTC time like `2026-12-01 14:03:27.512Z` (no time zone database needed).
fn timestamp() -> String {
    let ms = crate::now_ms();
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        ms.rem_euclid(1000)
    )
}

/// Days since 1970-01-01 to (year, month, day) (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_423), (2025, 12, 1));
    }

    #[test]
    fn levels() {
        let m = |t: &'static str, l| Metadata::builder().target(t).level(l).build();
        assert!(enabled(LogLevel::All, &m("scmon::game", log::Level::Debug)));
        assert!(!enabled(LogLevel::Important, &m("hyper", log::Level::Info)));
        assert!(enabled(
            LogLevel::Important,
            &m("scmon::api", log::Level::Info)
        ));
    }
}
