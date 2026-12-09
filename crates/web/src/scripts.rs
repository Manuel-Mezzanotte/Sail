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

/// Claude's eyes in a page (`claude.js`), for the tools Sail gives Claude:
/// run in Sail's world, where the page cannot change what they read. Each
/// is the body of an async function, giving a string.
pub const CLAUDE: &str = include_str!("claude.js");

/// The page's text, its main content first, as JSON: title, url, text.
pub fn claude_text() -> String {
    format!("{CLAUDE}\nreturn JSON.stringify(window.__sailClaude.text());")
}

/// The page as a tree of roles, names and refs; with `interactive` only
/// what can be clicked or typed into. At most `limit` characters.
pub fn claude_tree(interactive: bool, limit: usize) -> String {
    format!("{CLAUDE}\nreturn window.__sailClaude.tree({interactive}, {limit});")
}

/// Up to 20 elements whose role, name or text has the words of `query`.
pub fn claude_find(query: &str) -> String {
    let query = serde_json::to_string(query).unwrap_or_else(|_| "\"\"".into());
    format!("{CLAUDE}\nreturn window.__sailClaude.find({query});")
}

/// The viewport, as JSON: width and height in CSS pixels, and the
/// screenshot's pixels for each of them (`shot`).
pub fn claude_view() -> String {
    format!("{CLAUDE}\nreturn JSON.stringify(window.__sailClaude.view());")
}

/// One of Claude's actions (`click`, `hover`, `type`, `press`, `scroll`,
/// `formInput`), with its call as JSON; it gives what it did, in words, or
/// throws why it could not.
pub fn claude_act(action: &str, call: &serde_json::Value) -> String {
    format!("{CLAUDE}\nreturn window.__sailClaude.{action}({call});")
}

/// What a page writes in its console, and its errors, kept for Claude: in
/// the page's own world, from the start of every document of Claude's
/// tabs, the last 300.
pub const CLAUDE_CONSOLE: &str = r#"(() => {
    if (window.__sailClaudeConsole) return;
    const kept = [];
    const say = (part) => {
        if (typeof part === 'string') return part;
        if (part instanceof Error) return `${part.name}: ${part.message}`;
        try { return JSON.stringify(part) ?? String(part); } catch (_) { return String(part); }
    };
    const keep = (level, parts, where) => {
        const text = parts.map(say).join(' ');
        kept.push({ level, text: text.length > 2000 ? `${text.slice(0, 2000)}…` : text, where: where || '' });
        if (kept.length > 300) kept.shift();
    };
    for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
        const original = console[level];
        console[level] = function (...parts) {
            keep(level, parts);
            return original.apply(console, parts);
        };
    }
    addEventListener('error', (event) => {
        const failed = event.target;
        if (failed && failed !== window && failed.localName) {
            keep('error', [`Could not load ${failed.currentSrc || failed.src || failed.href || failed.localName}`]);
            return;
        }
        keep('error', [event.message], event.filename ? `${event.filename}:${event.lineno}` : '');
    }, true);
    addEventListener('unhandledrejection', (event) => keep('error', ['Unhandled rejection:', event.reason]));
    Object.defineProperty(window, '__sailClaudeConsole', { value: () => kept.slice() });
})();"#;

/// The console kept by `CLAUDE_CONSOLE`, as lines; `pattern` and
/// `only_errors` choose among them.
pub fn claude_console(pattern: &str, only_errors: bool) -> String {
    let pattern = serde_json::to_string(&pattern.to_lowercase()).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"const kept = window.__sailClaudeConsole ? window.__sailClaudeConsole() : null;
if (!kept) return 'Sail was not listening to this document yet: reload it (navigate with reload) and read again.';
const pattern = {pattern};
const lines = kept
    .filter((entry) => !{only_errors} || entry.level === 'error' || entry.level === 'warn')
    .filter((entry) => !pattern || entry.text.toLowerCase().includes(pattern))
    .slice(-150)
    .map((entry) => `[${{entry.level}}] ${{entry.text}}${{entry.where ? ` (${{entry.where}})` : ''}}`);
return lines.length ? lines.join('\n') : 'Nothing written in the console.';"#
    )
}

/// What the page loaded, from its resource timing: kind, status where the
/// engine says it, address, time and size.
pub fn claude_network(pattern: &str) -> String {
    let pattern = serde_json::to_string(&pattern.to_lowercase()).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"const pattern = {pattern};
const entries = [...performance.getEntriesByType('navigation'), ...performance.getEntriesByType('resource')];
const lines = entries
    .filter((entry) => !pattern || entry.name.toLowerCase().includes(pattern))
    .slice(-150)
    .map((entry) => {{
        const status = entry.responseStatus ? ` ${{entry.responseStatus}}` : '';
        const bytes = entry.transferSize || entry.decodedBodySize;
        const size = bytes ? `, ${{bytes < 1024 ? `${{bytes}} B` : `${{Math.round(bytes / 1024)}} KB`}}` : '';
        return `${{entry.initiatorType || entry.entryType}}${{status}} ${{entry.name}} (${{Math.round(entry.duration)}} ms${{size}})`;
    }});
return lines.length
    ? `${{lines.join('\n')}}\n\n[From the page's resource timing: requests that failed, and other sites' sizes and statuses, may be missing.]`
    : 'Nothing loaded matches.';"#
    )
}

/// Claude's code in the page's own world, as an async function: as an
/// expression, its value; as `statements`, what they return. The value
/// comes back as text: JSON where it can.
pub fn claude_javascript(code: &str, statements: bool) -> String {
    let run = if statements {
        format!("async () => {{\n{code}\n}}")
    } else {
        format!("async () => (\n{code}\n)")
    };
    // An error while running comes back marked (`CLAUDE_THREW`): an error
    // from WebKit then always means the code did not parse in this form.
    format!(
        r#"let value;
try {{
    value = await ({run})();
}} catch (error) {{
    return `{CLAUDE_THREW}${{error && error.name ? `${{error.name}}: ${{error.message}}` : String(error)}}`;
}}
if (value === undefined) return 'undefined';
if (typeof value === 'string') return value;
if (value instanceof Element) return value.outerHTML.slice(0, 5000);
try {{
    const text = JSON.stringify(value, null, 2);
    return text === undefined ? String(value) : text;
}} catch (_) {{
    return String(value);
}}"#
    )
}

/// How `claude_javascript` marks an error the code threw while running.
pub const CLAUDE_THREW: &str = "\u{1}threw:";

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
    let last = '', beat = 0;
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
        // While something plays, the same word again every few seconds:
        // Sail stops trusting a frame that falls silent (one removed, or a
        // document left, says nothing more).
        if (any && !beat) beat = setInterval(() => post(last), 4000);
        if (!any && beat) { clearInterval(beat); beat = 0; }
    };
    // A document leaving says its videos are gone.
    addEventListener('pagehide', () => {
        if (beat) { clearInterval(beat); beat = 0; }
        last = `media ${frame} 0 0 0 0`;
        post(last);
    });
    // Media events do not bubble; capturing on the document sees every
    // video, including the ones added later.
    for (const type of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied',
        'loadedmetadata', 'resize', 'webkitpresentationmodechanged',
        'enterpictureinpicture', 'leavepictureinpicture']) {
        document.addEventListener(type, report, true);
    }
    document.addEventListener('mousedown', () => post('focus'), true);
    report();

    // The page's own picture-in-picture button (`PIP_REDIRECT`): Sail's
    // window instead, only right after the user's click or key.
    document.addEventListener('sail-pip-request', event => {
        if (navigator.userActivation && !navigator.userActivation.isActive) return;
        // A page out of sight asking (some players do as the tab is left)
        // is not the user.
        if (document.visibilityState === 'hidden') return;
        window.__sailPipWanted = event.composedPath()[0];
        post('pip-request');
    }, true);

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

    // The page's icon, the largest declared one, else /favicon.ico: drawn
    // here, with the page's own session, as a 64-pixel PNG (`icon-png`).
    // Sail's own download of it gets a sign-in page from a site behind a
    // sign-in (FilieraFacile, ISMEA's area) and cannot read SVG nor icons
    // written in the page; it stays for what cannot be drawn here (`icon`).
    const iconAddresses = () => {
        const size = link => Math.max(0, ...(link.getAttribute('sizes') || '')
            .split(/\s+/).map(s => parseInt(s, 10) || 0));
        const links = [...document.querySelectorAll(
            'link[rel~="icon"], link[rel="apple-touch-icon"], link[rel="apple-touch-icon-precomposed"]')]
            .filter(link => link.href);
        links.sort((a, b) => size(b) - size(a));
        const addresses = links.map(link => link.href);
        if (location.protocol.startsWith('http')) addresses.push(`${location.origin}/favicon.ico`);
        return [...new Set(addresses)];
    };
    const drawIcon = async address => {
        const response = await fetch(address, { credentials: 'include' });
        if (!response.ok) return null;
        const blob = await response.blob();
        if (!blob.size || blob.size > 2000000 || /^text\//.test(blob.type)) return null;
        let picture = null, url = null;
        try {
            try { picture = await createImageBitmap(blob); } catch (_) {
                // SVG, which a bitmap does not take: through an image.
                url = URL.createObjectURL(blob);
                const image = new Image();
                image.src = url;
                await image.decode();
                picture = image;
            }
            const width = picture.width || picture.naturalWidth || 64;
            const height = picture.height || picture.naturalHeight || 64;
            const canvas = document.createElement('canvas');
            canvas.width = canvas.height = 64;
            const scale = Math.min(64 / width, 64 / height);
            canvas.getContext('2d').drawImage(picture, (64 - width * scale) / 2, (64 - height * scale) / 2,
                width * scale, height * scale);
            return canvas.toDataURL('image/png');
        } finally {
            if (url) URL.revokeObjectURL(url);
        }
    };
    const sendIcon = async () => {
        const addresses = iconAddresses();
        for (const address of addresses.slice(0, 4)) {
            try {
                const png = await drawIcon(address);
                if (png && png.startsWith('data:image/png;base64,')) {
                    post(`icon-png ${png.slice('data:image/png;base64,'.length)}`);
                    return;
                }
            } catch (_) {}
        }
        const address = addresses.find(address => !address.startsWith('data:') && !/\.svg(\?|$)/i.test(address));
        if (address) post(`icon ${address}`);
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
/// - a video YouTube refuses with its message about ad blockers is asked
///   again through the player, and the message taken off the page;
/// - a video YouTube keeps black and loading is asked again through the
///   player as uBlock Origin does, and the playlist given back to it;
/// - an ad that plays anyway is muted, run to its end and skipped, and the
///   sound comes back after it;
/// - the ad slots in the pages are hidden.
pub const YOUTUBE_ADS: &str = r#"
(() => {
    if (!/(^|\.)youtube\.com$/.test(location.hostname) || window.__sailYoutube) return;
    window.__sailYoutube = true;
    // The check that follows a page whose ads went missing: uBlock Origin
    // gives it nothing to do; so does Sail.
    window.Promise.prototype.then = new Proxy(window.Promise.prototype.then, {
        apply(target, self, args) {
            if (typeof args[0] === 'function' && String(args[0]).includes('onAbnormalityDetected')) {
                args[0] = function () {};
            }
            return Reflect.apply(target, self, args);
        },
    });
    // A page that strips YouTube's ads waits 17 seconds before its video,
    // on a timer whose callback is a native (bound) function. uBlock
    // Origin shortens that timer (`nano-stb [native code], 17000, 0.001`);
    // so does Sail.
    window.setTimeout = new Proxy(window.setTimeout, {
        apply(target, self, args) {
            if (args[1] === 17000 && typeof args[0] === 'function' && String(args[0]).includes('[native code]')) {
                args[1] = 17;
            }
            return Reflect.apply(target, self, args);
        },
    });
    // The player's next request for this video asks it as uBlock Origin
    // does when a video is kept waiting: `params: "eAFgAQ"`, and
    // `#reloadxhr` at the end of the referer (see `unstick` below).
    let quickly = '';
    window.JSON.stringify = new Proxy(window.JSON.stringify, {
        apply(target, self, args) {
            const request = args[0];
            if (quickly && request && typeof request === 'object' && request.attestationRequest && request.videoId === quickly) {
                quickly = '';
                request.params = 'eAFgAQ';
                const playback = request.playbackContext && request.playbackContext.contentPlaybackContext;
                if (playback && typeof playback.referer === 'string' && !playback.referer.endsWith('#reloadxhr')) {
                    playback.referer += '#reloadxhr';
                }
            }
            return Reflect.apply(target, self, args);
        },
    });
    // Only what uBlock Origin takes away today: without `playerAds` or
    // `adBreakHeartbeatParams` YouTube sees the page blocks its ads, and
    // makes the video wait.
    const AD_KEYS = ['adPlacements', 'adSlots'];
    const stripOne = data => {
        for (const key of AD_KEYS) {
            if (key in data) delete data[key];
        }
        // The window YouTube may open over a page it thinks blocks its ads.
        const messages = data.auxiliaryUi && data.auxiliaryUi.messageRenderers;
        if (messages && typeof messages === 'object') {
            for (const key of Object.keys(messages)) {
                if (/enforcementMessageViewModel$/i.test(key)) delete messages[key];
            }
        }
        if (data.playerResponse && typeof data.playerResponse === 'object') stripOne(data.playerResponse);
    };
    const strip = data => {
        if (Array.isArray(data)) {
            // `get_watch`, the request of a video opened from another one,
            // answers with a list: one of its entries has the player's part.
            for (const entry of data) {
                if (entry && typeof entry === 'object' && !Array.isArray(entry)) stripOne(entry);
            }
        } else if (data && typeof data === 'object') {
            stripOne(data);
        }
        return data;
    };
    const parse = JSON.parse;
    JSON.parse = function (...args) { return strip(parse.apply(this, args)); };
    const json = Response.prototype.json;
    Response.prototype.json = function (...args) { return json.apply(this, args).then(strip); };
    // Requests whose answer the browser reads as JSON by itself.
    const response = Object.getOwnPropertyDescriptor(XMLHttpRequest.prototype, 'response');
    if (response && response.get) {
        Object.defineProperty(XMLHttpRequest.prototype, 'response', {
            ...response,
            get() {
                const value = response.get.call(this);
                return this.responseType === 'json' ? strip(value) : value;
            },
        });
    }
    let initial;
    try {
        Object.defineProperty(window, 'ytInitialPlayerResponse', {
            configurable: true,
            get: () => initial,
            set: value => { initial = strip(value); },
        });
    } catch (_) {}

    // YouTube's answer to an account it thinks blocks its ads: no video,
    // only its message in the player's place
    // (`playabilityStatus.errorScreen.enforcementMessageViewModel`). On
    // 4 December 2026 the watch page and `get_watch` gave that answer, while
    // the player's own request (`loadVideoById`, `/youtubei/v1/player`)
    // still gave the video: Sail asks again that way, once per video, then
    // takes the message off the page. uBlock Origin did the same in 2025.
    let askedAgain = '';
    const refused = response => !!(response && response.playabilityStatus
        && response.playabilityStatus.errorScreen
        && response.playabilityStatus.errorScreen.enforcementMessageViewModel);
    // A refused answer may come without `videoDetails`; its microformat
    // still names the video.
    const videoOf = response => {
        if (response.videoDetails && response.videoDetails.videoId) return response.videoDetails.videoId;
        const microformat = response.microformat && response.microformat.playerMicroformatRenderer;
        return microformat && microformat.externalVideoId;
    };
    const startOf = response => {
        const config = response.playerConfig && response.playerConfig.playbackStartConfig;
        if (config && config.startSeconds) return config.startSeconds;
        const time = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s?)?$/.exec(new URLSearchParams(location.search).get('t') || '');
        return time ? (+time[1] || 0) * 3600 + (+time[2] || 0) * 60 + (+time[3] || 0) : 0;
    };
    // A video asked again through the player (`loadVideoById`) leaves the
    // page's playlist out of the player, and «next» would not follow it
    // (seen on 9 December 2026). Once the video has its picture, the page's
    // playlist manager gives it back, as uBlock Origin does.
    let relist = '';
    const askPlayer = (player, id, start, quick) => {
        relist = typeof player.getPlaylistId === 'function' && player.getPlaylistId() ? id : '';
        if (quick) quickly = id;
        player.loadVideoById({ videoId: id, startSeconds: start });
    };
    const giveListBack = player => {
        if (!relist) return;
        const data = typeof player.getVideoData === 'function' && player.getVideoData();
        if (!data || data.video_id !== relist) {
            relist = '';
            return;
        }
        const video = player.querySelector('video');
        if (!video || video.videoWidth === 0) return;
        relist = '';
        if (player.getPlaylistId()) return;
        const manager = document.querySelector('yt-playlist-manager');
        const list = manager && typeof manager.getPlaylistData === 'function' && manager.getPlaylistData();
        if (list && typeof manager.setPlaylistData === 'function') {
            manager.setPlaylistData(list);
            if (typeof manager.setPlayerPlaybackControlData === 'function') {
                manager.setPlayerPlaybackControlData({ playlistPanelRenderer: list });
            }
        }
    };
    const askAgain = () => {
        const page = document.querySelector('ytd-watch-flexy');
        const player = document.getElementById('movie_player');
        const id = new URLSearchParams(location.search).get('v');
        if (!page || !player || !id || typeof player.getPlayerResponse !== 'function') return;
        // The window with YouTube's message, should it open anyway.
        for (const dialog of document.querySelectorAll('tp-yt-paper-dialog[opened]')) {
            if (dialog.querySelector('ytd-enforcement-message-view-model') && typeof dialog.close === 'function') {
                dialog.close();
                player.playVideo();
            }
        }
        const response = player.getPlayerResponse();
        if (!response || videoOf(response) !== id) return;
        if (refused(response)) {
            if (askedAgain === id) return;
            askedAgain = id;
            askPlayer(player, id, startOf(response), false);
        } else if (askedAgain === id) {
            // The video came, but the page still thinks there is none.
            if (page.hasAttribute('player-unavailable')) page.removeAttribute('player-unavailable');
            if (!page.hasAttribute('sail-unblocked')) page.setAttribute('sail-unblocked', '');
        }
    };
    // The wait: on 9 December 2026 YouTube kept the author's videos black
    // and loading for 13–25 seconds, about as long as the ads Sail took away,
    // without asking for a single piece of the video (the old 17-second
    // timer above was not used). Asked again through the player with
    // uBlock Origin's `params: "eAFgAQ"` (see `quickly`), the video came
    // about a second later, 4 times out of 4; asked again plainly, after
    // 5–13 seconds. Sail does that, once per video and page, when a video
    // has had no picture for 1.5 seconds while loading.
    const unstuck = new Set();
    let stuck = { id: '', since: 0 };
    const unstick = player => {
        const video = player.querySelector('video');
        const data = typeof player.getVideoData === 'function' && player.getVideoData();
        const id = data && data.video_id;
        if (!video || !id || unstuck.has(id) || typeof player.loadVideoById !== 'function') return;
        const waiting = player.getPlayerState() === 3 && video.videoWidth === 0 && video.currentTime === 0
            && !player.classList.contains('ad-showing');
        if (!waiting) {
            stuck = { id: '', since: 0 };
            return;
        }
        if (stuck.id !== id) {
            stuck = { id, since: Date.now() };
            return;
        }
        if (Date.now() - stuck.since < 1500) return;
        unstuck.add(id);
        const response = typeof player.getPlayerResponse === 'function' && player.getPlayerResponse();
        askPlayer(player, id, response ? startOf(response) : 0, true);
    };
    document.addEventListener('yt-navigate-start', () => {
        askedAgain = '';
        unstuck.clear();
        relist = '';
        const page = document.querySelector('ytd-watch-flexy');
        if (page) page.removeAttribute('sail-unblocked');
    });

    let mutedForAd = false;
    setInterval(() => {
        askAgain();
        const main = document.getElementById('movie_player');
        if (main) {
            unstick(main);
            giveListBack(main);
        }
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
        ytd-rich-item-renderer:has(ytd-ad-slot-renderer),
        ytd-watch-flexy[sail-unblocked] #error-screen { display: none !important; }`;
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

/// What Sail's picture-in-picture window needs from the page whose video
/// it shows (`isolate_video` holds the video): the video's state, in
/// `pip-state <time> <duration> <buffered> <paused> <volume> <muted>`
/// (durations `inf` live, `nan` unknown), at most four times a second
/// while it plays and at once when it changes; its size, in `pip-aspect
/// <width> <height>`; `pip-lost` when there is no video to hold. The
/// window's controls are AppKit's and call `__sailPipDo(command, value)`:
/// `toggle`, `pause`, `skip <seconds>`, `seek <fraction>`, `volume
/// <level>`, `mute`. The video's own controls are hidden meanwhile.
pub fn pip_agent(on: bool) -> String {
    PIP_AGENT.replace("__SAIL_ON__", if on { "true" } else { "false" })
}

const PIP_AGENT: &str = r#"
(() => {
    const post = message => { try { __sailPost(message); } catch (_) {} };
    if (window.__sailPipAgent) { window.__sailPipAgent.remove(); window.__sailPipAgent = null; }
    if (!__SAIL_ON__) return true;
    const video = window.__sailDock && window.__sailDock.video;
    // No video to hold: the window gives the page back.
    if (!video) { post('pip-lost'); return false; }
    const hadControls = video.controls;
    video.controls = false;
    let last = '', timer = 0;
    const number = value => isFinite(value) ? value.toFixed(2) : (value === Infinity ? 'inf' : 'nan');
    const send = () => {
        clearTimeout(timer);
        timer = 0;
        let buffered = 0;
        try { const ranges = video.buffered; if (ranges.length) buffered = ranges.end(ranges.length - 1); } catch (_) {}
        const message = `pip-state ${number(video.currentTime)} ${number(video.duration)} ${number(buffered)} `
            + `${video.paused ? 1 : 0} ${video.volume.toFixed(3)} ${video.muted ? 1 : 0}`;
        if (message !== last) { last = message; post(message); }
    };
    const soon = () => { if (!timer) timer = setTimeout(send, 250); };
    const aspect = () => { if (video.videoWidth && video.videoHeight) post(`pip-aspect ${video.videoWidth} ${video.videoHeight}`); };
    const listeners = [];
    const on = (type, handler) => { video.addEventListener(type, handler); listeners.push([type, handler]); };
    for (const type of ['timeupdate', 'progress']) on(type, soon);
    for (const type of ['play', 'pause', 'playing', 'waiting', 'ended', 'volumechange', 'durationchange',
        'seeked', 'emptied', 'loadedmetadata']) on(type, send);
    on('loadedmetadata', aspect);
    on('resize', aspect);
    window.__sailPipDo = (command, value) => {
        const end = isFinite(video.duration) ? video.duration : Infinity;
        if (command === 'toggle') { if (video.paused) video.play().catch(() => {}); else video.pause(); }
        else if (command === 'pause') video.pause();
        else if (command === 'skip') video.currentTime = Math.min(end, Math.max(0, video.currentTime + value));
        else if (command === 'seek' && isFinite(video.duration)) video.currentTime = value * video.duration;
        else if (command === 'volume') { video.volume = Math.min(1, Math.max(0, value)); video.muted = value <= 0; }
        else if (command === 'mute') {
            if (video.muted || video.volume === 0) { if (video.volume === 0) video.volume = 0.5; video.muted = false; }
            else video.muted = true;
        }
        send();
    };
    window.__sailPipAgent = {
        remove() {
            for (const [type, handler] of listeners) video.removeEventListener(type, handler);
            clearTimeout(timer);
            if (hadControls) video.controls = true;
            window.__sailPipDo = null;
        },
    };
    send();
    aspect();
    return true;
})()
"#;

/// Puts the video in Sail's picture-in-picture window: held over the page
/// (`isolate_video`), with the agent for the window's controls. Again on a
/// page that has it does nothing, so it runs at each change of the page
/// and takes the video back after a new document. In an embedded frame
/// (`in_frame`), it tells the top page which frame holds the video
/// (`isolate_frame`).
pub fn pip_on(in_frame: bool) -> String {
    let ready = if in_frame { "try { window.top.postMessage({ __sailPipFrame: true }, '*'); } catch (_) {}" } else { "" };
    format!(
        "(() => {{ if (window.__sailPipAgent) return true; {}; const held = {}; {ready} return held; }})()",
        isolate_video(true).trim().trim_end_matches(';'),
        pip_agent(true).trim().trim_end_matches(';'),
    )
}

/// Gives the video back to its page.
pub fn pip_off() -> String {
    format!(
        "(() => {{ {}; {}; return true; }})()",
        pip_agent(false).trim().trim_end_matches(';'),
        isolate_video(false).trim().trim_end_matches(';'),
    )
}

/// The top page of a video in an embedded frame (`on`): the frame that
/// says it holds the video (`pip_on(true)`, by `postMessage`, answered here
/// and kept from the page) is held over the whole page as the video is in
/// it, whatever the depth it is at, found through the windows' frames.
/// Undone with `false`.
pub fn isolate_frame(on: bool) -> String {
    ISOLATE_FRAME.replace("__SAIL_ON__", if on { "true" } else { "false" }).replace("__SAIL_HOLD__", HOLD)
}

const ISOLATE_FRAME: &str = r#"
(() => {
    __SAIL_HOLD__
    const dock = window.__sailFrameDock || (window.__sailFrameDock = {});
    if (!__SAIL_ON__) {
        if (dock.listener) removeEventListener('message', dock.listener, true);
        if (dock.held) release(dock.held);
        if (dock.sheet) dock.sheet.remove();
        const [x, y] = dock.scroll || [0, 0];
        requestAnimationFrame(() => requestAnimationFrame(() => scrollTo(x, y)));
        window.__sailFrameDock = null;
        return true;
    }
    if (dock.listener) return true;
    dock.scroll = [scrollX, scrollY];
    const holds = (view, target, depth) => {
        if (view === target) return true;
        if (depth > 8) return false;
        try { for (let i = 0; i < view.length; i++) if (holds(view[i], target, depth + 1)) return true; } catch (_) {}
        return false;
    };
    const frames = [];
    const walk = root => {
        for (const element of root.querySelectorAll('*')) {
            if (element.localName === 'iframe' || element.localName === 'frame') frames.push(element);
            if (element.shadowRoot) walk(element.shadowRoot);
        }
    };
    dock.listener = event => {
        if (!event.data || event.data.__sailPipFrame !== true) return;
        event.stopImmediatePropagation();
        frames.length = 0;
        walk(document);
        const frame = frames.find(element => { try { return holds(element.contentWindow, event.source, 0); } catch (_) { return false; } });
        if (!frame || (dock.held && dock.held.element === frame)) return;
        if (dock.held) release(dock.held);
        dock.held = take(frame);
    };
    addEventListener('message', dock.listener, true);
    dock.sheet = document.createElement('style');
    dock.sheet.textContent = 'html, body { overflow: hidden !important; }';
    document.documentElement.appendChild(dock.sheet);
    return true;
})()
"#;

/// Holds an element over the whole page (`take`), and lets it go as it was
/// (`release`): in the top layer, as a popover, where no ancestor can clip
/// it, trap it or cover it, and back in it if the page moves it; with its
/// place written in its own style as important, again each time the page
/// rewrites that style (YouTube's player does, at every resize).
const HOLD: &str = r#"
    const STYLE = [
        ['position', 'fixed'], ['inset', '0px'], ['width', '100vw'], ['height', '100vh'],
        ['min-width', '0px'], ['min-height', '0px'], ['max-width', 'none'], ['max-height', 'none'],
        ['margin', '0px'], ['padding', '0px'], ['border', '0px none'], ['border-radius', '0px'],
        ['box-sizing', 'border-box'], ['transform', 'none'], ['translate', 'none'], ['scale', 'none'],
        ['rotate', 'none'], ['filter', 'none'], ['clip-path', 'none'], ['opacity', '1'],
        ['visibility', 'visible'], ['display', 'block'], ['z-index', '2147483647'],
        ['background', '#000'], ['object-fit', 'contain'], ['object-position', '50% 50%'],
    ];
    const take = element => {
        const held = { element, style: element.getAttribute('style'), popover: false, top: false };
        const apply = () => { for (const [name, value] of STYLE) element.style.setProperty(name, value, 'important'); };
        apply();
        held.observer = new MutationObserver(() => { apply(); held.observer.takeRecords(); });
        held.observer.observe(element, { attributes: true, attributeFilter: ['style'] });
        try {
            if (!element.hasAttribute('popover')) { element.setAttribute('popover', 'manual'); held.popover = true; }
            element.showPopover();
            held.top = true;
        } catch (_) {
            if (held.popover) { element.removeAttribute('popover'); held.popover = false; }
        }
        // Moved in the page (YouTube moves its player when the window
        // changes size), it leaves the top layer without a word: back in.
        held.timer = setInterval(() => {
            if (!held.top || !element.isConnected) return;
            try { if (!element.matches(':popover-open')) element.showPopover(); } catch (_) {}
        }, 200);
        return held;
    };
    const release = held => {
        clearInterval(held.timer);
        held.observer.disconnect();
        try { if (held.top) held.element.hidePopover(); } catch (_) {}
        if (held.popover) held.element.removeAttribute('popover');
        if (held.style === null) held.element.removeAttribute('style');
        else held.element.setAttribute('style', held.style);
    };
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

/// Makes the playing video fill the page (`on`), or undoes it: for Sail's
/// picture-in-picture and for the video docked in the sidebar. The video is
/// held over the page (`HOLD`): in the top layer, so YouTube's player box,
/// its bar and its layers can no longer clip or cover it, nor its rewritten
/// style shrink it. The video is the one the page asked to put in
/// picture-in-picture, else the largest playing, else the largest, also
/// inside open shadow roots. Where the top layer is missing, the rest of
/// the page turns invisible and the video's ancestors lose what would trap
/// it instead.
pub fn isolate_video(on: bool) -> String {
    ISOLATE_VIDEO.replace("__SAIL_ON__", if on { "true" } else { "false" }).replace("__SAIL_HOLD__", HOLD)
}

const ISOLATE_VIDEO: &str = r#"
(() => {
    __SAIL_HOLD__
    const dock = window.__sailDock || (window.__sailDock = {});
    if (!__SAIL_ON__) {
        if (!dock.held) return false;
        release(dock.held);
        if (dock.sheet) dock.sheet.remove();
        for (const element of document.querySelectorAll('[data-sail-dock-up]')) element.removeAttribute('data-sail-dock-up');
        // Where the page was scrolled, once it has its size back.
        const [x, y] = dock.scroll || [0, 0];
        requestAnimationFrame(() => requestAnimationFrame(() => scrollTo(x, y)));
        dock.held = dock.sheet = dock.video = dock.scroll = null;
        return true;
    }
    if (dock.held && dock.video && dock.video.isConnected) return true;
    const videos = [];
    const walk = root => {
        for (const element of root.querySelectorAll('*')) {
            if (element.localName === 'video') videos.push(element);
            if (element.shadowRoot) walk(element.shadowRoot);
        }
    };
    walk(document);
    const playing = v => !v.paused && !v.ended && v.readyState >= 2;
    const area = v => { const r = v.getBoundingClientRect(); return r.width * r.height; };
    videos.sort((a, b) => area(b) - area(a));
    const wanted = window.__sailPipWanted;
    const video = (wanted && videos.includes(wanted) ? wanted : null) || videos.find(playing) || videos[0];
    if (!video) return false;
    dock.scroll = [scrollX, scrollY];
    dock.held = take(video);
    dock.video = video;
    let css = 'html, body { overflow: hidden !important; }';
    if (!dock.held.top) {
        for (let element = video.parentElement; element; element = element.parentElement) {
            element.setAttribute('data-sail-dock-up', '');
        }
        css += ' body * { visibility: hidden !important; }'
            + ' [data-sail-dock-up] { transform: none !important; translate: none !important; scale: none !important;'
            + ' rotate: none !important; filter: none !important; backdrop-filter: none !important;'
            + ' perspective: none !important; contain: none !important; container-type: normal !important;'
            + ' content-visibility: visible !important; will-change: auto !important; clip-path: none !important;'
            + ' mask: none !important; opacity: 1 !important; overflow: visible !important; }';
    }
    dock.sheet = document.createElement('style');
    dock.sheet.textContent = css;
    document.documentElement.appendChild(dock.sheet);
    return true;
})()
"#;

/// Gives a page's own picture-in-picture to Sail: its button (YouTube's…)
/// asks for the system's window, which Sail turns off on the Mac. In the
/// page's world, at the start of every frame: asking for it
/// (`requestPictureInPicture`, `webkitSetPresentationMode`) tells Sail's
/// world with a `sail-pip-request` event on the video (`scripts::PAGE`),
/// and the page is told picture-in-picture is there, so it shows its
/// button.
pub const PIP_REDIRECT: &str = r#"
(() => {
    if (window.__sailPipRedirect) return;
    window.__sailPipRedirect = true;
    const ask = video => {
        video.dispatchEvent(new CustomEvent('sail-pip-request', { bubbles: true, composed: true }));
    };
    const window_ = { width: 0, height: 0, onresize: null,
        addEventListener() {}, removeEventListener() {}, dispatchEvent() { return true; } };
    const define = (target, name, descriptor) => {
        try { Object.defineProperty(target, name, { configurable: true, ...descriptor }); } catch (_) {}
    };
    const video = HTMLVideoElement.prototype;
    define(video, 'requestPictureInPicture', { writable: true, value: function () {
        ask(this);
        return Promise.resolve(window_);
    } });
    const setMode = video.webkitSetPresentationMode;
    if (setMode) define(video, 'webkitSetPresentationMode', { writable: true, value: function (mode) {
        if (mode === 'picture-in-picture') { ask(this); return; }
        return setMode.call(this, mode);
    } });
    const supports = video.webkitSupportsPresentationMode;
    if (supports) define(video, 'webkitSupportsPresentationMode', { writable: true, value: function (mode) {
        return mode === 'picture-in-picture' || supports.call(this, mode);
    } });
    define(Document.prototype, 'pictureInPictureEnabled', { get: () => true });
})();
"#;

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
