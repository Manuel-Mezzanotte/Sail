//! When a video goes picture-in-picture by itself, and when it comes back.
//!
//! A video leaves for the floating window when its tab stops being in view
//! (another tab, another app, the window hidden on another desktop) while
//! someone is watching it. It comes back only if Sail sent it there: a
//! picture-in-picture the user opened is theirs to close.

use std::time::Duration;

use crate::TabId;

/// How long a frame's word that something plays holds unless it says it
/// again: a frame says it again every few seconds while it plays
/// (`scripts::PAGE`), so a frame removed, or a document left, while its
/// video played stops counting. Without this a player's frame gone with
/// its video playing kept the page «watching» for good, and the paused
/// video went to picture-in-picture at each change of desktop.
pub const PLAYING_HOLDS: Duration = Duration::from_secs(10);

/// Nothing playing.
const QUIET: MediaState = MediaState { watching: false, pip: false, audible: false, playing: false, framed: false };

/// What a page's videos are doing, as its script reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaState {
    /// A video is playing with sound, wide rather than tall and not looping:
    /// someone chose to watch it. Muted feeds, reels and animated
    /// backgrounds do not count.
    pub watching: bool,
    /// One of the page's videos is in the picture-in-picture window.
    pub pip: bool,
    /// Something on the page plays with sound: a video, or music.
    pub audible: bool,
    /// Something on the page plays, with sound or not.
    pub playing: bool,
    /// The watched video is in a frame the page embeds (a player from
    /// another site), not in the page itself.
    pub framed: bool,
}

impl MediaState {
    /// The page from its frames' last reports with their age: a report that
    /// something plays, older than [`PLAYING_HOLDS`], no longer counts.
    pub fn combine_fresh<'a>(frames: impl IntoIterator<Item = (bool, &'a MediaState, Duration)>) -> MediaState {
        MediaState::combine(frames.into_iter().map(|(main, media, age)| {
            let stale = (media.playing || media.watching || media.audible) && age > PLAYING_HOLDS;
            (main, if stale { &QUIET } else { media })
        }))
    }

    /// The page as a whole, from what each of its frames reports with
    /// whether it is the page itself: anything playing anywhere counts,
    /// and the video is `framed` when only an embedded frame watches one.
    pub fn combine<'a>(frames: impl IntoIterator<Item = (bool, &'a MediaState)>) -> MediaState {
        let mut page = MediaState::default();
        let mut watched_in_page = false;
        for (main, frame) in frames {
            page.watching |= frame.watching;
            page.pip |= frame.pip;
            page.audible |= frame.audible;
            page.playing |= frame.playing;
            watched_in_page |= main && frame.watching;
        }
        page.framed = page.watching && !watched_in_page;
        page
    }
}

/// Remembers the one video Sail moved to picture-in-picture by itself.
#[derive(Debug, Default)]
pub struct AutoPip {
    entered: Option<TabId>,
}

impl AutoPip {
    /// The tab left the user's view. Returns whether to send its video to
    /// picture-in-picture; `other_pip` is whether another video is already
    /// there, since there is only one window.
    pub fn on_leave(&mut self, tab: TabId, media: MediaState, other_pip: bool) -> bool {
        if !media.watching || media.pip || other_pip || self.entered.is_some() {
            return false;
        }
        self.entered = Some(tab);
        true
    }

    /// The tab is in view again. Returns whether to bring its video back.
    pub fn on_return(&mut self, tab: TabId) -> bool {
        if self.entered == Some(tab) {
            self.entered = None;
            return true;
        }
        false
    }

    /// The page reported its picture-in-picture state. A video that left
    /// the window some other way (closed, or the window's own return
    /// button) is no longer Sail's to bring back.
    pub fn on_state(&mut self, tab: TabId, media: MediaState) {
        if self.entered == Some(tab) && !media.pip {
            self.entered = None;
        }
    }

    /// The request failed or the page refused it.
    pub fn cancel(&mut self, tab: TabId) {
        if self.entered == Some(tab) {
            self.entered = None;
        }
    }

    /// The tab is gone.
    pub fn forget(&mut self, tab: TabId) {
        self.cancel(tab);
    }

    pub fn entered(&self) -> Option<TabId> {
        self.entered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WATCHING: MediaState = MediaState {
        watching: true,
        pip: false,
        audible: true,
        playing: true,
        framed: false,
    };

    #[test]
    fn frames_add_up_to_the_page() {
        let quiet = MediaState::default();
        let music = MediaState { audible: true, playing: true, ..quiet };
        let page = MediaState::combine([(true, &music), (false, &WATCHING)]);
        assert!(page.watching && page.audible && page.playing && page.framed);
        let page = MediaState::combine([(true, &WATCHING), (false, &WATCHING)]);
        assert!(page.watching && !page.framed);
        assert_eq!(MediaState::combine([(true, &quiet)]), quiet);
        assert_eq!(MediaState::combine(std::iter::empty()), quiet);
    }

    #[test]
    fn a_frame_that_stopped_saying_it_plays_no_longer_counts() {
        let quiet = MediaState::default();
        let fresh = Duration::from_secs(3);
        let old = Duration::from_secs(30);
        // The page's own video paused, a gone frame's word that it played.
        let page = MediaState::combine_fresh([(true, &quiet, fresh), (false, &WATCHING, old)]);
        assert_eq!(page, quiet);
        // Said again a moment ago: it still plays.
        let page = MediaState::combine_fresh([(true, &quiet, fresh), (false, &WATCHING, fresh)]);
        assert!(page.watching && page.framed);
        // Nothing playing holds whatever its age.
        let paused = MediaState::combine_fresh([(true, &quiet, old)]);
        assert_eq!(paused, quiet);
    }

    #[test]
    fn leaving_a_watched_video_sends_it_and_returning_brings_it_back() {
        let mut auto = AutoPip::default();
        assert!(auto.on_leave(1, WATCHING, false));
        assert_eq!(auto.entered(), Some(1));
        assert!(auto.on_return(1));
        assert_eq!(auto.entered(), None);
    }

    #[test]
    fn nothing_happens_without_a_watched_video() {
        let mut auto = AutoPip::default();
        assert!(!auto.on_leave(1, MediaState::default(), false));
        assert!(!auto.on_return(1));
    }

    #[test]
    fn a_video_already_in_pip_is_left_to_the_user() {
        let mut auto = AutoPip::default();
        let pip = MediaState {
            pip: true,
            ..WATCHING
        };
        assert!(!auto.on_leave(1, pip, false));
        assert!(!auto.on_return(1));
    }

    #[test]
    fn only_one_video_at_a_time() {
        let mut auto = AutoPip::default();
        assert!(!auto.on_leave(1, WATCHING, true));
        assert!(auto.on_leave(1, WATCHING, false));
        assert!(!auto.on_leave(2, WATCHING, false));
    }

    #[test]
    fn returning_to_another_tab_does_not_bring_it_back() {
        let mut auto = AutoPip::default();
        auto.on_leave(1, WATCHING, false);
        assert!(!auto.on_return(2));
        assert_eq!(auto.entered(), Some(1));
    }

    #[test]
    fn a_closed_window_is_forgotten() {
        let mut auto = AutoPip::default();
        auto.on_leave(1, WATCHING, false);
        auto.on_state(1, WATCHING);
        assert!(!auto.on_return(1));
    }

    #[test]
    fn the_state_of_other_tabs_does_not_count() {
        let mut auto = AutoPip::default();
        auto.on_leave(1, WATCHING, false);
        auto.on_state(2, MediaState::default());
        assert!(auto.on_return(1));
    }

    #[test]
    fn closing_or_failing_clears_it() {
        let mut auto = AutoPip::default();
        auto.on_leave(1, WATCHING, false);
        auto.forget(1);
        assert_eq!(auto.entered(), None);
        auto.on_leave(2, WATCHING, false);
        auto.cancel(2);
        assert_eq!(auto.entered(), None);
    }
}
