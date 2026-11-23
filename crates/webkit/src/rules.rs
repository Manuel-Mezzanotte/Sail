//! WebKit's content blocker: rule lists compiled once and kept by WebKit,
//! then attached to every page.

use std::cell::Cell;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};

/// A compiled rule list, ready to attach to pages.
#[derive(Clone)]
pub struct RuleList(pub(crate) Retained<WKContentRuleList>);

fn store() -> Option<Retained<WKContentRuleListStore>> {
    let mtm = MainThreadMarker::new()?;
    unsafe { WKContentRuleListStore::defaultStore(mtm) }
}

/// Compiles `json` under `identifier`; WebKit keeps the result across
/// launches. Must run on the main thread; `done` runs there too.
pub fn compile_rules(
    identifier: &str,
    json: &str,
    done: impl FnOnce(Result<RuleList, String>) + 'static,
) {
    let Some(store) = store() else {
        done(Err("no content blocker store".into()));
        return;
    };
    let done = Cell::new(Some(done));
    let block = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
        let Some(done) = done.take() else { return };
        // SAFETY: WebKit passes a live list or null, and likewise the error.
        match unsafe { Retained::retain(list) } {
            Some(list) => done(Ok(RuleList(list))),
            None => done(Err(describe(error))),
        }
    });
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(identifier)),
            Some(&NSString::from_str(json)),
            Some(&block),
        );
    }
}

/// Finds a list compiled at an earlier launch.
pub fn look_up_rules(identifier: &str, done: impl FnOnce(Option<RuleList>) + 'static) {
    let Some(store) = store() else {
        done(None);
        return;
    };
    let done = Cell::new(Some(done));
    let block = RcBlock::new(move |list: *mut WKContentRuleList, _error: *mut NSError| {
        let Some(done) = done.take() else { return };
        // SAFETY: as above.
        done(unsafe { Retained::retain(list) }.map(RuleList));
    });
    unsafe {
        store.lookUpContentRuleListForIdentifier_completionHandler(
            Some(&NSString::from_str(identifier)),
            Some(&block),
        );
    }
}

/// Forgets a list WebKit kept, once a newer one replaces it.
pub fn remove_rules(identifier: &str) {
    let Some(store) = store() else { return };
    let block = RcBlock::new(|_error: *mut NSError| {});
    unsafe {
        store.removeContentRuleListForIdentifier_completionHandler(
            Some(&NSString::from_str(identifier)),
            Some(&block),
        );
    }
}

fn describe(error: *mut NSError) -> String {
    // SAFETY: WebKit passes a live error or null.
    unsafe { error.as_ref() }
        .map(|error| error.localizedDescription().to_string())
        .unwrap_or_else(|| "unknown error".into())
}
