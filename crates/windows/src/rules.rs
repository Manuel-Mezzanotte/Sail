//! The adblock's rules on Windows. WebView2 has no content blockers like
//! WebKit's: the requests are checked one by one with Brave's engine
//! (phase 4 of `docs/PIANO-WINDOWS.md`). Until then no list compiles, and
//! the pages get no rules.

/// A list of rules ready for the pages.
#[derive(Clone, Debug)]
pub struct RuleList;

/// Compiles a list of rules under `identifier`.
pub fn compile_rules(_identifier: &str, _json: &str, done: impl FnOnce(Result<RuleList, String>) + 'static) {
    done(Err("L'adblock su Windows arriva con la fase 4.".into()));
}

/// A list compiled before, if there is one.
pub fn look_up_rules(_identifier: &str, done: impl FnOnce(Option<RuleList>) + 'static) {
    done(None);
}

/// Forgets a compiled list.
pub fn remove_rules(_identifier: &str) {}
