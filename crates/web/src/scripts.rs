//! The JavaScript Sail runs in pages, the same on every system. Everything
//! runs in Sail's own world of the page (a content world on the Mac): the
//! page shares the DOM but cannot see these functions or post to Sail.
//!
//! The scripts reach Sail with `__sailPost(message)`, and the developer
//! tools with `__sailDevtoolsPost(message)`: each system's crate puts its
//! own call in their place with [`bind`] and [`bind_devtools`].

/// The name of Sail's world of the page, and of its message handler.
pub const WORLD: &str = "Sail";
pub const HANDLER: &str = "sail";

/// Sail's developer tools in the page's world (see `devtools.js`).
pub const DEVTOOLS: &str = include_str!("devtools.js");

/// A script with the system's way of posting to Sail in place of
/// `__sailPost`: a function, or a method written in full
/// (`window.webkit.messageHandlers.sail.postMessage` on the Mac).
pub fn bind(script: &str, post: &str) -> String {
    script.replace("__sailPost", post)
}

/// The developer tools' script with the system's way of posting their
/// batches in place of `__sailDevtoolsPost`. Their handler exists only
/// while the tools are open, so the call must do nothing without it.
pub fn bind_devtools(post: &str) -> String {
    DEVTOOLS.replace("__sailDevtoolsPost", post)
}

/// Injected at the start of every main-frame document. Reports whether a
/// video is being watched and whether one is in picture-in-picture, only
/// when that changes, and reports clicks so Sail knows the page has the
/// keyboard.
///
/// Watching means playing, with sound, wide rather than tall and not
/// looping: muted feeds, reels and animated backgrounds are not watched.
pub const PAGE: &str = r#"
(() => {
    if (window.__sail) return;
    window.__sail = true;
    // Each frame, the page itself or one it embeds, reports its own videos
    // under an id of its own; Sail adds them up.
    const frame = Math.random().toString(36).slice(2, 10);
    const top = window === window.top;
    const post = message => {
        try { __sailPost(message); } catch (_) {}
    };
    const playing = v => !v.paused && !v.ended && v.readyState >= 2;
    const watched = v => playing(v) && !v.muted && v.volume > 0 && !v.loop
        && v.videoWidth >= v.videoHeight;
    const inPip = v => v.webkitPresentationMode === 'picture-in-picture';
    const audible = m => playing(m) && !m.muted && m.volume > 0;
    let last = '';
    const report = () => {
        const videos = [...document.querySelectorAll('video')];
        const watching = videos.some(watched);
        const pip = videos.some(inPip) || !!document.pictureInPictureElement;
        const media = [...document.querySelectorAll('video, audio')];
        const sound = media.some(audible);
        const any = media.some(playing);
        const message = `media ${frame} ${watching ? 1 : 0} ${pip ? 1 : 0} ${sound ? 1 : 0} ${any ? 1 : 0}`;
        if (message !== last) {
            last = message;
            post(message);
        }
    };
    // Media events do not bubble; capturing on the document sees every
    // video, including the ones added later.
    for (const type of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied',
        'loadedmetadata', 'resize', 'webkitpresentationmodechanged',
        'enterpictureinpicture', 'leavepictureinpicture']) {
        document.addEventListener(type, report, true);
    }
    document.addEventListener('mousedown', () => post('focus'), true);
    report();

    // The link under the pointer, for the bubble with its address; only
    // when it changes.
    let hovered = '';
    const hover = href => {
        if (href === hovered) return;
        hovered = href;
        post(href ? `hover ${href}` : 'hover');
    };
    document.addEventListener('mouseover', event => {
        const link = event.target instanceof Element ? event.target.closest('a[href]') : null;
        hover(link && link.href && !link.href.startsWith('javascript:') ? link.href : '');
    }, true);
    document.addEventListener('mouseout', event => {
        if (!event.relatedTarget) hover('');
    }, true);

    // The page's icon: the largest declared one, else /favicon.ico.
    const sendIcon = () => {
        const size = link => Math.max(0, ...(link.getAttribute('sizes') || '')
            .split(/\s+/).map(s => parseInt(s, 10) || 0));
        const links = [...document.querySelectorAll(
            'link[rel~="icon"], link[rel="apple-touch-icon"], link[rel="apple-touch-icon-precomposed"]')]
            .filter(link => link.href && !link.href.startsWith('data:') && !/\.svg(\?|$)/i.test(link.href));
        links.sort((a, b) => size(b) - size(a));
        const href = links.length ? links[0].href
            : (location.protocol.startsWith('http') ? `${location.origin}/favicon.ico` : '');
        if (href) post(`icon ${href}`);
    };
    // The icon is the page's, not an embedded frame's.
    if (!top) return;
    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', sendIcon, { once: true });
    } else {
        sendIcon();
    }
})();
"#;

/// The adblock's rules that hide a class or an id on every site, applied to
/// what the page has (as Brave does): the page tells Sail the classes and
/// ids that appear in it, the first ones as it is parsed and then each new
/// one as it changes, in `hide-scan <address>\n<classes>\n<ids>`; Sail
/// answers with the ones to hide (`__sailHide`), or with `stop` on a page
/// the lists exempt (Gmail…). Hidden with a style sheet adopted by the
/// document, which the page's own nodes do not show. Main frame only, in
/// Sail's world.
pub const GENERIC_HIDE: &str = r#"
(() => {
    if (window.__sailHideOn) return;
    window.__sailHideOn = true;
    const sent = new Set();
    let classes = new Set(), ids = new Set();
    let stopped = false, queued = 0, first = true;
    const note = element => {
        if (!element || element.nodeType !== 1) return;
        const list = element.classList;
        if (list) for (const name of list) if (!sent.has('.' + name)) classes.add(name);
        const id = element.id;
        if (id && !sent.has('#' + id) && !/\s/.test(id)) ids.add(id);
    };
    const look = root => {
        note(root);
        if (root.querySelectorAll) for (const element of root.querySelectorAll('[class],[id]')) note(element);
    };
    const send = () => {
        queued = 0;
        if (stopped || (!classes.size && !ids.size)) return;
        for (const name of classes) sent.add('.' + name);
        for (const id of ids) sent.add('#' + id);
        const message = `hide-scan ${location.href}\n${[...classes].join(' ')}\n${[...ids].join(' ')}`;
        classes = new Set();
        ids = new Set();
        try { __sailPost(message); } catch (_) {}
        // A page that keeps making new names is not followed for ever.
        if (sent.size > 30000) stop();
    };
    const soon = () => {
        if (!queued) queued = setTimeout(send, first ? 30 : 250);
        first = false;
    };
    const observer = new MutationObserver(records => {
        for (const record of records) {
            if (record.type === 'attributes') note(record.target);
            else for (const node of record.addedNodes) look(node);
        }
        if (classes.size || ids.size) soon();
    });
    observer.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'id'] });
    const stop = () => {
        stopped = true;
        observer.disconnect();
        if (queued) clearTimeout(queued);
    };
    const begin = () => { if (document.documentElement) look(document.documentElement); soon(); };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', begin, { once: true });
    else begin();

    let sheet = null;
    const hidden = new Set();
    const escape = window.CSS && CSS.escape ? CSS.escape : name => name;
    window.__sailHide = (names, done) => {
        if (done) stop();
        if (!names) return;
        if (!sheet) sheet = new CSSStyleSheet();
        for (const name of names) {
            if (hidden.has(name)) continue;
            hidden.add(name);
            const selector = name[0] === '.' ? '.' + escape(name.slice(1)) : '#' + escape(name.slice(1));
            try { sheet.insertRule(`${selector}{display:none!important}`, sheet.cssRules.length); } catch (_) {}
        }
        // A page that sets its own adopted sheets may drop Sail's: put back.
        if (!document.adoptedStyleSheets.includes(sheet)) {
            document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        }
    };
    // New rules arrived: every name seen so far is asked about again.
    window.__sailHideAgain = () => {
        if (stopped) return;
        for (const name of sent) (name[0] === '.' ? classes : ids).add(name.slice(1));
        sent.clear();
        soon();
    };
})();
"#;

/// The answer to `hide-scan`: the classes and ids to hide, and whether the
/// page may stop asking.
pub fn generic_hide(classes: &[String], ids: &[String], stop: bool) -> String {
    let names: Vec<String> = classes.iter().map(|class| format!(".{class}")).chain(ids.iter().map(|id| format!("#{id}"))).collect();
    let names = serde_json::to_string(&names).unwrap_or_else(|_| "[]".into());
    format!("window.__sailHide && window.__sailHide({names}, {stop}); true")
}

/// Asks the page for its classes and ids again, after new rules.
pub const GENERIC_HIDE_AGAIN: &str = "window.__sailHideAgain && window.__sailHideAgain(); true";

/// YouTube's ads, which content blockers cannot stop: they come with the
/// video's own data. Runs in the page's world, at the start of every
/// youtube.com document, as uBlock's scriptlets do:
/// - the ad entries are taken out of the JSON the player parses and fetches;
/// - an ad that plays anyway is muted, run to its end and skipped, and the
///   sound comes back after it;
/// - the ad slots in the pages are hidden.
pub const YOUTUBE_ADS: &str = r#"
(() => {
    if (!/(^|\.)youtube\.com$/.test(location.hostname) || window.__sailYoutube) return;
    window.__sailYoutube = true;
    const AD_KEYS = ['adPlacements', 'adSlots', 'playerAds', 'adBreakHeartbeatParams'];
    const strip = data => {
        if (data && typeof data === 'object') {
            for (const key of AD_KEYS) {
                if (key in data) delete data[key];
            }
            if (data.playerResponse && typeof data.playerResponse === 'object') strip(data.playerResponse);
        }
        return data;
    };
    const parse = JSON.parse;
    JSON.parse = function (...args) { return strip(parse.apply(this, args)); };
    const json = Response.prototype.json;
    Response.prototype.json = function (...args) { return json.apply(this, args).then(strip); };
    let initial;
    try {
        Object.defineProperty(window, 'ytInitialPlayerResponse', {
            configurable: true,
            get: () => initial,
            set: value => { initial = strip(value); },
        });
    } catch (_) {}

    let mutedForAd = false;
    setInterval(() => {
        const player = document.querySelector('.html5-video-player');
        const video = player && player.querySelector('video');
        if (!video) return;
        if (player.classList.contains('ad-showing')) {
            if (!video.muted) { video.muted = true; mutedForAd = true; }
            if (isFinite(video.duration) && video.currentTime < video.duration - 0.1) {
                video.currentTime = video.duration;
            }
            for (const button of document.querySelectorAll(
                '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern')) {
                button.click();
            }
        } else if (mutedForAd) {
            video.muted = false;
            mutedForAd = false;
        }
    }, 300);

    const style = document.createElement('style');
    style.textContent = `
        ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-banner-promo-renderer,
        ytd-promoted-sparkles-web-renderer, ytd-display-ad-renderer, ytd-player-legacy-desktop-watch-ads-renderer,
        #masthead-ad, #player-ads, .ytp-ad-overlay-container, ytd-merch-shelf-renderer,
        ytd-rich-item-renderer:has(ytd-ad-slot-renderer) { display: none !important; }`;
    (document.head || document.documentElement).appendChild(style);
})();
"#;

/// Twitch's ads, which come stitched into the stream itself. The "vaft"
/// script of TwitchAdSolutions (MIT, see `third_party/README.md`) plays an
/// ad-free backup stream while an ad runs. It runs in the page's world, at
/// the start of every twitch.tv document and frame, embedded players too.
pub const TWITCH_ADS: &str = concat!(
    "if (/(^|\\.)twitch\\.tv$/.test(location.hostname)) {\n",
    include_str!("third_party/twitch-vaft.js"),
    "\n}\n"
);

/// The article of the page, through Mozilla's Readability (Apache 2.0,
/// see `third_party/README.md`): JSON with its title, author and HTML, or
/// `null` when the page has none.
pub fn reader() -> String {
    format!(
        "(() => {{ {} \n const article = new Readability(document.cloneNode(true)).parse(); \
         return article ? JSON.stringify({{ title: article.title || document.title, byline: article.byline || '', content: article.content }}) : null; }})()",
        include_str!("third_party/readability.js")
    )
}

/// A site's Boost: its own style, and its own script, once per page.
pub fn boost(css: &str, script: &str) -> String {
    format!(
        "(() => {{ if (window.__sailBoost) return true; window.__sailBoost = true; \
         const style = document.createElement('style'); style.id = 'sail-boost'; style.textContent = {}; \
         (document.head || document.documentElement).appendChild(style); \
         try {{ (new Function({}))(); }} catch (error) {{ console.error('Boost', error); }} return true; }})()",
        js_string(css),
        js_string(script)
    )
}

/// Logins, in Sail's world of the page itself: when a form with a
/// password is sent, `login <user>\t<password>` goes to Sail, which offers
/// to keep it; when a login field takes the keyboard, `login-field <x> <y>
/// <width> <height>` (in the page's points) lets Sail offer what it kept.
/// `__sailFill(user, password)` fills the form.
pub const LOGINS: &str = r#"
(() => {
    if (window.__sailLogins || window.top !== window) return;
    window.__sailLogins = true;
    const post = text => __sailPost(text);
    const passwordOf = form => form && form.querySelector('input[type=password]');
    const userOf = form => {
        if (!form) return null;
        const fields = [...form.querySelectorAll('input')].filter(input =>
            ['text', 'email', 'tel', ''].includes(input.type) && input.offsetParent !== null);
        return fields.find(input => /user|mail|login|account|name/i.test(input.name + input.id + input.autocomplete)) || fields[0] || null;
    };
    let lastSent = '';
    const sent = form => {
        const password = passwordOf(form);
        if (!password || !password.value) return;
        const user = userOf(form);
        const text = (user ? user.value : '') + '\t' + password.value;
        if (text === lastSent) return;
        lastSent = text;
        post('login ' + text);
    };
    document.addEventListener('submit', event => sent(event.target), true);
    document.addEventListener('click', event => {
        const button = event.target.closest && event.target.closest('button, input[type=submit]');
        if (button && button.form) sent(button.form);
    }, true);
    document.addEventListener('focusin', event => {
        const input = event.target;
        if (!(input instanceof HTMLInputElement) || !passwordOf(input.form || document)) return;
        if (input.type !== 'password' && input !== userOf(input.form)) return;
        const rect = input.getBoundingClientRect();
        post('login-field ' + [rect.left, rect.top, rect.width, rect.height].map(Math.round).join(' '));
    }, true);
    window.__sailFill = (user, password) => {
        const field = document.activeElement;
        const form = (field && field.form) || document.querySelector('form input[type=password]')?.form;
        const passwordField = passwordOf(form || document);
        const userField = userOf(form);
        const set = (input, value) => {
            if (!input) return;
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            setter.call(input, value);
            input.dispatchEvent(new Event('input', { bubbles: true }));
            input.dispatchEvent(new Event('change', { bubbles: true }));
        };
        set(userField, user);
        set(passwordField, password);
        lastSent = user + '\t' + password;
    };
})();
"#;

/// Fills the login form with what Sail kept.
pub fn fill_login(user: &str, password: &str) -> String {
    format!("window.__sailFill && window.__sailFill({}, {}); true", js_string(user), js_string(password))
}

/// On the Chrome Web Store, a button to install the extension shown in
/// Sail; it posts `install <id>` to Sail. The store is a single page that
/// changes address by itself, so the button follows the address. An
/// extension known not to work in Sail gets «Non funziona in Sail» and why.
pub fn store_button() -> String {
    let known: serde_json::Map<String, serde_json::Value> = sail_core::extensions::INCOMPATIBLE
        .iter()
        .map(|(id, why)| (id.to_string(), serde_json::Value::String(why.to_string())))
        .collect();
    STORE_BUTTON.replace("__SAIL_INCOMPATIBLE__", &serde_json::Value::Object(known).to_string())
}

const STORE_BUTTON: &str = r#"
(() => {
    if (location.hostname !== 'chromewebstore.google.com' || window.__sailStore) return;
    window.__sailStore = true;
    const idOf = () => (location.pathname.match(/\/detail\/(?:[^/]+\/)?([a-p]{32})/) || [])[1];
    // Extensions that cannot work in Sail, with why.
    const incompatible = __SAIL_INCOMPATIBLE__;
    const refusal = 'Non funziona in Sail';
    // Why, under the button, for the extension shown only: laid over the
    // page, so the store's own layout stays as it is.
    const note = (button, id, why) => {
        for (const old of document.querySelectorAll('[data-sail-note]')) if (old.dataset.sailNote !== id) old.remove();
        if (!why || !button) return;
        let words = document.querySelector(`[data-sail-note="${id}"]`);
        if (!words) {
            words = document.createElement('div');
            words.dataset.sailNote = id;
            words.textContent = why;
            words.style.cssText = 'position:absolute;z-index:2147483646;width:300px;text-align:right;font:13px/1.4 -apple-system,system-ui,sans-serif;color:#d93025;pointer-events:none';
            document.body.appendChild(words);
        }
        const place = button.getBoundingClientRect();
        words.style.top = `${place.bottom + scrollY + 8}px`;
        words.style.left = `${Math.min(place.right, document.documentElement.clientWidth - 16) + scrollX - 300}px`;
    };
    // The store's own button, as it shows to Chrome: it installs into Sail.
    const native = /^(Aggiungi|Aggiungi a Chrome|Add|Add to Chrome|Rimuovi da Chrome|Remove from Chrome)$/;
    // Without Chrome's own install functions the store says the item is
    // unavailable: Sail installs it, so the notice goes.
    const unavailable = /^(Elemento al momento non disponibile|This item is currently unavailable|Item currently unavailable)/;
    const hideNotice = () => {
        const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
            if (!unavailable.test(node.textContent.trim())) continue;
            // Up to the notice's own box, never as far as the extension's
            // title, icon and button.
            let box = node.parentElement;
            while (box.parentElement
                && !box.parentElement.querySelector('h1, h2, img, button:not([aria-label])')
                && box.parentElement.textContent.trim().length < 200) box = box.parentElement;
            box.style.display = 'none';
        }
    };
    const leaf = (element) => {
        for (const node of element.querySelectorAll('*')) {
            if (!node.children.length && native.test((node.textContent || '').trim())) return node;
        }
        return element;
    };
    const pending = new Map();
    window.__sailInstalled = (id, ok) => {
        for (const [button, wanted] of pending) {
            if (wanted !== id) continue;
            leaf(button).textContent = ok ? 'Aggiunta a Sail' : 'Riprova ad aggiungere';
            button.disabled = ok;
            if (!ok) button.__sailBusy = false;
            pending.delete(button);
        }
    };
    let fallback = null;
    const update = () => {
        const id = idOf();
        if (!id || !document.body) {
            if (fallback) { fallback.remove(); fallback = null; }
            return;
        }
        hideNotice();
        const why = incompatible[id];
        if (!why) note(null, id, null);
        let found = false;
        for (const button of document.querySelectorAll('button')) {
            const label = (button.textContent || '').trim();
            if (!button.__sail && (!native.test(label) || button.getAttribute('aria-label'))) continue;
            found = true;
            if (why) {
                if (label !== refusal) leaf(button).textContent = refusal;
                button.disabled = true;
                button.title = why;
                note(button, id, why);
            } else if (label === refusal) {
                leaf(button).textContent = 'Aggiungi a Sail';
                button.removeAttribute('title');
            }
            // The store draws it again now and then: it stays Sail's.
            if (!why && !button.__sailBusy && !pending.has(button) && label !== 'Aggiunta a Sail') {
                if (label !== 'Aggiungi a Sail' && label !== 'Riprova ad aggiungere') leaf(button).textContent = 'Aggiungi a Sail';
                button.disabled = false;
                button.removeAttribute('disabled');
            }
            if (button.__sail) continue;
            button.__sail = true;
            button.addEventListener('click', (event) => {
                event.preventDefault();
                event.stopImmediatePropagation();
                if (button.__sailBusy || incompatible[idOf()]) return;
                button.__sailBusy = true;
                pending.set(button, idOf());
                leaf(button).textContent = 'Aggiunta in corso…';
                __sailPost('install ' + idOf());
            }, true);
        }
        // The store as Safari sees it: «Passa a Chrome», and no button.
        // Sail's own one, in the corner, does the same.
        if (!found && !fallback) {
            fallback = document.createElement('button');
            fallback.textContent = 'Aggiungi a Sail';
            fallback.style.cssText = 'position:fixed;right:24px;bottom:24px;z-index:2147483647;padding:12px 20px;border:0;border-radius:24px;background:#3b6df0;color:#fff;font:600 14px -apple-system,system-ui,sans-serif;box-shadow:0 8px 24px rgba(0,0,0,.3);cursor:pointer';
            fallback.addEventListener('click', () => {
                if (incompatible[idOf()]) return;
                pending.set(fallback, idOf());
                fallback.textContent = 'Aggiunta in corso…';
                __sailPost('install ' + idOf());
            });
            document.body.appendChild(fallback);
        } else if (found && fallback) {
            fallback.remove();
            fallback = null;
        }
        if (fallback && !pending.has(fallback)) {
            fallback.textContent = why ? refusal : 'Aggiungi a Sail';
            fallback.disabled = !!why;
            fallback.title = why || '';
            fallback.style.opacity = why ? '0.6' : '1';
        }
    };
    // At once when the store draws, and now and then besides.
    let queued = false;
    const soon = () => {
        if (queued) return;
        queued = true;
        requestAnimationFrame(() => { queued = false; update(); });
    };
    new MutationObserver(soon).observe(document, { subtree: true, childList: true, characterData: true });
    setInterval(update, 800);
    document.addEventListener('DOMContentLoaded', update);
})();
"#;

/// Moves the watched video to picture-in-picture, or brings every video
/// back to its page. Returns whether a video moved.
pub fn picture_in_picture(on: bool) -> String {
    format!(
        r#"
(() => {{
    const on = {on};
    const playing = v => !v.paused && !v.ended && v.readyState >= 2;
    const videos = [...document.querySelectorAll('video')].filter(v =>
        typeof v.webkitSetPresentationMode === 'function' && !v.disablePictureInPicture);
    if (!on) {{
        let moved = false;
        for (const v of videos) {{
            if (v.webkitPresentationMode === 'picture-in-picture') {{
                v.webkitSetPresentationMode('inline');
                moved = true;
            }}
        }}
        return moved;
    }}
    const area = v => {{ const r = v.getBoundingClientRect(); return r.width * r.height; }};
    const video = videos
        .filter(v => playing(v) && !v.muted && v.volume > 0)
        .sort((a, b) => area(b) - area(a))[0];
    if (!video || !video.webkitSupportsPresentationMode('picture-in-picture')) return false;
    video.webkitSetPresentationMode('picture-in-picture');
    return true;
}})()
"#
    )
}

/// The same with the web's standard calls, for Chromium's engine: a promise
/// of whether a video moved. Asking for the window wants the user's
/// gesture, so the system runs it as if the user had clicked.
pub fn standard_picture_in_picture(on: bool) -> String {
    format!(
        r#"
(async () => {{
    const on = {on};
    if (!on) {{
        if (!document.pictureInPictureElement) return false;
        try {{ await document.exitPictureInPicture(); return true; }} catch (e) {{ return false; }}
    }}
    if (!document.pictureInPictureEnabled) return false;
    const playing = v => !v.paused && !v.ended && v.readyState >= 2;
    const area = v => {{ const r = v.getBoundingClientRect(); return r.width * r.height; }};
    const video = [...document.querySelectorAll('video')]
        .filter(v => !v.disablePictureInPicture && playing(v) && !v.muted && v.volume > 0)
        .sort((a, b) => area(b) - area(a))[0];
    if (!video) return false;
    try {{ await video.requestPictureInPicture(); return true; }} catch (e) {{ return false; }}
}})()
"#
    )
}

/// The controls of Sail's own picture-in-picture, over the video that
/// fills the page in its window (`isolate_video`): as macOS's, but the time
/// bar can be clicked and dragged. In a closed shadow root in Sail's world,
/// so the page neither sees nor styles them. They show while the pointer is
/// over the window (`__sailPipHover`, from Sail) and hide a moment after.
/// They grow and shrink with the window. Its edges and corners show the
/// resizing pointers and tell Sail `pip-resize <edges>` (`top left`…), as
/// the page covers the window's own. The page also tells Sail `pip-drag`
/// (moving the window), `pip-back` (back to the tab), `pip-close` (the
/// video paused), `pip-lost` (no video to hold) and `pip-aspect <width>
/// <height>`.
pub fn pip_controls(on: bool) -> String {
    PIP_CONTROLS.replace("__SAIL_ON__", if on { "true" } else { "false" })
}

/// The floating page changed: if it is a new document, which lost the
/// video's place and the controls, they come back.
pub fn pip_again() -> String {
    format!(
        "(() => {{ if (window.__sailPip) return true; {}; return {}; }})()",
        isolate_video(true).trim().trim_end_matches(';'),
        pip_controls(true).trim().trim_end_matches(';'),
    )
}

const PIP_CONTROLS: &str = r#"
(() => {
    const post = message => { try { __sailPost(message); } catch (_) {} };
    if (window.__sailPip) { window.__sailPip.remove(); window.__sailPip = null; }
    if (!__SAIL_ON__) return true;
    const area = v => { const r = v.getBoundingClientRect(); return r.width * r.height; };
    const video = (window.__sailDock && window.__sailDock.video)
        || [...document.querySelectorAll('video')].sort((a, b) => area(b) - area(a))[0];
    // No video to hold: the window gives the page back.
    if (!video) { post('pip-lost'); return false; }
    const icon = path => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">${path}</svg>`;
    const PLAY = '<svg viewBox="0 0 24 24"><path d="M7 4.8v14.4a1 1 0 0 0 1.5.86l11.9-7.2a1 1 0 0 0 0-1.72L8.5 3.94A1 1 0 0 0 7 4.8z" fill="currentColor"/></svg>';
    const PAUSE = '<svg viewBox="0 0 24 24"><rect x="5.5" y="4" width="4.6" height="16" rx="1.4" fill="currentColor"/><rect x="13.9" y="4" width="4.6" height="16" rx="1.4" fill="currentColor"/></svg>';
    // A round arrow with the seconds inside, as on Apple's players.
    const SKIP = back => `<svg viewBox="0 0 32 32"><g ${back ? '' : 'transform="matrix(-1 0 0 1 32 0)"'}>`
        + '<path d="M16 6.5A10.5 10.5 0 1 1 6.91 11.75" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/>'
        + '<path d="M11.4 6.5l5.2-3.3v6.6z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/></g>'
        + '<text x="16" y="20.6" text-anchor="middle" font-size="9.4" font-weight="700" fill="currentColor" font-family="-apple-system, BlinkMacSystemFont, system-ui, sans-serif">10</text></svg>';
    const SPEAKER = '<path d="M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6A1.4 1.4 0 0 1 5.4 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.4a1.4 1.4 0 0 1 1 .4l3.4 3.4a.7.7 0 0 0 1.2-.5z" fill="currentColor"/>';
    const VOLUME = level => icon(SPEAKER + (level === 0 ? '<path d="M22 9l-6 6M16 9l6 6"/>'
        : '<path d="M15.5 9a4.5 4.5 0 0 1 0 6"/>' + (level > 1 ? '<path d="M18.8 5.8a9 9 0 0 1 0 12.4"/>' : '')));
    const host = document.createElement('sail-pip');
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;display:block;pointer-events:none;';
    const root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>
        .ui { --k:1; position:absolute; inset:0; opacity:0; transition:opacity .22s ease; color:#fff;
            font:600 calc(12px * var(--k)) -apple-system, BlinkMacSystemFont, system-ui, sans-serif; -webkit-font-smoothing:antialiased; }
        .ui.show { opacity:1; }
        .shade { position:absolute; inset:0; pointer-events:none;
            background:linear-gradient(180deg, rgba(0,0,0,.42) 0, rgba(0,0,0,0) 28%, rgba(0,0,0,0) 58%, rgba(0,0,0,.55) 100%); }
        .drag { position:absolute; inset:0; pointer-events:auto; }
        button { all:unset; box-sizing:border-box; pointer-events:auto; cursor:default; display:flex;
            align-items:center; justify-content:center; color:#fff; position:relative; flex:none; }
        button svg { display:block; }
        .ui:not(.show) button, .ui:not(.show) .bar, .ui:not(.show) .pop { pointer-events:none; }
        .glass { background:rgba(26,26,30,.42); -webkit-backdrop-filter:blur(22px) saturate(1.3); backdrop-filter:blur(22px) saturate(1.3);
            box-shadow:inset 0 0 0 .5px rgba(255,255,255,.2), inset 0 1px 0 rgba(255,255,255,.12), 0 calc(6px * var(--k)) calc(20px * var(--k)) rgba(0,0,0,.3); }
        .round { width:calc(32px * var(--k)); height:calc(32px * var(--k)); border-radius:50%; transition:transform .12s ease, background .15s ease; }
        .round svg { width:calc(16px * var(--k)); height:calc(16px * var(--k)); }
        .round:hover { background:rgba(70,70,76,.55); }
        .round:active, .glyph:active, .small:active { transform:scale(.9); }
        .top { position:absolute; top:calc(10px * var(--k)); left:calc(10px * var(--k)); right:calc(10px * var(--k));
            display:flex; justify-content:space-between; pointer-events:none; }
        .center { position:absolute; left:50%; top:50%; transform:translate(-50%,-50%); display:flex; align-items:center;
            gap:calc(22px * var(--k)); pointer-events:none; }
        .glyph { width:calc(46px * var(--k)); height:calc(46px * var(--k)); border-radius:50%;
            filter:drop-shadow(0 1px 4px rgba(0,0,0,.5)); transition:background .15s ease, transform .12s ease; }
        .glyph:hover { background:rgba(255,255,255,.14); }
        .glyph svg { width:calc(30px * var(--k)); height:calc(30px * var(--k)); }
        .glyph.play { width:calc(62px * var(--k)); height:calc(62px * var(--k)); }
        .glyph.play svg { width:calc(38px * var(--k)); height:calc(38px * var(--k)); }
        .bar { position:absolute; left:calc(10px * var(--k)); right:calc(10px * var(--k)); bottom:calc(10px * var(--k));
            height:calc(34px * var(--k)); border-radius:calc(17px * var(--k)); padding:0 calc(6px * var(--k)) 0 calc(14px * var(--k));
            box-sizing:border-box; display:flex; align-items:center; gap:calc(9px * var(--k)); pointer-events:auto; }
        .time { font-variant-numeric:tabular-nums; font-size:calc(11.5px * var(--k)); min-width:calc(34px * var(--k)); text-align:center; flex:none; }
        .track { position:relative; flex:1; height:calc(24px * var(--k)); display:flex; align-items:center; min-width:0; }
        .rail, .loaded, .played { position:absolute; left:0; height:calc(4px * var(--k)); border-radius:3px; transition:height .12s ease; }
        .rail { right:0; background:rgba(255,255,255,.22); }
        .loaded { background:rgba(255,255,255,.34); width:0; }
        .played { background:#fff; width:0; }
        .track:hover .rail, .track:hover .loaded, .track:hover .played,
        .track.held .rail, .track.held .loaded, .track.held .played { height:calc(6px * var(--k)); }
        .knob { position:absolute; left:0; width:calc(13px * var(--k)); height:calc(13px * var(--k)); margin-left:calc(-6.5px * var(--k));
            border-radius:50%; background:#fff; box-shadow:0 1px 5px rgba(0,0,0,.45); transform:scale(0); transition:transform .12s ease; }
        .track:hover .knob, .track.held .knob { transform:scale(1); }
        .tip { position:absolute; bottom:calc(28px * var(--k)); padding:calc(3px * var(--k)) calc(7px * var(--k)); border-radius:calc(8px * var(--k));
            font-size:calc(11px * var(--k)); font-variant-numeric:tabular-nums; transform:translateX(-50%); opacity:0;
            transition:opacity .12s ease; pointer-events:none; white-space:nowrap; }
        .track:hover .tip, .track.held .tip { opacity:1; }
        .live { font-size:calc(11px * var(--k)); letter-spacing:.04em; display:none; flex:1; }
        .ui.is-live .track, .ui.is-live .left { display:none; }
        .ui.is-live .live { display:block; }
        .small { width:calc(28px * var(--k)); height:calc(28px * var(--k)); border-radius:50%; transition:background .15s ease, transform .12s ease; }
        .small:hover { background:rgba(255,255,255,.14); }
        .small svg { width:calc(17px * var(--k)); height:calc(17px * var(--k)); }
        .volume { position:relative; display:flex; flex:none; }
        .pop { position:absolute; left:50%; bottom:100%; padding-bottom:calc(12px * var(--k)); opacity:0; pointer-events:none;
            transform:translate(-50%, calc(6px * var(--k))); transition:opacity .16s ease, transform .16s ease; }
        .volume:hover .pop, .volume.held .pop { opacity:1; transform:translate(-50%, 0); pointer-events:auto; }
        .vbox { width:calc(32px * var(--k)); height:calc(118px * var(--k)); border-radius:calc(16px * var(--k));
            padding:calc(13px * var(--k)) 0; box-sizing:border-box; display:flex; justify-content:center; }
        .vtrack { position:relative; width:calc(24px * var(--k)); height:100%; }
        .vrail, .vfill { position:absolute; left:50%; bottom:0; width:calc(4px * var(--k)); margin-left:calc(-2px * var(--k)); border-radius:3px; }
        .vrail { top:0; background:rgba(255,255,255,.22); }
        .vfill { background:#fff; height:0; }
        .vknob { position:absolute; left:50%; bottom:0; width:calc(13px * var(--k)); height:calc(13px * var(--k));
            margin:0 0 calc(-6.5px * var(--k)) calc(-6.5px * var(--k)); border-radius:50%; background:#fff; box-shadow:0 1px 5px rgba(0,0,0,.45); }
        .edge { position:absolute; pointer-events:auto; }
        .e-top { top:0; left:14px; right:14px; height:6px; cursor:ns-resize; }
        .e-bottom { bottom:0; left:14px; right:14px; height:6px; cursor:ns-resize; }
        .e-left { left:0; top:14px; bottom:14px; width:6px; cursor:ew-resize; }
        .e-right { right:0; top:14px; bottom:14px; width:6px; cursor:ew-resize; }
        .e-top-left { top:0; left:0; width:14px; height:14px; cursor:nwse-resize; }
        .e-bottom-right { bottom:0; right:0; width:14px; height:14px; cursor:nwse-resize; }
        .e-top-right { top:0; right:0; width:14px; height:14px; cursor:nesw-resize; }
        .e-bottom-left { bottom:0; left:0; width:14px; height:14px; cursor:nesw-resize; }
        .ui.narrow .left, .ui.narrow .skip { display:none; }
        .ui.short .center { display:none; }
    </style>
    <div class="ui">
        <div class="shade"></div>
        <div class="drag"></div>
        <div class="top">
            <button class="round glass back" title="Torna alla scheda">${icon('<path d="M21 10V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h5"/><path d="M14 14l-5-5"/><path d="M9 13V9h4"/><rect x="14" y="15" width="7" height="5" rx="1"/>')}</button>
            <button class="round glass close" title="Chiudi">${icon('<path d="M17 7 7 17M7 7l10 10"/>')}</button>
        </div>
        <div class="center">
            <button class="glyph skip backward" title="Indietro di 10 secondi">${SKIP(true)}</button>
            <button class="glyph play" title="Riproduci o metti in pausa"></button>
            <button class="glyph skip forward" title="Avanti di 10 secondi">${SKIP(false)}</button>
        </div>
        <div class="bar glass">
            <span class="time now">0:00</span>
            <div class="track"><div class="rail"></div><div class="loaded"></div><div class="played"></div><div class="knob"></div><div class="tip glass">0:00</div></div>
            <span class="live">IN DIRETTA</span>
            <span class="time left">-0:00</span>
            <div class="volume">
                <div class="pop"><div class="vbox glass"><div class="vtrack"><div class="vrail"></div><div class="vfill"></div><div class="vknob"></div></div></div></div>
                <button class="small mute" title="Audio"></button>
            </div>
        </div>
    </div>
    <div class="edge e-top" data-edges="top"></div><div class="edge e-bottom" data-edges="bottom"></div>
    <div class="edge e-left" data-edges="left"></div><div class="edge e-right" data-edges="right"></div>
    <div class="edge e-top-left" data-edges="top left"></div><div class="edge e-top-right" data-edges="top right"></div>
    <div class="edge e-bottom-left" data-edges="bottom left"></div><div class="edge e-bottom-right" data-edges="bottom right"></div>`;
    document.documentElement.appendChild(host);
    // The video's own controls would show under these.
    const hadControls = video.controls;
    video.controls = false;
    const $ = selector => root.querySelector(selector);
    const ui = $('.ui'), drag = $('.drag'), track = $('.track'), played = $('.played'), loaded = $('.loaded'), knob = $('.knob'), tip = $('.tip');
    const play = $('.play'), now = $('.now'), left = $('.left');
    const volume = $('.volume'), mute = $('.mute'), vtrack = $('.vtrack'), vfill = $('.vfill'), vknob = $('.vknob');
    const time = seconds => {
        if (!isFinite(seconds)) return '--:--';
        seconds = Math.max(0, Math.floor(seconds));
        const h = Math.floor(seconds / 3600), m = Math.floor(seconds % 3600 / 60), s = seconds % 60;
        return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(s).padStart(2, '0');
    };
    // Everything grows and shrinks with the window.
    const fit = () => {
        const k = Math.min(1.7, Math.max(0.62, Math.min(innerWidth / 560, innerHeight / 315)));
        ui.style.setProperty('--k', k.toFixed(3));
        ui.classList.toggle('narrow', innerWidth < 330);
        ui.classList.toggle('short', innerHeight < 170);
    };
    let held = false, overControl = false, hideTimer = 0;
    const show = () => {
        ui.classList.add('show');
        clearTimeout(hideTimer);
        hideTimer = setTimeout(() => { if (!held && !overControl) ui.classList.remove('show'); }, 2400);
    };
    const hide = () => { if (!held) { clearTimeout(hideTimer); overControl = false; ui.classList.remove('show'); } };
    const draw = fraction => {
        const percent = Math.min(100, Math.max(0, fraction * 100)) + '%';
        played.style.width = percent;
        knob.style.left = percent;
    };
    const update = () => {
        const duration = video.duration;
        ui.classList.toggle('is-live', duration === Infinity);
        if (!held) draw(isFinite(duration) && duration > 0 ? video.currentTime / duration : 0);
        now.textContent = time(video.currentTime);
        left.textContent = isFinite(duration) ? '-' + time(duration - video.currentTime) : '';
        try {
            const ranges = video.buffered;
            if (ranges.length && isFinite(duration) && duration > 0) loaded.style.width = Math.min(100, ranges.end(ranges.length - 1) / duration * 100) + '%';
        } catch (_) {}
        play.innerHTML = video.paused ? PLAY : PAUSE;
    };
    const sound = () => {
        const level = video.muted || video.volume === 0 ? 0 : video.volume < .5 ? 1 : 2;
        mute.innerHTML = VOLUME(level);
        const percent = (video.muted ? 0 : video.volume) * 100 + '%';
        vfill.style.height = percent;
        vknob.style.bottom = percent;
    };
    const aspect = () => { if (video.videoWidth && video.videoHeight) post(`pip-aspect ${video.videoWidth} ${video.videoHeight}`); };
    const at = event => {
        const rect = track.getBoundingClientRect();
        return Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
    };
    const seek = event => {
        const fraction = at(event);
        draw(fraction);
        if (isFinite(video.duration)) video.currentTime = fraction * video.duration;
    };
    const point = event => {
        const fraction = at(event);
        tip.style.left = fraction * 100 + '%';
        tip.textContent = time(fraction * (video.duration || 0));
    };
    const level = event => {
        const rect = vtrack.getBoundingClientRect();
        const fraction = Math.min(1, Math.max(0, (rect.bottom - event.clientY) / rect.height));
        video.volume = fraction;
        video.muted = fraction === 0;
    };
    const listeners = [];
    const on = (target, type, handler) => { target.addEventListener(type, handler); listeners.push([target, type, handler]); };
    on(root, 'pointermove', event => { overControl = event.target !== drag; show(); });
    on(drag, 'mousedown', event => { if (event.button === 0 && event.detail === 1) post('pip-drag'); });
    on(drag, 'dblclick', () => post('pip-back'));
    for (const edge of root.querySelectorAll('.edge')) {
        on(edge, 'mousedown', event => { if (event.button === 0) { event.preventDefault(); post('pip-resize ' + edge.dataset.edges); } });
    }
    on($('.back'), 'click', () => post('pip-back'));
    on($('.close'), 'click', () => { video.pause(); post('pip-close'); });
    on(play, 'click', () => { if (video.paused) video.play(); else video.pause(); show(); });
    on($('.backward'), 'click', () => { video.currentTime = Math.max(0, video.currentTime - 10); show(); });
    on($('.forward'), 'click', () => { video.currentTime = Math.min(isFinite(video.duration) ? video.duration : Infinity, video.currentTime + 10); show(); });
    on(track, 'pointerdown', event => { held = true; track.setPointerCapture(event.pointerId); track.classList.add('held'); point(event); seek(event); });
    on(track, 'pointermove', event => { point(event); if (held) seek(event); });
    on(track, 'pointerup', () => { held = false; track.classList.remove('held'); update(); show(); });
    on(track, 'pointercancel', () => { held = false; track.classList.remove('held'); });
    on(mute, 'click', () => {
        if (video.muted || video.volume === 0) { if (video.volume === 0) video.volume = .5; video.muted = false; }
        else video.muted = true;
        show();
    });
    on(vtrack, 'pointerdown', event => { held = true; vtrack.setPointerCapture(event.pointerId); volume.classList.add('held'); level(event); });
    on(vtrack, 'pointermove', event => { if (held) level(event); });
    on(vtrack, 'pointerup', () => { held = false; volume.classList.remove('held'); show(); });
    on(vtrack, 'pointercancel', () => { held = false; volume.classList.remove('held'); });
    for (const type of ['timeupdate', 'play', 'pause', 'durationchange', 'progress', 'seeked', 'emptied']) on(video, type, update);
    on(video, 'volumechange', sound);
    on(video, 'loadedmetadata', aspect);
    on(video, 'resize', aspect);
    on(window, 'resize', fit);
    fit();
    update();
    sound();
    aspect();
    show();
    window.__sailPipHover = inside => (inside ? show() : hide());
    window.__sailPip = {
        remove() {
            for (const [target, type, handler] of listeners) target.removeEventListener(type, handler);
            clearTimeout(hideTimer);
            host.remove();
            if (hadControls) video.controls = true;
            window.__sailPipHover = null;
        },
    };
    return true;
})()
"#;

/// Plays or pauses the docked video, or the page's main one.
pub const TOGGLE_PLAYBACK: &str = r#"
(() => {
    const docked = window.__sailDock && window.__sailDock.video;
    const area = v => { const r = v.getBoundingClientRect(); return r.width * r.height; };
    const video = docked || [...document.querySelectorAll('video')].sort((a, b) => area(b) - area(a))[0];
    if (!video) return false;
    if (video.paused) { video.play(); } else { video.pause(); }
    return true;
})()
"#;

/// Makes the playing video fill the page (`on`), or undoes it. Only the
/// video is seen: everything else in the page turns invisible, so its bars
/// and stacked layers (YouTube's) cannot cover it. The rules are in a sheet
/// of their own, on marked elements, so a player rewriting the video's
/// size in its style (YouTube's does, at every resize) cannot undo them;
/// the video's ancestors lose what would trap a fixed element (transforms,
/// filters, containment). Undoing takes the sheet and the marks away.
pub fn isolate_video(on: bool) -> String {
    format!(
        r#"
(() => {{
    const dock = window.__sailDock || (window.__sailDock = {{}});
    if (!{on}) {{
        if (!dock.sheet) return false;
        dock.sheet.remove();
        for (const element of document.querySelectorAll('[data-sail-dock],[data-sail-dock-up]')) {{
            element.removeAttribute('data-sail-dock');
            element.removeAttribute('data-sail-dock-up');
        }}
        dock.sheet = dock.video = null;
        return true;
    }}
    if (dock.sheet && dock.sheet.isConnected) return true;
    const playing = v => !v.paused && !v.ended && v.readyState >= 2;
    const area = v => {{ const r = v.getBoundingClientRect(); return r.width * r.height; }};
    const videos = [...document.querySelectorAll('video')].sort((a, b) => area(b) - area(a));
    const video = videos.find(playing) || videos[0];
    if (!video) return false;
    video.setAttribute('data-sail-dock', '');
    for (let element = video.parentElement; element && element !== document.documentElement;
         element = element.parentElement) {{
        element.setAttribute('data-sail-dock-up', '');
    }}
    const sheet = document.createElement('style');
    sheet.textContent = `
        html, body {{ overflow: hidden !important; background: #000 !important; }}
        body * {{ visibility: hidden !important; }}
        [data-sail-dock-up] {{ transform: none !important; filter: none !important; backdrop-filter: none !important;
            perspective: none !important; contain: none !important; will-change: auto !important;
            clip-path: none !important; mask: none !important; opacity: 1 !important; }}
        video[data-sail-dock] {{ position: fixed !important; inset: 0 !important; width: 100vw !important;
            height: 100vh !important; min-width: 0 !important; min-height: 0 !important; max-width: none !important;
            max-height: none !important; margin: 0 !important; padding: 0 !important; border: 0 !important;
            transform: none !important; translate: none !important; scale: none !important; rotate: none !important;
            clip-path: none !important; object-fit: contain !important; background: #000 !important;
            visibility: visible !important; opacity: 1 !important; z-index: 2147483647 !important; }}`;
    document.documentElement.appendChild(sheet);
    Object.assign(dock, {{ sheet, video }});
    return true;
}})()
"#
    )
}

/// How many times `text` appears in the page's visible text, ignoring case,
/// for the find bar's count.
pub fn count_matches(text: &str) -> String {
    format!(
        r#"
(() => {{
    const needle = {needle}.toLocaleLowerCase();
    if (!needle) return 0;
    const text = (document.body ? document.body.innerText : '').toLocaleLowerCase();
    let count = 0;
    for (let at = text.indexOf(needle); at !== -1; at = text.indexOf(needle, at + needle.length)) {{
        count += 1;
    }}
    return count;
}})()
"#,
        needle = js_string(text)
    )
}

/// Clears the selection a search leaves on the page.
pub const CLEAR_SELECTION: &str = "window.getSelection().removeAllRanges(); true";

/// `text` as a JavaScript string literal.
fn js_string(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for character in text.chars() {
        match character {
            '"' => literal.push_str("\\\""),
            '\\' => literal.push_str("\\\\"),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\u{2028}' => literal.push_str("\\u2028"),
            '\u{2029}' => literal.push_str("\\u2029"),
            character if (character as u32) < 0x20 => {
                literal.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => literal.push(character),
        }
    }
    literal.push('"');
    literal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_text_becomes_a_safe_literal() {
        assert_eq!(js_string("ciao"), "\"ciao\"");
        assert_eq!(js_string("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(js_string("x\u{2028}y\u{1}"), "\"x\\u2028y\\u0001\"");
        assert!(count_matches("\"); alert(1); (\"").contains(r#""\"); alert(1); (\"""#));
    }

    #[test]
    fn the_command_carries_the_direction() {
        assert!(picture_in_picture(true).contains("const on = true;"));
        assert!(picture_in_picture(false).contains("const on = false;"));
        assert!(standard_picture_in_picture(true).contains("const on = true;"));
        assert!(standard_picture_in_picture(false).contains("const on = false;"));
        assert!(isolate_video(true).contains("if (!true)"));
        assert!(isolate_video(false).contains("if (!false)"));
    }

    #[test]
    fn the_twitch_script_runs_on_twitch_only() {
        assert!(TWITCH_ADS.starts_with("if (/(^|\\.)twitch\\.tv$/.test(location.hostname)) {\n"));
        assert!(TWITCH_ADS.contains("TwitchAdSolutions (vaft)"));
        assert!(TWITCH_ADS.trim_end().ends_with('}'));
    }

    #[test]
    fn every_script_posts_the_systems_way() {
        let post = "window.system.post";
        for script in [PAGE.to_string(), LOGINS.to_string(), store_button()] {
            assert!(script.contains("__sailPost("), "a script that posts says __sailPost");
            let bound = bind(&script, post);
            assert!(!bound.contains("__sailPost"));
            assert!(bound.contains("window.system.post("));
        }
        let tools = bind_devtools("window.tools?.post");
        assert!(!tools.contains("__sailDevtoolsPost"));
        assert!(tools.contains("window.tools?.post(\"devtools:\""));
    }
}
