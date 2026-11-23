//! The JavaScript Sail runs in pages. Everything runs in Sail's own content
//! world: the page shares the DOM but cannot see these functions or post
//! to Sail's message handler.

/// The content world's name, and the message handler's.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const WORLD: &str = "Sail";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const HANDLER: &str = "sail";

/// Injected at the start of every main-frame document. Reports whether a
/// video is being watched and whether one is in picture-in-picture, only
/// when that changes, and reports clicks so Sail knows the page has the
/// keyboard.
///
/// Watching means playing, with sound, wide rather than tall and not
/// looping: muted feeds, reels and animated backgrounds are not watched.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const PAGE: &str = r#"
(() => {
    if (window.__sail) return;
    window.__sail = true;
    const post = message => {
        try { window.webkit.messageHandlers.sail.postMessage(message); } catch (_) {}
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
        const sound = [...document.querySelectorAll('video, audio')].some(audible);
        const message = `media ${watching ? 1 : 0} ${pip ? 1 : 0} ${sound ? 1 : 0}`;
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
    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', sendIcon, { once: true });
    } else {
        sendIcon();
    }
})();
"#;

/// Moves the watched video to picture-in-picture, or brings every video
/// back to its page. Returns whether a video moved.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn picture_in_picture(on: bool) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_carries_the_direction() {
        assert!(picture_in_picture(true).contains("const on = true;"));
        assert!(picture_in_picture(false).contains("const on = false;"));
    }
}
