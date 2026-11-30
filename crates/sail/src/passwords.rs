//! The passwords Sail keeps for the sites, over the system's own store (the
//! Mac's keychain, Windows' Credential Manager):
//! - kept and offered only on https pages (`sail_core::sites::keeps_passwords`,
//!   checked where the engine reports a login);
//! - filled only when the user picks one, never by themselves;
//! - shown or copied only after the owner confirms it is them (Touch ID or
//!   the Mac's password), for a few minutes ([`Lock`]).
//!
//! A trial run (`SAIL_DATA_DIR`) keeps them in a file of its own data
//! instead, so a trial never reads or writes the real keychain.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{App, Global};

use crate::paths;

/// How long the passwords stay open after the owner confirmed.
pub const OPEN_FOR: Duration = Duration::from_secs(5 * 60);

/// What a site is called in the store: its host without `www.`.
fn site(host: &str) -> &str {
    host.trim_start_matches("www.")
}

/// Keeps a name and password for a site; says whether it worked.
pub fn save(host: &str, user: &str, password: &str) -> bool {
    if paths::is_trial() {
        let mut kept = trial_read();
        kept.insert((site(host).to_string(), user.to_string()), password.to_string());
        return trial_write(&kept);
    }
    platform::passwords::save(host, user, password)
}

/// The names kept for a site.
pub fn accounts(host: &str) -> Vec<String> {
    if paths::is_trial() {
        return trial_read().into_keys().filter(|(kept, _)| kept == site(host)).map(|(_, user)| user).collect();
    }
    platform::passwords::accounts(host)
}

/// The password kept for a site and name.
pub fn password(host: &str, user: &str) -> Option<String> {
    if paths::is_trial() {
        return trial_read().remove(&(site(host).to_string(), user.to_string()));
    }
    platform::passwords::password(host, user)
}

/// Every site and name a password is kept for, by site.
pub fn all() -> Vec<(String, String)> {
    if paths::is_trial() {
        return trial_read().into_keys().collect();
    }
    platform::passwords::all()
}

/// Forgets the password kept for a site and name.
pub fn forget(host: &str, user: &str) -> bool {
    if paths::is_trial() {
        let mut kept = trial_read();
        kept.remove(&(site(host).to_string(), user.to_string()));
        return trial_write(&kept);
    }
    platform::passwords::forget(host, user)
}

/// A trial's passwords: fake ones, in a file of the trial's data.
fn trial_file() -> PathBuf {
    paths::data_dir().join("trial-passwords.json")
}

fn trial_read() -> BTreeMap<(String, String), String> {
    let list: Vec<(String, String, String)> =
        std::fs::read(trial_file()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    list.into_iter().map(|(site, user, password)| ((site, user), password)).collect()
}

fn trial_write(kept: &BTreeMap<(String, String), String>) -> bool {
    let list: Vec<(&String, &String, &String)> = kept.iter().map(|((site, user), password)| (site, user, password)).collect();
    serde_json::to_vec(&list).is_ok_and(|bytes| paths::write_atomically(&trial_file(), &bytes).is_ok())
}

/// Whether the passwords can be shown now: the owner confirmed it is them
/// less than [`OPEN_FOR`] ago.
#[derive(Default)]
pub struct Lock {
    open_until: Option<Instant>,
}

impl Global for Lock {}

pub fn init(cx: &mut App) {
    cx.set_global(Lock::default());
}

pub fn is_open(cx: &App) -> bool {
    cx.try_global::<Lock>().and_then(|lock| lock.open_until).is_some_and(|until| Instant::now() < until)
}

/// When the passwords close again, if they are open.
pub fn closes_at(cx: &App) -> Option<Instant> {
    cx.try_global::<Lock>().and_then(|lock| lock.open_until).filter(|until| Instant::now() < *until)
}

/// Runs `then` once the owner confirmed it is them: at once if they did a
/// moment ago, else after macOS asks (Touch ID or the Mac's password).
/// Nothing runs if they cancel.
pub fn open(cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    if is_open(cx) {
        return then(cx);
    }
    let app = cx.to_async();
    platform::passwords::confirm_owner("mostrare le password salvate", move |confirmed| {
        if !confirmed {
            return;
        }
        app.update(|cx| {
            cx.set_global(Lock { open_until: Some(Instant::now() + OPEN_FOR) });
            then(cx);
            cx.refresh_windows();
        });
    });
}

/// Closes the passwords at once.
pub fn close(cx: &mut App) {
    cx.set_global(Lock::default());
    cx.refresh_windows();
}

/// Opens them without asking, only in a trial run (whose passwords are fake
/// and in its own file): for trying the settings without Touch ID.
pub fn open_for_trial(cx: &mut App) -> bool {
    if !paths::is_trial() {
        return false;
    }
    cx.set_global(Lock { open_until: Some(Instant::now() + OPEN_FOR) });
    cx.refresh_windows();
    true
}
