//! What a symbol in a bar is called. It comes out of the bar like a drop while the
//! pointer rests on the symbol, and glides along to the next one.

use std::time::Instant;

use gpui::{
    canvas, point, prelude::*, px, size, App, Bounds, ContentMask, FontWeight, Hsla, Pixels, Point,
    ShapedLine, SharedString, Window,
};

use crate::{
    motion::Spring,
    scene::glass::Cut,
    theme::{tabular_font, with_alpha, Theme},
    ui::{
        glass::{self, Shape},
        lerp, shaped,
    },
};

/// How long the pointer rests on a symbol before it says its name.
const DELAY: f32 = 0.28;
const TALL: f32 = 32.;
const RADIUS: f32 = 10.;
const TEXT: f32 = 13.5;
const PAD: f32 = 14.;
/// Between the name and what comes after it.
const GAP: f32 = 8.;

/// Where it comes out of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right,
    Below,
}

/// A name, and something worth knowing about it.
pub struct Words {
    name: ShapedLine,
    about: Option<ShapedLine>,
}

impl Words {
    pub fn new(
        name: impl Into<SharedString>,
        about: Option<SharedString>,
        ink: f32,
        theme: &Theme,
        window: &mut Window,
    ) -> Self {
        let ink = |color: Hsla| with_alpha(color, color.a * ink);
        let (name_ink, about_ink) = (ink(theme.text), ink(theme.text_muted));
        let mut font = window.text_style().font();
        font.weight = FontWeight::MEDIUM;
        Self {
            name: shaped(name, TEXT, font, name_ink, window),
            about: about.map(|about| shaped(about, TEXT, tabular_font(), about_ink, window)),
        }
    }

    /// How wide the drop is around them.
    pub fn width(&self) -> f32 {
        let about = self.about.as_ref().map_or(0., |about| f32::from(about.width) + GAP);
        f32::from(self.name.width) + about + 2. * PAD
    }
}

pub struct Name {
    /// The symbol it belongs to.
    pub item: usize,
    /// 0 inside of the bar, 1 next to it.
    out: Spring,
    /// Where its middle is along the bar.
    along: Spring,
    width: Spring,
}

impl Default for Name {
    fn default() -> Self {
        Self {
            item: 0,
            out: Spring::new(0., 2.7, 0.8),
            along: Spring::new(0., 3.6, 0.86),
            width: Spring::new(0., 3.6, 0.9),
        }
    }
}

impl Name {
    /// Moves along; true while it's on its way or about to come out. `over` is the
    /// symbol under the pointer and since when, `middle` where a symbol is along the
    /// bar and `wide` how wide its name.
    pub fn step(
        &mut self,
        over: Option<(usize, Instant)>,
        now: Instant,
        dt: f32,
        instant: bool,
        middle: impl Fn(usize) -> f32,
        wide: impl Fn(usize) -> f32,
    ) -> bool {
        let mut waiting = false;
        let mut out = false;
        if let Some((item, since)) = over {
            // Once one is out the others don't make anyone wait.
            let ready = self.out.value > 0.2 || instant;
            out = ready || now.saturating_duration_since(since).as_secs_f32() > DELAY;
            waiting = !out;
            if out {
                self.item = item;
            }
        }
        if self.out.value < 0.02 {
            self.along.jump(middle(self.item));
            self.width.jump(wide(self.item));
        }
        self.along.target = middle(self.item);
        self.width.target = wide(self.item);
        self.out.target = f32::from(u8::from(out));

        let mut moving = waiting;
        for (spring, close) in [
            (&mut self.out, 0.004),
            (&mut self.along, 0.1),
            (&mut self.width, 0.1),
        ] {
            if instant || spring.settled(close) {
                spring.jump(spring.target);
            } else {
                spring.step(dt);
                moving = true;
            }
        }
        // A longer name fits in it from the start, just with less after it.
        self.width.value = self.width.value.max(self.width.target - PAD / 2.);
        moving
    }

    pub fn shows(&self) -> bool {
        self.out.value > 0.02
    }

    /// How much of the words can be seen: they come once there's room for them.
    pub fn ink(&self) -> f32 {
        ((self.out.value - 0.55) / 0.35).clamp(0., 1.)
    }

    /// Goes in front of everything, across something with its origin where `edge` and
    /// the places along the bar are measured from. `edge` is how far the side of the
    /// bar is from there.
    pub fn render(&self, side: Side, edge: f32, words: Words, theme: &Theme) -> impl IntoElement {
        let (out, along, width) = (self.out.value, self.along.value, self.width.value);
        let (ink, theme) = (self.ink(), theme.clone());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let at = shape(side, edge, out, along, width).moved(bounds.origin);
                let alpha = (out * 4.).clamp(0., 1.);
                glass::paint_over(&at, Cut::Menu, alpha, &theme, window);
                if ink > 0. {
                    words.paint(at.bounds, window, cx);
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Words {
    fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let line = px(18.);
        let at = bounds.origin + point(px(PAD), (bounds.size.height - line) / 2.);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let _ = self.name.paint(at, line, window, cx);
            if let Some(about) = self.about {
                let at = at + point(self.name.width + px(GAP), px(0.));
                let _ = about.paint(at, line, window, cx);
            }
        });
    }
}

/// A bulge of the bar at first, then a tile on its own next to it.
fn shape(side: Side, edge: f32, out: f32, along: f32, width: f32) -> Shape {
    let grown = out.max(0.);
    let tall = lerp(18., TALL, grown.min(1.));
    let wide = lerp(18., width, (grown * grown).min(1.05)).max(tall);
    // What it comes out of is inside of the bar.
    let away = |from: f32| edge + lerp(-22., from, grown);
    let (at, root): (Point<Pixels>, Point<Pixels>) = match side {
        Side::Right => (
            point(px(away(10.)), px(along - tall / 2.)),
            point(px(edge - 26.), px(along - 13.)),
        ),
        Side::Below => (
            point(px(along - wide / 2.), px(away(8.))),
            point(px(along - 13.), px(edge - 26.)),
        ),
    };
    let room = match side {
        Side::Right => size(px(24.), px(26.)),
        Side::Below => size(px(26.), px(24.)),
    };
    let bounds = Bounds::new(at, size(px(wide), px(tall)));
    Shape {
        // It lets go when it's out.
        other: (out < 0.98).then_some((Bounds::new(root, room), px(12.))),
        join: lerp(26., 12., grown.min(1.)),
        ..Shape::new(bounds, px(lerp(9., RADIUS, grown.min(1.))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn it_waits_comes_out_and_glides_to_the_next_one() {
        let mut name = Name::default();
        let start = Instant::now();
        let (middle, wide) = (|item: usize| 40. * item as f32, |item: usize| 60. * item as f32);
        let at = |ms: u64| start + Duration::from_millis(ms);
        let step = |name: &mut Name, over: Option<usize>, ms: u64| {
            name.step(over.map(|item| (item, start)), at(ms), 1. / 60., false, middle, wide)
        };
        assert!(step(&mut name, Some(1), 100), "about to come out");
        assert!(!name.shows());
        for frame in 0..60 {
            step(&mut name, Some(1), 300 + 16 * frame);
        }
        assert!(name.shows() && name.ink() > 0.9);
        assert_eq!((name.item, name.along.value.round()), (1, 40.));

        step(&mut name, Some(3), 1300);
        assert_eq!(name.item, 3, "no need to wait once it's out");
        assert!(name.along.value > 40. && name.along.value < 120.);
        assert!(name.width.value >= 180. - PAD / 2. && name.width.value < 180., "it fits at once");

        for frame in 0..90 {
            step(&mut name, None, 1400 + 16 * frame);
        }
        assert!(!name.shows());
    }

    #[test]
    fn it_starts_inside_of_the_bar_and_ends_next_to_it() {
        for side in [Side::Right, Side::Below] {
            let far = |shape: &Shape| match side {
                Side::Right => (shape.bounds.left(), shape.bounds.right()),
                Side::Below => (shape.bounds.top(), shape.bounds.bottom()),
            };
            let hidden = shape(side, 50., 0., 100., 90.);
            assert!(far(&hidden).1 < px(50.) && hidden.other.is_some());
            let out = shape(side, 50., 1., 100., 90.);
            assert!(far(&out).0 > px(50.) && out.other.is_none());
            assert_eq!(out.bounds.size, size(px(90.), px(TALL)));
        }
    }
}
