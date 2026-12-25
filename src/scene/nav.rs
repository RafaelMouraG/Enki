//! The bar that goes from page to page: a strip of glass with a symbol for each page,
//! and a lens that slides to the current one. At rest the lens is a tile lit from
//! inside, with the same corners as the bar. On its way it clears up and bends the
//! symbols it passes, and the one it lands on lights up and shows off.

use super::ClockState;
use crate::motion::Spring;

pub const ITEMS: usize = 5;
pub const WIDTH: f32 = 56.0;
/// From one symbol to the next.
pub const STEP: f32 = 50.0;
pub const HEIGHT: f32 = STEP * ITEMS as f32 + 2.0 * EDGE;
pub const RADIUS: f32 = 18.0;
/// Left free at both ends.
const EDGE: f32 = 3.0;
/// Half of the lens at rest, and how much bigger it is on its way.
const HALF: f32 = 22.5;
const SWELL: (f32, f32) = (9.5, 5.0);
/// Of the lens at rest: its corners are as far from the bar's as its sides are.
pub const LENS_RADIUS: f32 = RADIUS - (WIDTH / 2.0 - HALF);
/// How long a symbol shows off.
const MOTION: f32 = 0.75;
const LEADING: f32 = 2.9;
const TRAILING: f32 = 2.05;
/// The lens clears up in no time and takes a little longer to settle.
const CLEARS: f32 = 7.0;
const CLOUDS: f32 = 3.0;

/// What the interface says about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavBox {
    pub center_x: f32,
    pub center_y: f32,
    pub current: usize,
    pub hovered: Option<usize>,
}

pub struct Nav {
    /// Left and top of the bar.
    pub at: (f32, f32),
    /// Top and bottom of the lens, from the top of the bar.
    edges: [Spring; 2],
    /// 1 while the lens is clear glass, on its way.
    pub clear: Spring,
    pub lit: [Spring; ITEMS],
    pub hover: [Spring; ITEMS],
    /// How far each symbol is in its show, 0..=1.
    pub motion: [f32; ITEMS],
    /// How much of the session is left.
    pub left: Spring,
    pub presence: Spring,
    current: Option<usize>,
    landed: bool,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            at: (0.0, 0.0),
            edges: [Spring::new(0.0, LEADING, 0.84); 2],
            clear: Spring::new(0.0, CLOUDS, 1.0),
            lit: [Spring::new(0.0, 2.6, 1.0); ITEMS],
            hover: [Spring::new(0.0, 3.4, 1.0); ITEMS],
            motion: [1.0; ITEMS],
            left: Spring::new(0.6, 1.2, 1.0),
            presence: Spring::new(0.0, 2.0, 1.0),
            current: None,
            landed: true,
        }
    }
}

impl Nav {
    fn middle(item: usize) -> f32 {
        EDGE + STEP * (item as f32 + 0.5)
    }

    pub fn step(&mut self, nav: Option<NavBox>, clock: (ClockState, f32), dt: f32, instant: bool) {
        self.presence.target = f32::from(u8::from(nav.is_some()));
        if let Some(nav) = nav {
            self.at = (nav.center_x - WIDTH / 2.0, nav.center_y - HEIGHT / 2.0);
            let current = nav.current.min(ITEMS - 1);
            let goal = [-HALF, HALF].map(|side| Self::middle(current) + side);
            if self.current != Some(current) {
                match self.current {
                    Some(before) if !instant => {
                        // The edge in front leads and the other one catches up.
                        let down = current > before;
                        self.edges[0].set_frequency(if down { TRAILING } else { LEADING });
                        self.edges[1].set_frequency(if down { LEADING } else { TRAILING });
                        self.landed = false;
                    }
                    _ => {
                        for (edge, goal) in self.edges.iter_mut().zip(goal) {
                            edge.jump(goal);
                        }
                        self.lit[current].jump(1.0);
                        self.landed = true;
                    }
                }
                self.current = Some(current);
            }
            for (edge, goal) in self.edges.iter_mut().zip(goal) {
                edge.target = goal;
            }
            let away = (self.lens_middle() - Self::middle(current)).abs();
            if !self.landed && away < STEP * 0.12 {
                self.landed = true;
                self.motion[current] = 0.0;
            }
            self.clear.target = f32::from(u8::from(!self.landed));
            self.clear.set_frequency(if self.landed { CLOUDS } else { CLEARS });
            for ix in 0..ITEMS {
                self.lit[ix].target = f32::from(u8::from(self.landed && ix == current));
                self.hover[ix].target = f32::from(u8::from(nav.hovered == Some(ix)));
            }
        }
        let (state, left) = clock;
        self.left.target = if state == ClockState::Idle { 0.62 } else { left };
        for motion in &mut self.motion {
            *motion = (*motion + dt / MOTION).min(1.0);
        }
        for spring in self.springs() {
            if instant {
                spring.jump(spring.target);
            }
            spring.step(dt);
        }
    }

    fn springs(&mut self) -> impl Iterator<Item = &mut Spring> {
        let one = [&mut self.clear, &mut self.left, &mut self.presence];
        self.edges
            .iter_mut()
            .chain(&mut self.lit)
            .chain(&mut self.hover)
            .chain(one)
    }

    fn lens_middle(&self) -> f32 {
        (self.edges[0].value + self.edges[1].value) / 2.0
    }

    /// Center and half size of the lens, in the window.
    pub fn lens(&self) -> [f32; 4] {
        let clear = self.clear.value.clamp(0.0, 1.0);
        let tall = (self.edges[1].value - self.edges[0].value) / 2.0;
        // It gets thinner as it stretches.
        let thin = 1.0 - (0.14 * (tall / HALF - 1.0)).clamp(0.0, 0.2);
        [
            self.at.0 + WIDTH / 2.0,
            self.at.1 + self.lens_middle(),
            (HALF + SWELL.0 * clear) * thin,
            tall.max(8.0) + SWELL.1 * clear,
        ]
    }

    pub fn first(&self) -> [f32; 2] {
        [self.at.0 + WIDTH / 2.0, self.at.1 + Self::middle(0)]
    }

    pub fn settled(&self) -> bool {
        self.edges.iter().all(|edge| edge.settled(0.05))
            && self.clear.settled(0.004)
            && self.presence.settled(0.004)
            // Follows the timer, a hair behind.
            && self.left.settled(0.01)
            && self.lit.iter().chain(&self.hover).all(|s| s.settled(0.004))
            && self.motion.iter().all(|t| *t >= 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOCK: (ClockState, f32) = (ClockState::Idle, 1.0);

    fn at(current: usize) -> Option<NavBox> {
        Some(NavBox {
            center_x: 46.0,
            center_y: 300.0,
            current,
            hovered: None,
        })
    }

    fn middle(item: usize) -> f32 {
        300.0 - HEIGHT / 2.0 + Nav::middle(item)
    }

    #[test]
    fn the_lens_clears_up_on_its_way_and_lights_what_it_lands_on() {
        let mut nav = Nav::default();
        nav.step(at(0), CLOCK, 1.0 / 60.0, false);
        let [x, y, wide, tall] = nav.lens();
        assert_eq!([x, y, wide, tall], [46.0, middle(0), HALF, HALF], "appears in place");
        assert_eq!((nav.lit[0].value, nav.motion[0]), (1.0, 1.0));

        let (mut tallest, mut clearest) = (0.0_f32, 0.0_f32);
        let mut landed = None;
        for frame in 0..180 {
            nav.step(at(3), CLOCK, 1.0 / 60.0, false);
            let [_, y, _, tall] = nav.lens();
            tallest = tallest.max(tall);
            clearest = clearest.max(nav.clear.value);
            if landed.is_none() && nav.motion[3] < 1.0 {
                landed = Some(frame);
                assert!((y - middle(3)).abs() < STEP * 0.2, "shows off where it lands: {y}");
            }
        }
        assert!(tallest > HALF * 1.5, "stretches: {tallest}");
        assert!(clearest > 0.8, "clears up: {clearest}");
        assert!(landed.is_some_and(|frame| (8..40).contains(&frame)), "{landed:?}");
        assert!(nav.settled());
        let [_, y, _, tall] = nav.lens();
        assert!((y - middle(3)).abs() < 0.2 && (tall - HALF).abs() < 0.2);
        assert!(nav.lit[0].value < 0.01 && nav.lit[3].value > 0.99);
    }

    #[test]
    fn it_changes_at_once_with_less_motion() {
        let mut nav = Nav::default();
        nav.step(at(0), CLOCK, 1.0 / 60.0, true);
        nav.step(at(4), CLOCK, 1.0 / 60.0, true);
        assert_eq!(nav.lens()[1], middle(4));
        assert_eq!((nav.lit[4].value, nav.lit[0].value), (1.0, 0.0));
        assert_eq!((nav.clear.value, nav.presence.value), (0.0, 1.0));
        nav.step(None, CLOCK, 1.0 / 60.0, true);
        assert_eq!(nav.presence.value, 0.0);
    }

    #[test]
    fn the_lens_stays_inside_of_the_bar() {
        for item in [0, ITEMS - 1] {
            let ends = [Nav::middle(item) - HALF, Nav::middle(item) + HALF];
            assert!(ends[0] > 0.0 && ends[1] < HEIGHT, "{ends:?}");
        }
    }
}
