//! Keeps the blocking rules ready for every page.
//!
//! At launch the lists the engine compiled before are looked up, so
//! blocking starts at once. Then, quietly, each filter list older than a few
//! days is downloaded again; a list whose text changed is prepared by the
//! system's crate (WebKit's rules on the Mac, Brave's engine on Windows) and
//! compiled, and every open page switches to the new rules.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use futures::channel::oneshot;
use gpui::{App, AsyncApp, Global};
use sail_core::adblock::{FILTER_SOURCES, FilterSource, GenericHides, list_fingerprint};
use platform::{RuleList, RuleSource, compile_rules, look_up_rules, prepare_rules, remove_rules};
use serde::{Deserialize, Serialize};

use crate::paths;

/// How long a downloaded list is trusted before checking for a newer one.
const LIST_MAX_AGE: Duration = Duration::from_secs(4 * 24 * 60 * 60);

/// The rule lists every page gets. Browser windows watch this global.
#[derive(Default)]
pub struct Adblock {
    by_source: HashMap<&'static str, Vec<RuleList>>,
    /// The ad lists' rules that hide a class or an id on every site, which
    /// Sail applies to what each page has (`sail_core::adblock`).
    pub generic: Option<Rc<GenericHides>>,
}

impl Global for Adblock {}

impl Adblock {
    /// The rules for a page; the annoyances' only when they are wanted.
    pub fn lists_for(&self, annoyances: bool) -> Vec<RuleList> {
        FILTER_SOURCES
            .iter()
            .filter(|source| annoyances || !source.annoyance)
            .filter_map(|source| self.by_source.get(source.name))
            .flatten()
            .cloned()
            .collect()
    }
}

/// What was compiled for each list, kept between launches.
#[derive(Default, Serialize, Deserialize)]
struct State {
    lists: HashMap<String, Compiled>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Compiled {
    fingerprint: String,
    identifiers: Vec<String>,
}

impl State {
    fn path(dir: &Path) -> PathBuf {
        dir.join("state.json")
    }

    fn load(dir: &Path) -> Self {
        std::fs::read(Self::path(dir))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, dir: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = paths::write_atomically(&Self::path(dir), &bytes);
        }
    }
}

pub fn init(cx: &mut App) {
    cx.set_global(Adblock::default());
    cx.spawn(async move |cx| run(cx).await).detach();
}

async fn run(cx: &mut AsyncApp) {
    let dir = paths::data_subdir("adblock");
    let mut state = State::load(&dir);

    // Blocking from the first page: the lists compiled at an earlier launch.
    for source in FILTER_SOURCES {
        let Some(compiled) = state.lists.get(source.name).cloned() else {
            continue;
        };
        let mut lists = Vec::new();
        for identifier in &compiled.identifiers {
            match look_up(identifier).await {
                Some(list) => lists.push(list),
                None => {
                    // WebKit lost it: compile again below.
                    state.lists.remove(source.name);
                    lists.clear();
                    break;
                }
            }
        }
        if !lists.is_empty() {
            publish(source, lists, cx);
        }
    }

    // The classes and ids to hide, from the lists already on disk.
    let mut texts: HashMap<&'static str, String> = HashMap::new();
    for source in FILTER_SOURCES.iter().filter(|source| !source.annoyance) {
        if let Ok(text) = std::fs::read_to_string(dir.join(format!("{}.txt", source.name))) {
            texts.insert(source.name, text);
        }
    }
    publish_generic(&texts, cx).await;

    let mut changed = false;
    for source in FILTER_SOURCES {
        let path = dir.join(format!("{}.txt", source.name));
        let fetched = cx
            .background_executor()
            .spawn({
                let path = path.clone();
                async move { refresh(source, &path) }
            })
            .await;
        let Some(text) = fetched else { continue };
        if !source.annoyance && texts.get(source.name) != Some(&text) {
            texts.insert(source.name, text.clone());
            changed = true;
        }
        let print = list_fingerprint(source, &text);
        if state
            .lists
            .get(source.name)
            .is_some_and(|compiled| compiled.fingerprint == print)
        {
            continue;
        }
        let chunks = cx
            .background_executor()
            .spawn(async move { prepare_rules(source, &text) })
            .await;
        let mut lists = Vec::new();
        let mut identifiers = Vec::new();
        for (index, json) in chunks.iter().enumerate() {
            let identifier = format!("sail-{}-{print}-{index}", source.name);
            match compile(&identifier, json).await {
                Ok(list) => {
                    lists.push(list);
                    identifiers.push(identifier);
                }
                Err(error) => {
                    eprintln!("sail: the {} rules did not compile: {error}", source.name);
                    break;
                }
            }
        }
        if lists.len() != chunks.len() || lists.is_empty() {
            continue;
        }
        publish(source, lists, cx);
        let previous = state.lists.insert(
            source.name.to_string(),
            Compiled {
                fingerprint: print,
                identifiers,
            },
        );
        for identifier in previous.into_iter().flat_map(|compiled| compiled.identifiers) {
            remove_rules(&identifier);
        }
        state.save(&dir);
    }
    if changed {
        publish_generic(&texts, cx).await;
    }
}

/// Reads the ad lists' rules that hide a class or an id, away from the
/// window, and gives them to every window.
async fn publish_generic(texts: &HashMap<&'static str, String>, cx: &mut AsyncApp) {
    let texts: Vec<String> = texts.values().cloned().collect();
    let generic = cx
        .background_executor()
        .spawn(async move { GenericHides::from_lists(texts.iter().map(String::as_str)) })
        .await;
    if generic.is_empty() {
        return;
    }
    cx.update_global::<Adblock, _>(|adblock, _| adblock.generic = Some(Rc::new(generic)));
}

/// The list's text, downloaded again if the copy on disk is old or missing.
/// A failed download keeps the old copy.
fn refresh(source: &FilterSource, path: &Path) -> Option<String> {
    let age = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok());
    if age.is_none_or(|age| age > LIST_MAX_AGE) {
        let temporary = path.with_extension("download");
        let downloaded = platform::files::download(source.url, &temporary, 60, None);
        if downloaded {
            let _ = std::fs::rename(&temporary, path);
        } else {
            let _ = std::fs::remove_file(&temporary);
        }
    }
    std::fs::read_to_string(path).ok()
}

fn publish(source: &FilterSource, lists: Vec<RuleList>, cx: &mut AsyncApp) {
    cx.update_global::<Adblock, _>(|adblock, _| {
        adblock.by_source.insert(source.name, lists);
    });
}

async fn look_up(identifier: &str) -> Option<RuleList> {
    let (sender, receiver) = oneshot::channel();
    look_up_rules(identifier, move |list| {
        let _ = sender.send(list);
    });
    receiver.await.ok().flatten()
}

async fn compile(identifier: &str, json: &RuleSource) -> Result<RuleList, String> {
    let (sender, receiver) = oneshot::channel();
    compile_rules(identifier, json, move |result| {
        let _ = sender.send(result);
    });
    receiver.await.unwrap_or_else(|_| Err("cancelled".into()))
}
