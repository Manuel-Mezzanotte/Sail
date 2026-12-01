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

    /// Claude's space, added after the others if missing. The window stays
    /// on the space it shows.
    fn ensure_claude_space(&mut self, cx: &mut Context<Self>) -> SpaceId {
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
            && let Some(other) = claude::space_window(cx)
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
        let space = self.ensure_claude_space(cx);
        match tool {
            "tabs_context" => reply.text(self.claude_tabs(space), cx),
            "tabs_create" => self.claude_create(space, arguments, reply, window, cx),
            "navigate" => self.claude_navigate(arguments, reply, window, cx),
            "get_page_text" | "read_page" | "find" => self.claude_read(tool, arguments, reply, window, cx),
            "screenshot" => self.claude_screenshot(arguments, reply, window, cx),
            "tabs_close" => self.claude_close(arguments, reply, window, cx),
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
        serde_json::to_string_pretty(&said).unwrap_or_default()
    }

    /// The tab a call names, among Claude's: the one given, or the one
    /// selected in Claude's space.
    fn claude_tab(&self, arguments: &Value) -> Result<TabId, String> {
        let space = self.claude_space().ok_or("Claude's space is not open.")?;
        match mcp::tab_argument(arguments)? {
            Some(id) if self.tab(id).is_some_and(|tab| tab.place == Place::Space(space)) => Ok(id),
            Some(id) => Err(format!("Tab {id} is not one of your tabs: tabs_context lists them.")),
            None => self
                .spaces
                .iter()
                .find(|other| other.id == space)
                .and_then(|space| space.selected)
                .filter(|id| self.tab(*id).is_some())
                .or_else(|| self.space_tabs(space).next().map(|tab| tab.id))
                .ok_or_else(|| "You have no tab yet: open one with tabs_create.".into()),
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
        // Claude's tabs stay out of the user's ⌘⇧T.
        self.quiet_close = true;
        self.close_tab(id, window, cx);
        self.quiet_close = false;
        reply.text(format!("Tab {id} closed."), cx);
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
