//! What Claude does in a window (`claude/`): its space, which the spaces'
//! menu offers while the connection is on, and the tools of the first phase
//! of `docs/PIANO-CLAUDE.md`. Claude sees only the tabs of its space.
//!
//! Every tool answers once through its `Reply`, even when the page never
//! finishes loading or the window closes meanwhile. A tab Claude works on
//! stays awake (`sleep::CLAUDE_HOLDS`), starts muted, and stays out of the
//! user's history.

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use gpui::{Context, Window};
use sail_core::{TabId, mcp, new_tab_id};
use serde_json::{Value, json};

use super::{Browser, Place, Space, SpaceId, Tab, place};
use crate::claude::{self, Reply};

/// How long a page may take to load before Claude gets what is there.
const LOAD_WAIT: Duration = Duration::from_secs(25);
/// How often a loading page is looked at.
const LOAD_CHECK: Duration = Duration::from_millis(150);
/// A moment for the page's own scripts, before and after loading.
const SETTLE: Duration = Duration::from_millis(300);
/// The widest picture of a page, in pixels.
const SHOT_WIDTH: f64 = 1280.;

impl Browser {
    /// This window's Claude space, if it has it.
    pub fn claude_space(&self) -> Option<SpaceId> {
        self.spaces.iter().find(|space| space.claude).map(|space| space.id)
    }

    /// A tab of Claude's space.
    pub(super) fn is_claude_tab(&self, id: TabId) -> bool {
        let claude = self.claude_space();
        claude.is_some() && self.tab(id).is_some_and(|tab| Some(tab.place) == claude.map(Place::Space))
    }

    /// A tab Claude may use: one of its space, or one the user lent it.
    pub fn claude_can_use(&self, id: TabId) -> bool {
        self.is_claude_tab(id) || self.tab(id).is_some_and(|tab| tab.lent)
    }

    /// «Dai a Claude», or «Togli a Claude»: the tab stays where it is, and
    /// Claude may use it, or no longer. Its dialogs stay the user's.
    pub fn toggle_claude_lend(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.is_claude_tab(id) || self.is_private() {
            return;
        }
        let Some(tab) = self.tab_mut(id) else { return };
        tab.lent = !tab.lent;
        if tab.lent
            && let Some(web) = &tab.web
        {
            web.keep_claude_console();
        }
        cx.notify();
    }

    /// Claude's tabs and the ones lent to it, as `tabs_context` lists them.
    pub fn claude_entries(&self) -> Vec<Value> {
        let selected = self.spaces.iter().find(|space| space.claude).and_then(|space| space.selected);
        self.tabs
            .iter()
            .filter(|tab| self.claude_can_use(tab.id))
            .map(|tab| {
                let mut entry = json!({
                    "tabId": tab.id,
                    "title": tab.title,
                    "url": tab.url,
                    "loading": tab.web.as_ref().is_some_and(|web| web.is_loading()),
                });
                if tab.lent {
                    entry["lent"] = json!(true);
                    let space = match tab.place {
                        Place::Space(space) => self.spaces.iter().find(|other| other.id == space).map(|space| space.name.clone()),
                        Place::Favorite => Some("Preferiti".into()),
                    };
                    entry["space"] = json!(space);
                } else {
                    entry["selected"] = json!(Some(tab.id) == selected);
                }
                entry
            })
            .collect()
    }

    /// Claude's space is the one in view.
    pub fn claude_space_shown(&self) -> bool {
        self.current_space().claude
    }

    /// Claude's space, added after the others if missing. The window stays
    /// on the space it shows.
    pub fn ensure_claude_space(&mut self, cx: &mut Context<Self>) -> SpaceId {
        if let Some(id) = self.claude_space() {
            return id;
        }
        let id = self.next_id();
        self.spaces.push(Space {
            claude: true,
            color: Some(claude::COLOR.into()),
            ..Space::named(id, claude::SPACE_NAME.into())
        });
        self.changed(cx);
        id
    }

    /// Goes to Claude's space, from the spaces' menu: here, or in the window
    /// that already has it, brought forward.
    pub fn show_claude_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.claude_space().is_none()
            // The other windows only: this one is being updated, and GPUI
            // stops the app if it is read now.
            && let Some(other) = claude::space_window_besides(cx.entity_id(), cx)
        {
            let handle = other.read(cx).window_handle();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    other.update(cx, |browser, cx| browser.show_claude_space(window, cx));
                });
            });
            return;
        }
        let id = self.ensure_claude_space(cx);
        if let Some(index) = self.space_index(id) {
            self.switch_space(index, window, cx);
        }
    }

    /// The connection turned off: Claude's space goes, with its tabs. The
    /// window stays on the space it showed, unless it showed Claude's.
    pub fn drop_claude_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Lent tabs go back to the user.
        for tab in &mut self.tabs {
            tab.lent = false;
        }
        let Some(id) = self.claude_space() else { return };
        let shown = self.current_space().id;
        let closing: Vec<TabId> = self.space_tabs(id).map(|tab| tab.id).collect();
        for tab in &closing {
            self.auto_pip.forget(*tab);
            self.forget_floating(*tab);
        }
        if self.docked.is_some_and(|docked| closing.contains(&docked)) {
            self.docked = None;
        }
        if self.split.is_some_and(|split| closing.contains(&split)) {
            self.end_split(cx);
        }
        let active_closing = self.active.is_some_and(|active| closing.contains(&active));
        self.tabs.retain(|tab| tab.place != Place::Space(id));
        self.spaces.retain(|space| space.id != id);
        if self.spaces.is_empty() {
            let first = self.next_id();
            self.spaces.push(Space::named(first, sail_core::session::FIRST_SPACE.into()));
        }
        match self.space_index(shown) {
            Some(index) if !active_closing => self.current = index,
            _ => {
                self.active = None;
                self.switch_space(0, window, cx);
            }
        }
        self.changed(cx);
        cx.notify();
    }

    /// One of Claude's tools, called by a Claude session.
    pub fn claude_call(&mut self, tool: &str, arguments: &Value, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        match tool {
            "tabs_context" => {
                let space = self.ensure_claude_space(cx);
                reply.text(self.claude_tabs(space), cx);
            }
            "tabs_create" => {
                let space = self.ensure_claude_space(cx);
                self.claude_create(space, arguments, reply, window, cx);
            }
            "navigate" => self.claude_navigate(arguments, reply, window, cx),
            "get_page_text" | "read_page" | "find" => self.claude_read(tool, arguments, reply, window, cx),
            "screenshot" => self.claude_screenshot(arguments, reply, window, cx),
            "tabs_close" => self.claude_close(arguments, reply, window, cx),
            "click" | "hover" | "type" | "key" | "scroll" | "form_input" => self.claude_act(tool, arguments, reply, cx),
            "javascript" => self.claude_javascript(arguments, reply, cx),
            "read_console" | "read_network" => self.claude_page_read(tool, arguments, reply, cx),
            "wait" => self.claude_wait(arguments, reply, cx),
            _ => reply.fail(format!("Sail has no tool called {tool}."), cx),
        }
        cx.notify();
    }

    /// Claude's tabs, as JSON.
    fn claude_tabs(&self, space: SpaceId) -> String {
        let selected = self.spaces.iter().find(|other| other.id == space).and_then(|space| space.selected);
        let tabs: Vec<Value> = self
            .space_tabs(space)
            .map(|tab| {
                json!({
                    "tabId": tab.id,
                    "title": tab.title,
                    "url": tab.url,
                    "selected": Some(tab.id) == selected,
                    "loading": tab.web.as_ref().is_some_and(|web| web.is_loading()),
                })
            })
            .collect();
        let shown = self.current_space().id == space;
        serde_json::to_string_pretty(&json!({ "tabs": tabs, "space_in_view": shown })).unwrap_or_default()
    }

    /// A tab, as Claude is told about it after opening or loading it.
    fn claude_tab_said(&mut self, id: TabId) -> String {
        let Some(tab) = self.tab_mut(id) else { return "The tab was closed.".into() };
        tab.refresh();
        let loading = tab.web.as_ref().is_some_and(|web| web.is_loading());
        let mut said = json!({ "tabId": tab.id, "title": tab.title, "url": tab.url });
        if loading {
            said["loading"] = json!(true);
        }
        let mut text = serde_json::to_string_pretty(&said).unwrap_or_default();
        // What the page did meanwhile: dialogs answered, things refused.
        for note in tab.web.as_ref().map(|web| web.claude_notes()).unwrap_or_default() {
            text.push('\n');
            text.push_str(&note);
        }
        text
    }

    /// Claude's tabs, by number.
    fn claude_tab_ids(&self) -> Vec<TabId> {
        self.claude_space().map(|space| self.space_tabs(space).map(|tab| tab.id).collect()).unwrap_or_default()
    }

    /// A page opened by a page of Claude's (`target="_blank"`,
    /// `window.open`): a tab of Claude's space, and the user's view stays
    /// where it is unless it shows Claude's space.
    pub(super) fn claude_adopt(&mut self, opener: TabId, web: std::rc::Rc<platform::WebView>, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.claude_space() else { return };
        let mut tab = Tab::new(web.tab(), Place::Space(space));
        tab.url = url;
        tab.loading = true;
        tab.opener = Some(opener);
        tab.muted = true;
        tab.claude_at = Some(Instant::now());
        web.set_claude(true);
        web.set_muted(true);
        tab.web = Some(web);
        let id = tab.id;
        let first = self.tabs.iter().position(|other| other.place == tab.place).unwrap_or(self.tabs.len());
        self.tabs.insert(first, tab);
        self.claude_select(id, window, cx);
    }

    /// The pages of Claude's space stop loading: the user pressed «Ferma».
    pub fn stop_claude_pages(&mut self, cx: &mut Context<Self>) {
        for id in self.claude_tab_ids() {
            if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
                web.stop();
                web.claude_accept_dialogs(false);
            }
        }
        cx.notify();
    }

    /// The tab a call names, among Claude's: the one given, or the one
    /// selected in Claude's space.
    fn claude_tab(&self, arguments: &Value) -> Result<TabId, String> {
        match mcp::tab_argument(arguments)? {
            Some(id) if self.claude_can_use(id) => return Ok(id),
            Some(id) => return Err(format!("Tab {id} is not one of your tabs: tabs_context lists them.")),
            None => {}
        }
        let space = self.claude_space().ok_or("You have no tab yet: open one with tabs_create.")?;
        {
            self
                .spaces
                .iter()
                .find(|other| other.id == space)
                .and_then(|space| space.selected)
                .filter(|id| self.tab(*id).is_some())
                .or_else(|| self.space_tabs(space).next().map(|tab| tab.id))
                .ok_or_else(|| "You have no tab yet: open one with tabs_create.".into())
        }
    }

    /// Claude used the tab now: it stays awake for a while.
    fn claude_touch(&mut self, id: TabId) {
        if let Some(tab) = self.tab_mut(id) {
            let now = Instant::now();
            tab.claude_at = Some(now);
            tab.last_active = now;
        }
    }

    /// Makes a tab Claude's selected one: in view if Claude's space is, else
    /// awake behind the page the user looks at.
    fn claude_select(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Place::Space(space)) = self.tab(id).map(|tab| tab.place) else { return };
        if let Some(index) = self.space_index(space) {
            self.spaces[index].selected = Some(id);
        }
        if self.current_space().id == space {
            self.activate(Some(id), window, cx);
        } else {
            self.claude_wake(id, cx);
        }
        self.changed(cx);
    }

    /// Wakes a tab of Claude's out of view: its page gets the size of the
    /// page panel, hidden, so it lays out as it would be seen.
    fn claude_wake(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.wake(id, cx);
        if self.active == Some(id) {
            return;
        }
        if let (Some(bounds), Some(web)) = (self.content.get(), self.tab(id).and_then(|tab| tab.web.clone())) {
            place(&web, bounds);
        }
    }

    /// Runs `then` once the tab's page has loaded, or after `LOAD_WAIT`
    /// whatever it shows; the answer goes back even if the window closes.
    fn claude_when_loaded(
        &mut self,
        id: TabId,
        reply: Reply,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Browser, TabId, Reply, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let start = Instant::now();
            cx.background_executor().timer(SETTLE).await;
            loop {
                let loading = this.update(cx, |browser, _| {
                    browser.tab(id).map(|tab| tab.web.as_ref().is_some_and(|web| web.is_loading()))
                });
                match loading {
                    Ok(Some(true)) if start.elapsed() < LOAD_WAIT => {
                        cx.background_executor().timer(LOAD_CHECK).await;
                    }
                    _ => break,
                }
            }
            cx.background_executor().timer(SETTLE).await;
            let mut waiting = Some(reply);
            let _ = this.update(cx, |browser, cx| {
                let Some(reply) = waiting.take() else { return };
                if browser.tab(id).is_none() {
                    reply.fail("The tab was closed meanwhile.", cx);
                } else {
                    browser.claude_touch(id);
                    then(browser, id, reply, cx);
                }
            });
            if let Some(reply) = waiting {
                cx.update(|cx| reply.fail("Sail's window was closed meanwhile.", cx));
            }
        })
        .detach();
    }

    fn claude_create(&mut self, space: SpaceId, arguments: &Value, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let written = arguments.get("url").and_then(Value::as_str).map(str::trim).unwrap_or_default();
        let url = match written {
            "" => None,
            written => match crate::settings::resolve(cx, written) {
                Some(url) => Some(url),
                None => return reply.fail(format!("Sail cannot open «{written}»."), cx),
            },
        };
        let mut tab = Tab::new(new_tab_id(), Place::Space(space));
        // Claude's pages make no sound on the user's Mac.
        tab.muted = true;
        tab.claude_at = Some(Instant::now());
        if let Some(url) = &url {
            tab.url = url.clone();
            tab.loading = true;
        }
        let id = tab.id;
        let first = self.tabs.iter().position(|other| other.place == tab.place).unwrap_or(self.tabs.len());
        self.tabs.insert(first, tab);
        self.claude_select(id, window, cx);
        if url.is_none() {
            return reply.text(self.claude_tab_said(id), cx);
        }
        self.claude_when_loaded(id, reply, cx, |browser, id, reply, cx| reply.text(browser.claude_tab_said(id), cx));
    }

    fn claude_navigate(&mut self, arguments: &Value, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        let written = arguments.get("url").and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string();
        self.claude_touch(id);
        match written.to_lowercase().as_str() {
            "" => return reply.fail("Say where to go: an address, words to search for, or back, forward, reload.", cx),
            "back" | "forward" | "reload" => {
                self.claude_wake(id, cx);
                let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else {
                    return reply.fail("The tab has no page.", cx);
                };
                match written.to_lowercase().as_str() {
                    "back" if web.can_go_back() => web.go_back(),
                    "forward" if web.can_go_forward() => web.go_forward(),
                    "reload" => web.reload(),
                    "back" => return reply.fail("There is no page before this one.", cx),
                    _ => return reply.fail("There is no page after this one.", cx),
                }
            }
            _ => {
                let Some(url) = crate::settings::resolve(cx, &written) else {
                    return reply.fail(format!("Sail cannot open «{written}»."), cx);
                };
                self.navigate(id, url, cx);
                self.claude_wake(id, cx);
            }
        }
        if self.active == Some(id) {
            self.show_active();
        }
        self.changed(cx);
        let _ = window;
        self.claude_when_loaded(id, reply, cx, |browser, id, reply, cx| reply.text(browser.claude_tab_said(id), cx));
    }

    /// The page's text, its tree, or what matches: read in Sail's world.
    fn claude_read(&mut self, tool: &str, arguments: &Value, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        let limit = mcp::max_chars(arguments);
        let script = match tool {
            "get_page_text" => platform::scripts::claude_text(),
            "read_page" => {
                let interactive = arguments.get("filter").and_then(Value::as_str) == Some("interactive");
                platform::scripts::claude_tree(interactive, limit)
            }
            _ => {
                let query = arguments.get("query").and_then(Value::as_str).unwrap_or_default();
                if query.trim().is_empty() {
                    return reply.fail("Say what to look for.", cx);
                }
                platform::scripts::claude_find(query)
            }
        };
        let text_wanted = tool == "get_page_text";
        self.claude_wake(id, cx);
        let _ = window;
        self.claude_when_loaded(id, reply, cx, move |browser, id, reply, cx| {
            let Some(web) = browser.tab(id).and_then(|tab| tab.web.clone()) else {
                return reply.fail("The tab has no page.", cx);
            };
            let app = cx.to_async();
            web.claude_run(&script, move |outcome| {
                app.update(|cx| match outcome {
                    Ok(read) if text_wanted => reply.text(page_text(&read, limit), cx),
                    Ok(read) => reply.text(read, cx),
                    Err(error) => reply.fail(format!("The page could not be read: {error}"), cx),
                });
            });
        });
    }

    /// A picture of what the page shows, at most 1280 pixels wide, so its
    /// pixels are the same as `find`'s.
    fn claude_screenshot(&mut self, arguments: &Value, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        self.claude_wake(id, cx);
        let _ = window;
        self.claude_when_loaded(id, reply, cx, |browser, id, reply, cx| {
            let Some(tab) = browser.tab(id) else { return reply.fail("The tab was closed meanwhile.", cx) };
            let Some(web) = tab.web.clone() else { return reply.fail("The tab has no page.", cx) };
            let (title, url) = (tab.title.clone(), tab.url.clone());
            let app = cx.to_async();
            let shot = web.clone();
            web.claude_run(&platform::scripts::claude_view(), move |view| {
                let view: Option<Value> = view.ok().and_then(|text| serde_json::from_str(&text).ok());
                let width = view.and_then(|view| view["width"].as_f64()).unwrap_or(SHOT_WIDTH).clamp(200., SHOT_WIDTH);
                shot.claude_picture(width, move |picture| {
                    app.update(|cx| match picture {
                        Some((jpeg, width, height)) => reply.done(
                            mcp::image_result(
                                &BASE64.encode(jpeg),
                                "image/jpeg",
                                format!("{width}×{height} pixels: the visible part of «{title}» ({url})."),
                            ),
                            cx,
                        ),
                        None => reply.fail("Sail could not take the picture.", cx),
                    });
                });
            });
        });
    }

    fn claude_close(&mut self, arguments: &Value, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let id = match mcp::tab_argument(arguments) {
            Ok(Some(_)) => match self.claude_tab(arguments) {
                Ok(id) => id,
                Err(why) => return reply.fail(why, cx),
            },
            Ok(None) => return reply.fail("Say which tab to close (tabId).", cx),
            Err(why) => return reply.fail(why, cx),
        };
        if !self.is_claude_tab(id) {
            return reply.fail("This tab is the user's, lent to you: it stays open. tabs_close closes only your own tabs.", cx);
        }
        // Claude's tabs stay out of the user's ⌘⇧T.
        self.quiet_close = true;
        self.close_tab(id, window, cx);
        self.quiet_close = false;
        reply.text(format!("Tab {id} closed."), cx);
    }
}

impl Browser {
    /// One of Claude's actions in the page (click, hover, type, key,
    /// scroll, form_input): done by Sail's script in the page, then a
    /// moment for what it starts, a page loading or a tab opening.
    fn claude_act(&mut self, tool: &str, arguments: &Value, reply: Reply, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        let (action, call) = match tool {
            "key" => {
                let written = arguments.get("keys").and_then(Value::as_str).unwrap_or_default();
                let keys = match mcp::keys(written) {
                    Ok(keys) => keys,
                    Err(why) => return reply.fail(why, cx),
                };
                let repeat = arguments.get("repeat").and_then(Value::as_u64).unwrap_or(1).clamp(1, 50);
                ("press", json!({ "keys": keys, "repeat": repeat }))
            }
            "type" => {
                let Some(text) = arguments.get("text").and_then(Value::as_str) else {
                    return reply.fail("Say what to type (text).", cx);
                };
                ("type", json!({ "text": text, "ref": arguments.get("ref") }))
            }
            "form_input" => {
                let (Some(reference), Some(value)) = (arguments.get("ref").and_then(Value::as_str), arguments.get("value")) else {
                    return reply.fail("Say which field (ref) and what to put in it (value).", cx);
                };
                ("formInput", json!({ "ref": reference, "value": value }))
            }
            "click" => ("click", arguments.clone()),
            "hover" => ("hover", arguments.clone()),
            _ => ("scroll", arguments.clone()),
        };
        let script = platform::scripts::claude_act(action, &call);
        let accept = mcp::accepts_dialogs(arguments);
        self.claude_wake(id, cx);
        self.claude_when_loaded(id, reply, cx, move |browser, id, reply, cx| {
            let Some(web) = browser.tab(id).and_then(|tab| tab.web.clone()) else {
                return reply.fail("The tab has no page.", cx);
            };
            web.claude_accept_dialogs(accept);
            let before = browser.claude_tab_ids();
            let this = cx.entity().downgrade();
            let app = cx.to_async();
            web.claude_run(&script, move |outcome| claude_back(&app, &this, id, outcome, before, reply));
        });
    }

    /// After an action: what it did, the tabs it opened, and the page as
    /// it stands once loaded.
    fn claude_after(&mut self, id: TabId, outcome: Result<String, String>, before: Vec<TabId>, reply: Reply, cx: &mut Context<Self>) {
        let said = match outcome {
            Ok(said) => said,
            Err(why) => {
                if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
                    web.claude_accept_dialogs(false);
                }
                let tab = self.claude_tab_said(id);
                return reply.fail(format!("{why}\n\n{tab}"), cx);
            }
        };
        self.claude_when_loaded(id, reply, cx, move |browser, id, reply, cx| {
            if let Some(web) = browser.tab(id).and_then(|tab| tab.web.clone()) {
                web.claude_accept_dialogs(false);
            }
            let mut text = said;
            for opened in browser.claude_tab_ids().into_iter().filter(|tab| !before.contains(tab)) {
                text.push_str(&format!("\nThe page opened a new tab:\n{}", browser.claude_tab_said(opened)));
            }
            text.push_str(&format!("\n\n{}", browser.claude_tab_said(id)));
            reply.text(text, cx);
        });
    }

    /// Claude's code in the page's own world: first as an expression, and
    /// as statements if it does not parse as one.
    fn claude_javascript(&mut self, arguments: &Value, reply: Reply, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        let code = arguments.get("code").and_then(Value::as_str).unwrap_or_default().to_string();
        if code.trim().is_empty() {
            return reply.fail("Say what code to run.", cx);
        }
        let accept = mcp::accepts_dialogs(arguments);
        self.claude_wake(id, cx);
        self.claude_when_loaded(id, reply, cx, move |browser, id, reply, cx| {
            let Some(web) = browser.tab(id).and_then(|tab| tab.web.clone()) else {
                return reply.fail("The tab has no page.", cx);
            };
            web.claude_accept_dialogs(accept);
            let before = browser.claude_tab_ids();
            let this = cx.entity().downgrade();
            let app = cx.to_async();
            let again = web.clone();
            web.claude_run_page(&platform::scripts::claude_javascript(&code, false), move |outcome| match outcome {
                // An error from WebKit: the code is not an expression.
                Err(_) => again.claude_run_page(&platform::scripts::claude_javascript(&code, true), move |outcome| {
                    claude_back(&app, &this, id, ran(outcome), before, reply);
                }),
                outcome => claude_back(&app, &this, id, ran(outcome), before, reply),
            });
        });
    }

    /// The console or the requests of a page, read in its own world.
    fn claude_page_read(&mut self, tool: &str, arguments: &Value, reply: Reply, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        let pattern = arguments.get("pattern").and_then(Value::as_str).unwrap_or_default();
        let script = if tool == "read_console" {
            let only_errors = arguments.get("only_errors").and_then(Value::as_bool).unwrap_or(false);
            platform::scripts::claude_console(pattern, only_errors)
        } else {
            platform::scripts::claude_network(pattern)
        };
        self.claude_wake(id, cx);
        self.claude_when_loaded(id, reply, cx, move |browser, id, reply, cx| {
            let Some(web) = browser.tab(id).and_then(|tab| tab.web.clone()) else {
                return reply.fail("The tab has no page.", cx);
            };
            let app = cx.to_async();
            web.claude_run_page(&script, move |outcome| {
                app.update(|cx| match outcome {
                    Ok(read) => reply.text(mcp::cut(&read, mcp::TEXT_LIMIT), cx),
                    Err(error) => reply.fail(format!("The page could not be read: {error}"), cx),
                });
            });
        });
    }

    /// A pause for the page, then where it stands.
    fn claude_wait(&mut self, arguments: &Value, reply: Reply, cx: &mut Context<Self>) {
        let id = match self.claude_tab(arguments) {
            Ok(id) => id,
            Err(why) => return reply.fail(why, cx),
        };
        let seconds = arguments.get("seconds").and_then(Value::as_f64).unwrap_or(1.).clamp(0.1, 30.);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(seconds)).await;
            let mut waiting = Some(reply);
            let _ = this.update(cx, |browser, cx| {
                if let Some(reply) = waiting.take() {
                    browser.claude_when_loaded(id, reply, cx, |browser, id, reply, cx| reply.text(browser.claude_tab_said(id), cx));
                }
            });
            if let Some(reply) = waiting {
                cx.update(|cx| reply.fail("Sail's window was closed meanwhile.", cx));
            }
        })
        .detach();
    }
}

/// Back from the page to the window after an action, with its answer
/// given even if the window is gone.
fn claude_back(
    app: &gpui::AsyncApp,
    this: &gpui::WeakEntity<Browser>,
    id: TabId,
    outcome: Result<String, String>,
    before: Vec<TabId>,
    reply: Reply,
) {
    app.update(|cx| {
        let mut waiting = Some(reply);
        let _ = this.update(cx, |browser, cx| {
            if let Some(reply) = waiting.take() {
                browser.claude_after(id, outcome, before, reply, cx);
            }
        });
        if let Some(reply) = waiting {
            reply.fail("Sail's window was closed meanwhile.", cx);
        }
    });
}

/// What Claude's code gave: its value, or the error it threw.
fn ran(outcome: Result<String, String>) -> Result<String, String> {
    match outcome {
        Ok(text) => match text.strip_prefix(platform::scripts::CLAUDE_THREW) {
            Some(error) => Err(format!("The code threw {error}")),
            None => Ok(format!("Result:\n{}", mcp::cut(&text, mcp::TEXT_LIMIT))),
        },
        Err(error) => Err(format!("The code could not run: {error}")),
    }
}

/// What `get_page_text` says: title, address, then the text, cut at `limit`.
fn page_text(read: &str, limit: usize) -> String {
    let Ok(page) = serde_json::from_str::<Value>(read) else { return mcp::cut(read, limit) };
    let field = |name: &str| page.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    let text = field("text");
    let body = if text.trim().is_empty() { "(the page shows no text)".to_string() } else { mcp::cut(&text, limit) };
    format!("Page: {}\nAddress: {}\n\n{body}", field("title"), field("url"))
}
