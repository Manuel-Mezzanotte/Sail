//! Which open tabs go to sleep: their page is closed and its memory freed,
//! and they reopen where they were when selected.
//!
//! A page is Sail's biggest cost (from 40 to 700 MB, measured on 27
//! November 2026), so tabs sleep early:
//! - any tab left alone for the chosen wait (15 minutes unless changed);
//! - a favorite left for 5 minutes, a tab of another space for 2;
//! - beyond the most recently used ones, at most `max_awake` stay awake.
//!
//! A tab in view, beside it (split view), docked in the sidebar, playing
//! something, in picture-in-picture or in Claude's hands never sleeps.

use std::time::Duration;

use crate::{MediaState, TabId};

/// A favorite not in view sleeps after this, if the chosen wait is longer.
pub const FAVORITE_WAIT: Duration = Duration::from_secs(5 * 60);
/// A tab of a space not shown sleeps after this.
pub const OTHER_SPACE_WAIT: Duration = Duration::from_secs(2 * 60);
/// Over the limit, a tab still sleeps only once left this long, so going
/// back and forth between a few tabs never reloads them.
pub const OVER_LIMIT_WAIT: Duration = Duration::from_secs(30);
/// Tabs awake at most, unless changed.
pub const MAX_AWAKE: usize = 4;
/// A tab Claude used stays awake this long after Claude's last call: Claude
/// may think for minutes between two steps, and a page put to sleep loses
/// what was typed in it.
pub const CLAUDE_HOLDS: Duration = Duration::from_secs(10 * 60);

/// Where an open tab sits, for the waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    /// In the space shown.
    ThisSpace,
    /// In another space of the window.
    OtherSpace,
    Favorite,
}

/// An awake tab as the rule sees it.
#[derive(Clone, Copy, Debug)]
pub struct AwakeTab {
    pub id: TabId,
    pub idle: Duration,
    /// In view, beside the one in view, or docked: kept awake.
    pub shown: bool,
    pub media: MediaState,
    pub place: Where,
    /// Claude used it less than [`CLAUDE_HOLDS`] ago.
    pub busy: bool,
}

impl AwakeTab {
    fn kept(&self) -> bool {
        self.shown || self.busy || self.media.audible || self.media.pip
    }
}

/// How eagerly tabs sleep: the chosen wait (`None`, never), and the most
/// tabs awake (`None`, no limit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepRule {
    pub after: Option<Duration>,
    pub max_awake: Option<usize>,
}

/// The tabs to put to sleep now, among the awake ones.
pub fn tabs_to_sleep(tabs: &[AwakeTab], rule: SleepRule) -> Vec<TabId> {
    let Some(after) = rule.after else {
        // «Never»: no tab sleeps, whatever the other limits.
        return Vec::new();
    };
    let wait = |tab: &AwakeTab| match tab.place {
        Where::ThisSpace => after,
        Where::OtherSpace => after.min(OTHER_SPACE_WAIT),
        Where::Favorite => after.min(FAVORITE_WAIT),
    };
    let mut sleepy: Vec<TabId> = tabs
        .iter()
        .filter(|tab| !tab.kept() && tab.idle >= wait(tab))
        .map(|tab| tab.id)
        .collect();
    if let Some(max) = rule.max_awake {
        let mut awake: Vec<&AwakeTab> = tabs.iter().filter(|tab| !sleepy.contains(&tab.id)).collect();
        // The least recently used first.
        awake.sort_by_key(|tab| std::cmp::Reverse(tab.idle));
        let mut over = awake.len().saturating_sub(max);
        for tab in awake {
            if over == 0 {
                break;
            }
            if !tab.kept() && tab.idle >= OVER_LIMIT_WAIT {
                sleepy.push(tab.id);
                over -= 1;
            }
        }
    }
    sleepy
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);
    const RULE: SleepRule = SleepRule {
        after: Some(Duration::from_secs(15 * 60)),
        max_awake: Some(MAX_AWAKE),
    };

    fn tab(id: TabId, idle_minutes: u64, place: Where) -> AwakeTab {
        AwakeTab {
            id,
            idle: MINUTE * idle_minutes as u32,
            shown: false,
            media: MediaState::default(),
            place,
            busy: false,
        }
    }

    #[test]
    fn a_tab_claude_works_on_stays_awake() {
        let mut busy = tab(1, 30, Where::OtherSpace);
        busy.busy = true;
        let tabs = [busy, tab(2, 30, Where::OtherSpace)];
        assert_eq!(tabs_to_sleep(&tabs, RULE), [2]);
        // Over the limit too.
        let rule = SleepRule { after: RULE.after, max_awake: Some(0) };
        assert_eq!(tabs_to_sleep(&[busy], rule), Vec::<TabId>::new());
    }

    #[test]
    fn a_tab_sleeps_after_the_chosen_wait() {
        let tabs = [tab(1, 16, Where::ThisSpace), tab(2, 10, Where::ThisSpace)];
        assert_eq!(tabs_to_sleep(&tabs, RULE), [1]);
    }

    #[test]
    fn favorites_and_other_spaces_sleep_sooner() {
        let tabs = [
            tab(1, 6, Where::Favorite),
            tab(2, 4, Where::Favorite),
            tab(3, 3, Where::OtherSpace),
            tab(4, 1, Where::OtherSpace),
        ];
        assert_eq!(tabs_to_sleep(&tabs, RULE), [1, 3]);
    }

    #[test]
    fn a_shorter_chosen_wait_wins_for_everyone() {
        let rule = SleepRule {
            after: Some(MINUTE),
            max_awake: None,
        };
        assert_eq!(tabs_to_sleep(&[tab(1, 1, Where::Favorite)], rule), [1]);
    }

    #[test]
    fn over_the_limit_the_least_recently_used_sleep() {
        let tabs: Vec<AwakeTab> = (1..=6).map(|id| tab(id, id, Where::ThisSpace)).collect();
        let mut sleepy = tabs_to_sleep(&tabs, RULE);
        sleepy.sort_unstable();
        assert_eq!(sleepy, [5, 6]);
    }

    #[test]
    fn tabs_just_left_are_spared_over_the_limit() {
        let mut tabs: Vec<AwakeTab> = (1..=6).map(|id| tab(id, 0, Where::ThisSpace)).collect();
        tabs[5].idle = Duration::from_secs(10);
        assert!(tabs_to_sleep(&tabs, RULE).is_empty());
    }

    #[test]
    fn shown_and_playing_tabs_never_sleep() {
        let mut shown = tab(1, 60, Where::ThisSpace);
        shown.shown = true;
        let mut music = tab(2, 60, Where::OtherSpace);
        music.media.audible = true;
        let mut pip = tab(3, 60, Where::Favorite);
        pip.media.pip = true;
        let rule = SleepRule {
            after: Some(MINUTE),
            max_awake: Some(1),
        };
        assert!(tabs_to_sleep(&[shown, music, pip], rule).is_empty());
    }

    #[test]
    fn kept_tabs_count_toward_the_limit() {
        let mut shown = tab(1, 0, Where::ThisSpace);
        shown.shown = true;
        let tabs = [shown, tab(2, 1, Where::ThisSpace), tab(3, 2, Where::ThisSpace)];
        let rule = SleepRule {
            after: Some(Duration::from_secs(15 * 60)),
            max_awake: Some(2),
        };
        assert_eq!(tabs_to_sleep(&tabs, rule), [3]);
    }

    #[test]
    fn never_means_never() {
        let tabs: Vec<AwakeTab> = (1..=9).map(|id| tab(id, 99, Where::Favorite)).collect();
        let rule = SleepRule {
            after: None,
            max_awake: Some(1),
        };
        assert!(tabs_to_sleep(&tabs, rule).is_empty());
    }
}
