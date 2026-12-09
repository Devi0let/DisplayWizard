//! Append-only log with one file per week.
//!
//! Display problems happen while nobody is watching - a monitor comes back from standby with a
//! timing it cannot lock, something re-arranges the desktop three seconds after we did - so the
//! interesting evidence is always in the past. This writes a line per event to
//! `%APPDATA%\DisplayWizard\logs\displaywizard-<monday>.log`, keeps the last eight weeks and drops the
//! rest.
//!
//! Logging must never be the reason the app misbehaves: every failure here is swallowed, and a
//! log that cannot be opened simply means no logging.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime};

/// How many weekly files to keep.
const KEEP_WEEKS: usize = 8;

struct Sink {
    file: Option<File>,
    /// Monday of the week the open file belongs to, as `YYYY-MM-DD`.
    week: String,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

/// Write one line. Use through [`crate::logline!`].
pub fn record(args: std::fmt::Arguments<'_>) {
    let now = unsafe { local_time() };
    let stamp = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    );
    let week = monday_of(&now);

    let sink = SINK.get_or_init(|| {
        Mutex::new(Sink {
            file: None,
            week: String::new(),
        })
    });
    let Ok(mut sink) = sink.lock() else {
        return;
    };

    if sink.file.is_none() || sink.week != week {
        sink.file = open_for_week(&week);
        sink.week = week;
        prune();
    }
    if let Some(file) = sink.file.as_mut() {
        // A dropped line is better than a stalled app, so errors go nowhere.
        let _ = writeln!(file, "{stamp}  {args}");
        let _ = file.flush();
    }
}

/// `logline!("...", ...)` - same formatting as `println!`.
#[macro_export]
macro_rules! logline {
    ($($arg:tt)*) => {
        $crate::log::record(format_args!($($arg)*))
    };
}

pub fn directory() -> Option<PathBuf> {
    let dir = crate::config::config_dir().ok()?.join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Path of the file the current week writes to.
pub fn current_path() -> Option<PathBuf> {
    let now = unsafe { local_time() };
    Some(directory()?.join(format!("displaywizard-{}.log", monday_of(&now))))
}

fn open_for_week(week: &str) -> Option<File> {
    let path = directory()?.join(format!("displaywizard-{week}.log"));
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// Keep the most recent [`KEEP_WEEKS`] files; the names sort chronologically.
fn prune() {
    let Some(dir) = directory() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut logs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("displaywizard-") && name.ends_with(".log"))
        })
        .collect();
    if logs.len() <= KEEP_WEEKS {
        return;
    }
    logs.sort();
    for old in &logs[..logs.len() - KEEP_WEEKS] {
        let _ = std::fs::remove_file(old);
    }
}

unsafe fn local_time() -> SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

/// Monday of `now`'s week, as `YYYY-MM-DD`. Date arithmetic goes through FILETIME rather than
/// by hand, so month and year boundaries take care of themselves.
fn monday_of(now: &SYSTEMTIME) -> String {
    // SYSTEMTIME counts Sunday as 0; ISO weeks start on Monday.
    let back = (now.wDayOfWeek + 6) % 7;
    let mut filetime = FILETIME::default();
    if unsafe { SystemTimeToFileTime(now, &mut filetime) }.is_err() {
        return format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
    }

    const DAY: u64 = 24 * 60 * 60 * 10_000_000; // one day in 100 ns ticks
    let ticks = ((filetime.dwHighDateTime as u64) << 32 | filetime.dwLowDateTime as u64)
        .saturating_sub(back as u64 * DAY);
    let shifted = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };

    let mut monday = SYSTEMTIME::default();
    if unsafe { FileTimeToSystemTime(&shifted, &mut monday) }.is_err() {
        return format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
    }
    format!(
        "{:04}-{:02}-{:02}",
        monday.wYear, monday.wMonth, monday.wDay
    )
}
