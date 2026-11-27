//! The day's things, shared by every window: the activities, the time
//! spent on each site, and the focus that keeps distracting sites away.
//! Kept in `activities.json` and `site-time.json`; the focus is in the
//! settings.

use std::time::Duration;

use gpui::{App, Global};
use sail_core::day::{Activity, Date, Moment, SiteTime, parse_activity};
use serde::{Deserialize, Serialize};

use crate::settings::{self, Settings};
use crate::{clock, paths};

/// How often changes are written down.
const SAVE_EVERY: Duration = Duration::from_secs(20);
/// Days of site time kept.
const KEEP_DAYS: i64 = 35;

/// The sites the focus keeps away, unless the author changes them.
pub const DISTRACTING: &[&str] =
    &["youtube.com", "instagram.com", "facebook.com", "x.com", "tiktok.com", "reddit.com", "twitch.tv"];

#[derive(Default, Serialize, Deserialize)]
struct Activities {
    next_id: u64,
    list: Vec<Activity>,
}

#[derive(Default)]
pub struct Day {
    activities: Activities,
    time: SiteTime,
    activities_dirty: bool,
    time_dirty: bool,
}

impl Global for Day {}

fn activities_path() -> std::path::PathBuf {
    paths::data_dir().join("activities.json")
}

fn time_path() -> std::path::PathBuf {
    paths::data_dir().join("site-time.json")
}

fn read<T: for<'a> Deserialize<'a> + Default>(path: std::path::PathBuf) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn now() -> Moment {
    let time = clock::now();
    Moment {
        date: Date::new(time.year, time.month, time.day),
        hour: time.hour,
        minute: time.minute,
    }
}

pub fn init(cx: &mut App) {
    let mut time: SiteTime = read(time_path());
    time.prune(now().date, KEEP_DAYS);
    cx.set_global(Day {
        activities: read(activities_path()),
        time,
        ..Default::default()
    });
    apply_focus(cx);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SAVE_EVERY).await;
            cx.update(|cx| {
                save(cx);
                // The focus ends by itself at its time.
                let ended = cx
                    .global::<Settings>()
                    .focus_until
                    .is_some_and(|until| until <= (crate::services::now_seconds().max(0) as u64));
                if ended {
                    end_focus(cx);
                }
            });
        }
    })
    .detach();
}

/// Writes down what changed.
pub fn save(cx: &mut App) {
    let day = cx.global_mut::<Day>();
    if std::mem::take(&mut day.activities_dirty)
        && let Ok(bytes) = serde_json::to_vec_pretty(&day.activities)
    {
        let _ = paths::write_atomically(&activities_path(), &bytes);
    }
    if std::mem::take(&mut day.time_dirty)
        && let Ok(bytes) = serde_json::to_vec(&day.time)
    {
        let _ = paths::write_atomically(&time_path(), &bytes);
    }
}

// MARK: Activities

/// Adds an activity written in words; its date is read from them.
pub fn add_activity(text: &str, cx: &mut App) -> Option<Activity> {
    let (words, due) = parse_activity(text.trim(), now());
    let words = if words.is_empty() { text.trim().to_string() } else { words };
    if words.is_empty() {
        return None;
    }
    let day = cx.global_mut::<Day>();
    day.activities.next_id += 1;
    let activity = Activity { id: day.activities.next_id, text: capitalized(&words), due, done: false };
    day.activities.list.push(activity.clone());
    day.activities_dirty = true;
    cx.refresh_windows();
    Some(activity)
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn toggle_activity(id: u64, cx: &mut App) {
    let day = cx.global_mut::<Day>();
    if let Some(activity) = day.activities.list.iter_mut().find(|activity| activity.id == id) {
        activity.done = !activity.done;
        day.activities_dirty = true;
    }
    cx.refresh_windows();
}

pub fn remove_activity(id: u64, cx: &mut App) {
    let day = cx.global_mut::<Day>();
    day.activities.list.retain(|activity| activity.id != id);
    day.activities_dirty = true;
    cx.refresh_windows();
}

/// Takes away the activities done.
pub fn clear_done(cx: &mut App) {
    let day = cx.global_mut::<Day>();
    day.activities.list.retain(|activity| !activity.done);
    day.activities_dirty = true;
    cx.refresh_windows();
}

pub fn activities(cx: &App) -> Vec<Activity> {
    let mut list = cx.global::<Day>().activities.list.clone();
    list.sort_by_key(Activity::order_key);
    list
}

/// The activities still to do that are due by today: for the badge.
pub fn due_now(cx: &App) -> usize {
    let now = now();
    cx.global::<Day>()
        .activities
        .list
        .iter()
        .filter(|activity| matches!(activity.group(now), sail_core::day::Group::Overdue | sail_core::day::Group::Today))
        .count()
}

// MARK: Time on each site

/// Counts `seconds` more on `site` today.
pub fn add_time(site: &str, seconds: u64, cx: &mut App) {
    let day = cx.global_mut::<Day>();
    day.time.add(now().date, site, seconds);
    day.time_dirty = true;
}

pub fn site_time(cx: &App) -> SiteTime {
    cx.global::<Day>().time.clone()
}

// MARK: Focus

/// Starts the focus for `minutes`: the distracting sites stay away until
/// then.
pub fn start_focus(minutes: u64, cx: &mut App) {
    let until = (crate::services::now_seconds().max(0) as u64) + minutes * 60;
    settings::update(cx, |settings| settings.focus_until = Some(until));
    apply_focus(cx);
    cx.refresh_windows();
}

pub fn end_focus(cx: &mut App) {
    settings::update(cx, |settings| settings.focus_until = None);
    apply_focus(cx);
    cx.refresh_windows();
}

/// Whether the focus is on now, and until when (`16:20`).
pub fn focus(cx: &App) -> Option<String> {
    let until = cx.global::<Settings>().focus_until?;
    let now = crate::services::now_seconds().max(0) as u64;
    if until <= now {
        return None;
    }
    let ends = clock::at(until);
    Some(ends.clock())
}

pub fn add_focus_site(site: &str, cx: &mut App) {
    let site = site.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    let site = site.split('/').next().unwrap_or_default().to_lowercase();
    if site.is_empty() || !site.contains('.') {
        return;
    }
    settings::update(cx, |settings| {
        let sites = settings.focus_sites.get_or_insert_with(|| DISTRACTING.iter().map(|site| site.to_string()).collect());
        if !sites.contains(&site) {
            sites.push(site);
        }
    });
    apply_focus(cx);
    cx.refresh_windows();
}

pub fn remove_focus_site(site: &str, cx: &mut App) {
    settings::update(cx, |settings| {
        let sites = settings.focus_sites.get_or_insert_with(|| DISTRACTING.iter().map(|site| site.to_string()).collect());
        sites.retain(|kept| kept != site);
    });
    apply_focus(cx);
    cx.refresh_windows();
}

/// The sites the focus keeps away.
pub fn focus_sites(cx: &App) -> Vec<String> {
    match &cx.global::<Settings>().focus_sites {
        Some(sites) => sites.clone(),
        None => DISTRACTING.iter().map(|site| site.to_string()).collect(),
    }
}

/// Tells WebKit's side which sites to stop, and until when.
fn apply_focus(cx: &mut App) {
    match focus(cx) {
        Some(until) => sail_webkit::set_focus(Some((focus_sites(cx), until))),
        None => sail_webkit::set_focus(None),
    }
}
