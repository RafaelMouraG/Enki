//! The water clock behind the interface.
//!
//! The window is a tank: the water level is the time left. A focus session
//! drains it, a break refills it, pausing freezes it. The scene is drawn with
//! wgpu by its own thread, under GPUI's view on macOS (see `native.rs`) and as
//! an image elsewhere, so it keeps moving while the interface is idle.
//!
//! - [`sim`] moves everything (no GPU, tested on its own)
//! - [`gpu`] draws a frame from it
//! - [`stage`] runs both on a thread and shows the result
//! - [`look`] picks the colors
//! - [`glyphs`] turns the clock font into distance fields
//! - [`beads`] lays out the day's sessions on the tank's floor

pub mod beads;
pub mod glyphs;
pub mod gpu;
mod look;
pub mod sim;
pub mod stage;
mod wave;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

pub use beads::{BeadsBox, Day};
pub use glyphs::CAP_HEIGHT;
pub use look::{water_tones, Look};
pub use stage::{Output, Stage, Wall};

/// Cleared when a scene couldn't be drawn on this machine.
static USABLE: AtomicBool = AtomicBool::new(true);

pub fn usable() -> bool {
    USABLE.load(Ordering::Relaxed)
}

pub fn give_up() {
    USABLE.store(false, Ordering::Relaxed);
}

/// Whether the scene gets its own layer under GPUI's view, or is painted by
/// GPUI as an image.
pub fn has_own_layer() -> bool {
    cfg!(target_os = "macos")
        && !(cfg!(debug_assertions) && std::env::var_os("ENKI_DEBUG_SCENE_IMAGES").is_some())
}

/// The top of the scale on the side of the tank, and where it is in the window.
pub const GAUGE_MINUTES: f32 = 90.0;
pub const GAUGE_TOP: f32 = 92.0;

/// Where the water can be: `top` is the 90 minute mark, `bottom` is empty. A
/// little is always left, over the beads on the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tank {
    pub top: f32,
    pub bottom: f32,
}

impl Tank {
    pub fn for_height(height: f32) -> Self {
        Self {
            top: GAUGE_TOP,
            bottom: (height - 58.0).max(140.0),
        }
    }

    /// Square-root scale: short sessions still get a proper amount of water,
    /// and the last minutes visibly speed up.
    pub fn y_for(&self, minutes: f32) -> f32 {
        let fill = (minutes.max(0.0) / GAUGE_MINUTES).sqrt().min(1.0);
        self.bottom - (self.bottom - self.top) * fill
    }

    pub fn minutes_at(&self, y: f32) -> f32 {
        let fill = ((self.bottom - y) / (self.bottom - self.top)).clamp(0.0, 1.0);
        fill * fill * GAUGE_MINUTES
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockState {
    #[default]
    Idle,
    Running,
    Paused,
}

/// What the timer is doing. Running clocks carry the instant they run out, so
/// the scene can keep time between updates from the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    pub rest: bool,
    pub state: ClockState,
    pub remaining: Duration,
    pub ends_at: Option<Instant>,
    pub total: Duration,
    /// Length of a focus session: what a break fills the tank back up to.
    pub focus_total: Duration,
}

/// Width of a clock reading, as a multiple of its digits' height.
pub fn clock_width(text: &str) -> f32 {
    text.chars().map(advance).sum::<f32>() / CAP_HEIGHT
}

/// Room for a character of the clock, in ems.
pub fn advance(ch: char) -> f32 {
    if ch == ':' {
        glyphs::COLON_ADVANCE
    } else {
        glyphs::DIGIT_ADVANCE
    }
}

impl Clock {
    pub fn remaining(&self, now: Instant) -> Duration {
        match self.ends_at {
            Some(end) => end.saturating_duration_since(now),
            None => self.remaining,
        }
    }

    pub fn text(&self, now: Instant) -> String {
        sim::clock_text(self.remaining(now))
    }

    /// How much water should be in the tank, in minutes of focus.
    pub fn minutes_of_water(&self, now: Instant) -> f32 {
        let left = self.remaining(now).as_secs_f32() / 60.0;
        if !self.rest {
            return left;
        }
        let total = self.total.as_secs_f32() / 60.0;
        let refilled = 1.0 - (left / total.max(1e-3)).clamp(0.0, 1.0);
        refilled * self.focus_total.as_secs_f32() / 60.0
    }
}

/// Where the interface wants the digits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigitsBox {
    pub center_x: f32,
    pub center_y: f32,
    pub cap_height: f32,
    /// Follow the layout exactly (the window is being resized) instead of
    /// gliding to the new place.
    pub live: bool,
}

/// The scale at the side of the tank, and the float that marks the level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaugeBox {
    pub x: f32,
    /// Grown while the pointer can grab it.
    pub grabbed: bool,
    /// The pointer is dragging the level.
    pub held: bool,
}

/// A corner of the scene next to the left wall that's as calm as behind other
/// pages, for names to stand in front of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lull {
    /// Calm all the way up to the first and not at all from the second.
    pub near: f32,
    pub far: f32,
    /// Below this it wears off.
    pub bottom: f32,
}

/// Everything the interface tells the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneInput {
    /// Logical size; `scale` converts to device pixels.
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub now: Instant,
    pub look: Look,
    pub clock: Clock,
    pub digits: Option<DigitsBox>,
    pub gauge: Option<GaugeBox>,
    pub beads: Option<BeadsBox>,
    /// 1 turns the scene into a soft backdrop for other pages.
    pub calm: f32,
    pub lull: Option<Lull>,
    pub reduce_motion: bool,
    /// Whether the window is the one being used.
    pub active: bool,
    pub quality: Quality,
    /// Overrides the tank's extent, for the mini window.
    pub tank: Option<Tank>,
}

impl SceneInput {
    pub fn tank(&self) -> Tank {
        self.tank.unwrap_or_else(|| Tank::for_height(self.height))
    }
}

impl Default for SceneInput {
    fn default() -> Self {
        Self {
            width: 1080.0,
            height: 720.0,
            scale: 1.0,
            now: Instant::now(),
            look: Look::default(),
            clock: Clock::default(),
            digits: None,
            gauge: None,
            beads: None,
            calm: 0.0,
            lull: None,
            reduce_motion: false,
            active: true,
            quality: Quality::High,
            tank: None,
        }
    }
}

/// How much GPU time the scene may take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    #[default]
    High,
    Balanced,
    Saver,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Balanced, Quality::Saver];

    pub fn label(self) -> &'static str {
        match self {
            Quality::High => "Alta",
            Quality::Balanced => "Equilibrada",
            Quality::Saver => "Econômica",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneEvent {
    Pointer { x: f32, y: f32 },
    PointerLeft,
    /// The user clicked somewhere on the scene.
    Press { x: f32, y: f32 },
    /// Something small went up or down next to the wall.
    Dip { x: f32, from: f32, to: f32 },
    /// The window was moved sideways by this much.
    Slosh { dx: f32 },
    /// A phase ran to its end.
    Finished,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_round_trips() {
        let tank = Tank::for_height(720.0);
        for minutes in [1.0, 5.0, 25.0, 50.0, 90.0] {
            let back = tank.minutes_at(tank.y_for(minutes));
            assert!((back - minutes).abs() < 0.01, "{minutes} -> {back}");
        }
        assert_eq!(tank.y_for(0.0), tank.bottom);
        assert_eq!(tank.y_for(500.0), tank.top, "never above the 90 mark");
        assert!(tank.y_for(25.0) < 720.0 * 0.6 && tank.y_for(25.0) > 720.0 * 0.4);
    }

    #[test]
    fn breaks_refill_to_the_next_focus() {
        let now = Instant::now();
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let clock = Clock {
            rest: true,
            state: ClockState::Paused,
            remaining: minutes(5),
            ends_at: None,
            total: minutes(5),
            focus_total: minutes(25),
        };
        assert_eq!(clock.minutes_of_water(now), 0.0);
        let done = Clock {
            remaining: Duration::ZERO,
            ..clock
        };
        assert!((done.minutes_of_water(now) - 25.0).abs() < 0.01);
    }
}
