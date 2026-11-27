//! The memory log: every 15 minutes (the first after one) Sail writes down
//! how much memory it uses, to find what grows over days.
//!
//! In `memory/` inside the data folder:
//! - `memory-log.csv`: one line per sample, to open in Numbers: totals,
//!   Sail's own memory by kind, the tabs awake and asleep, the heaviest page;
//! - `memory-AAAA-MM-GG.jsonl`: the same with every process and every tab,
//!   one file a day.
//!
//! Sizes are as Activity Monitor counts them (`phys_footprint`), in MB.
//! `SAIL_MEMORY_LOG_SECONDS` changes the interval, for trials.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::App;
use sail_webkit::processes::{self, Breakdown, ProcessMemory};
use serde::Serialize;

use crate::library;
use crate::paths;
use crate::settings::Settings;

const INTERVAL: Duration = Duration::from_secs(15 * 60);
const FIRST: Duration = Duration::from_secs(60);
const MB: f64 = 1024. * 1024.;

/// What the log needs of one tab.
#[derive(Clone, Debug, Serialize)]
pub struct TabSample {
    /// The site, without `www.`; the full address is not written down.
    pub site: String,
    pub awake: bool,
    /// In view, beside it, or docked.
    pub shown: bool,
    pub favorite: bool,
    pub playing: bool,
    /// The page's process, while awake.
    #[serde(skip)]
    pub pid: Option<i32>,
}

#[derive(Serialize)]
struct TabLine {
    #[serde(flatten)]
    tab: TabSample,
    /// The page's process memory; shared by the tabs of one process.
    mb: Option<u32>,
}

#[derive(Serialize)]
struct ProcessLine {
    pid: i32,
    name: String,
    mb: u32,
}

#[derive(Serialize)]
struct Sample {
    time: String,
    uptime_minutes: u64,
    total_mb: u32,
    sail_mb: u32,
    pages_mb: u32,
    gpu_mb: u32,
    network_mb: u32,
    sail_graphics_mb: u32,
    sail_iosurface_mb: u32,
    sail_iosurface_reclaimable_mb: u32,
    sail_malloc_mb: u32,
    sail_webkit_malloc_mb: u32,
    windows: usize,
    tabs_awake: usize,
    tabs_asleep: usize,
    pressure: String,
    processes: Vec<ProcessLine>,
    tabs: Vec<TabLine>,
}

pub fn init(cx: &mut App) {
    let interval = std::env::var("SAIL_MEMORY_LOG_SECONDS")
        .ok()
        .and_then(|seconds| seconds.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(INTERVAL);
    let started = launched();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST.min(interval)).await;
        loop {
            let gathered = cx.update(|cx| cx.global::<Settings>().memory_log.then(|| gather(cx)));
            if let Some((tabs, windows)) = gathered {
                let uptime = started.elapsed();
                let pressure = format!("{:?}", sail_webkit::system::memory_pressure()).to_lowercase();
                cx.background_executor()
                    .spawn(async move { write_sample(tabs, windows, uptime, pressure) })
                    .await;
            }
            cx.background_executor().timer(interval).await;
        }
    })
    .detach();
}

/// Writes a sample now, whatever the interval and the setting.
pub fn sample_now(cx: &mut App) {
    let (tabs, windows) = gather(cx);
    let pressure = format!("{:?}", sail_webkit::system::memory_pressure()).to_lowercase();
    let uptime = launched().elapsed();
    cx.background_executor()
        .spawn(async move { write_sample(tabs, windows, uptime, pressure) })
        .detach();
}

/// Shows the log: the table in its app (Numbers), or the folder while
/// nothing is written yet.
pub fn show() {
    let dir = folder();
    let csv = dir.join("memory-log.csv");
    let target = if csv.exists() { csv } else { dir };
    let _ = std::process::Command::new("/usr/bin/open").arg(target).status();
}

/// When Sail started, for the minutes since launch.
fn launched() -> Instant {
    static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *STARTED.get_or_init(Instant::now)
}

/// The log's folder, made if missing.
pub fn folder() -> PathBuf {
    paths::data_subdir("memory")
}

fn gather(cx: &App) -> (Vec<TabSample>, usize) {
    let browsers = library::browsers(cx);
    let tabs = browsers
        .iter()
        .flat_map(|browser| browser.read(cx).memory_tabs())
        .collect();
    (tabs, browsers.len())
}

fn write_sample(tabs: Vec<TabSample>, windows: usize, uptime: Duration, pressure: String) {
    let processes = processes::app_processes();
    let breakdown = processes::breakdown().unwrap_or_default();
    let sample = sample(&processes, breakdown, tabs, windows, uptime, pressure);
    let dir = folder();
    if let Err(error) = append(&dir, &sample) {
        eprintln!("sail: the memory log could not be written: {error}");
    }
}

fn mb(bytes: u64) -> u32 {
    (bytes as f64 / MB).round() as u32
}

fn sample(
    processes: &[ProcessMemory],
    breakdown: Breakdown,
    tabs: Vec<TabSample>,
    windows: usize,
    uptime: Duration,
    pressure: String,
) -> Sample {
    let sum = |kind: &str| -> u64 {
        processes
            .iter()
            .filter(|process| process.name.contains(kind))
            .map(|process| process.footprint)
            .sum()
    };
    let by_pid: HashMap<i32, u64> = processes.iter().map(|process| (process.pid, process.footprint)).collect();
    let own = processes
        .iter()
        .filter(|process| !process.name.starts_with("com.apple.WebKit"))
        .map(|process| process.footprint)
        .sum();
    let tabs_awake = tabs.iter().filter(|tab| tab.awake).count();
    Sample {
        time: local_time(),
        uptime_minutes: uptime.as_secs() / 60,
        total_mb: mb(processes.iter().map(|process| process.footprint).sum()),
        sail_mb: mb(own),
        pages_mb: mb(sum("WebContent")),
        gpu_mb: mb(sum("WebKit.GPU")),
        network_mb: mb(sum("WebKit.Networking")),
        sail_graphics_mb: mb(breakdown.graphics),
        sail_iosurface_mb: mb(breakdown.iosurface),
        sail_iosurface_reclaimable_mb: mb(breakdown.iosurface_reclaimable),
        sail_malloc_mb: mb(breakdown.malloc),
        sail_webkit_malloc_mb: mb(breakdown.webkit_malloc),
        windows,
        tabs_awake,
        tabs_asleep: tabs.len() - tabs_awake,
        pressure,
        processes: processes
            .iter()
            .map(|process| ProcessLine {
                pid: process.pid,
                name: process.name.clone(),
                mb: mb(process.footprint),
            })
            .collect(),
        tabs: tabs
            .into_iter()
            .map(|tab| TabLine {
                mb: tab.pid.and_then(|pid| by_pid.get(&pid)).map(|bytes| mb(*bytes)),
                tab,
            })
            .collect(),
    }
}

const CSV_HEADER: &str = "ora,minuti_acceso,totale_mb,sail_mb,pagine_mb,gpu_mb,rete_mb,\
sail_grafica_mb,sail_iosurface_mb,sail_iosurface_recuperabile_mb,sail_malloc_mb,\
sail_webkit_malloc_mb,finestre,schede_sveglie,schede_addormentate,pressione,pagina_piu_pesante";

fn csv_line(sample: &Sample) -> String {
    let heaviest = sample
        .tabs
        .iter()
        .filter_map(|tab| tab.mb.map(|mb| (mb, tab.tab.site.as_str())))
        .max_by_key(|(mb, _)| *mb)
        .map(|(mb, site)| format!("{site} {mb} MB"))
        .unwrap_or_default();
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},\"{}\"",
        sample.time,
        sample.uptime_minutes,
        sample.total_mb,
        sample.sail_mb,
        sample.pages_mb,
        sample.gpu_mb,
        sample.network_mb,
        sample.sail_graphics_mb,
        sample.sail_iosurface_mb,
        sample.sail_iosurface_reclaimable_mb,
        sample.sail_malloc_mb,
        sample.sail_webkit_malloc_mb,
        sample.windows,
        sample.tabs_awake,
        sample.tabs_asleep,
        sample.pressure,
        heaviest.replace('"', "'"),
    )
}

fn append(dir: &Path, sample: &Sample) -> std::io::Result<()> {
    let csv = dir.join("memory-log.csv");
    let new = !csv.exists();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&csv)?;
    if new {
        writeln!(file, "{CSV_HEADER}")?;
    }
    writeln!(file, "{}", csv_line(sample))?;
    let day = sample.time.get(..10).unwrap_or("oggi");
    let mut detail = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("memory-{day}.jsonl")))?;
    writeln!(detail, "{}", serde_json::to_string(sample).unwrap_or_default())?;
    Ok(())
}

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const std::ffi::c_char,
}

unsafe extern "C" {
    fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
}

/// Now, in the Mac's time zone: `2026-11-27 15:30:00`.
fn local_time() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default();
    let mut tm = Tm {
        sec: 0,
        min: 0,
        hour: 0,
        mday: 0,
        mon: 0,
        year: 0,
        wday: 0,
        yday: 0,
        isdst: 0,
        gmtoff: 0,
        zone: std::ptr::null(),
    };
    // SAFETY: both pointers are valid for the call.
    if unsafe { localtime_r(&seconds, &mut tm) }.is_null() {
        return seconds.to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.year + 1900,
        tm.mon + 1,
        tm.mday,
        tm.hour,
        tm.min,
        tm.sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(site: &str, awake: bool, pid: Option<i32>) -> TabSample {
        TabSample {
            site: site.into(),
            awake,
            shown: false,
            favorite: false,
            playing: false,
            pid,
        }
    }

    #[test]
    fn a_sample_adds_up_and_names_the_heaviest_page() {
        const M: u64 = 1024 * 1024;
        let processes = [
            ProcessMemory { pid: 1, name: "sail".into(), footprint: 150 * M },
            ProcessMemory { pid: 2, name: "com.apple.WebKit.WebContent".into(), footprint: 600 * M },
            ProcessMemory { pid: 3, name: "com.apple.WebKit.WebContent".into(), footprint: 80 * M },
            ProcessMemory { pid: 4, name: "com.apple.WebKit.GPU".into(), footprint: 30 * M },
            ProcessMemory { pid: 5, name: "com.apple.WebKit.Networking".into(), footprint: 10 * M },
        ];
        let tabs = vec![
            tab("youtube.com", true, Some(2)),
            tab("github.com", true, Some(3)),
            tab("gmail.com", false, None),
        ];
        let sample = sample(&processes, Breakdown::default(), tabs, 1, Duration::from_secs(3600), "normal".into());
        assert_eq!(sample.total_mb, 870);
        assert_eq!(sample.sail_mb, 150);
        assert_eq!(sample.pages_mb, 680);
        assert_eq!(sample.gpu_mb, 30);
        assert_eq!(sample.network_mb, 10);
        assert_eq!((sample.tabs_awake, sample.tabs_asleep), (2, 1));
        assert_eq!(sample.uptime_minutes, 60);
        let line = csv_line(&sample);
        assert!(line.ends_with("\"youtube.com 600 MB\""));
        assert_eq!(line.split(',').count(), CSV_HEADER.split(',').count());
    }

    #[test]
    fn the_time_is_local_and_readable() {
        let time = local_time();
        assert_eq!(time.len(), 19);
        assert_eq!(&time[4..5], "-");
        assert_eq!(&time[13..14], ":");
    }
}
