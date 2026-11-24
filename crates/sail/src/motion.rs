//! How Sail's own interface moves: springs, as on Apple's systems, which
//! can change target halfway and carry on from where they are, and short
//! entrances for what appears.

use std::time::{Duration, Instant};

use gpui::{Animation, SpringConfig, SpringState, Window, ease_out_quint};

/// Smooth and without a bounce, in about a third of a second: the sidebar
/// and the panels that slide.
pub const SMOOTH: SpringConfig = SpringConfig::new(300., 34., 1.);

/// Quick, with a hint of a bounce: a dot that grows, a button that lights.
pub const LIVELY: SpringConfig = SpringConfig::new(420., 26., 1.);

/// How long something takes to appear: a tab, a space, a bar.
pub fn entrance() -> Animation {
    Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint())
}

/// A quicker entrance, for what answers a key: the command bar.
pub fn quick_entrance() -> Animation {
    Animation::new(Duration::from_millis(170)).with_easing(ease_out_quint())
}

/// A value that follows its target on a spring, one frame at a time.
pub struct Motion {
    state: SpringState,
    /// When the last frame was drawn, while moving.
    last: Option<Instant>,
}

impl Motion {
    pub fn at(value: f32) -> Self {
        Self {
            state: SpringState { position: value, velocity: 0. },
            last: None,
        }
    }

    /// Moves toward `target` for the time since the last frame, and asks
    /// for the next frame while it is still moving.
    pub fn follow(&mut self, target: f32, config: SpringConfig, window: &Window) -> f32 {
        if self.last.is_none() && self.state.position == target && self.state.velocity == 0. {
            return target;
        }
        let now = Instant::now();
        // After a pause (the first frame of a move, a busy moment) the step
        // stays short, so nothing jumps.
        let step = self
            .last
            .map(|last| now.duration_since(last).as_secs_f32())
            .unwrap_or(1. / 120.)
            .min(1. / 30.);
        self.state = config.step(self.state, target, step);
        if config.is_settled(self.state, target, 0.002) {
            self.state = SpringState { position: target, velocity: 0. };
            self.last = None;
        } else {
            self.last = Some(now);
            window.request_animation_frame();
        }
        self.state.position
    }
}
