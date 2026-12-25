//! The readout of a chart: it glides from mark to mark instead of blinking.

use gpui::{
    canvas, deferred, point, prelude::*, px, size, AnyElement, Bounds, ContentMask, Font,
    FontWeight, Hsla, SharedString, Window,
};

use crate::{
    motion::Spring,
    scene::glass::Cut,
    theme::{radius, with_alpha, Theme},
    ui::{
        glass::{self, Shape},
        shaped,
    },
};

const TALL: f32 = 32.;
const PAD: f32 = 12.;
/// Between a value and what it's about.
const GAP: f32 = 8.;
const VALUE: f32 = 13.5;
const DETAIL: f32 = 12.;

pub struct Tip {
    x: Spring,
    /// Where the bottom of the tile is.
    y: Spring,
    width: Spring,
    alpha: Spring,
    value: SharedString,
    detail: SharedString,
}

impl Default for Tip {
    fn default() -> Self {
        Self {
            x: Spring::new(0., 3.6, 0.86),
            y: Spring::new(0., 3.6, 0.86),
            width: Spring::new(0., 3.6, 0.9),
            alpha: Spring::new(0., 3.4, 1.),
            value: SharedString::default(),
            detail: SharedString::default(),
        }
    }
}

impl Tip {
    /// Points at `(x, y)`, relative to the chart.
    pub fn show(
        &mut self,
        (x, y): (f32, f32),
        value: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) {
        if self.alpha.value < 0.05 {
            self.x.jump(x);
            self.y.jump(y + 5.);
            // Whatever the words take.
            self.width.jump(0.);
        }
        self.x.target = x;
        self.y.target = y;
        self.alpha.target = 1.;
        self.value = value.into();
        self.detail = detail.into();
    }

    pub fn hide(&mut self) {
        self.alpha.target = 0.;
    }

    /// Returns whether it's still moving.
    pub fn step(&mut self, dt: f32, instant: bool) -> bool {
        let springs = [&mut self.x, &mut self.y, &mut self.width, &mut self.alpha];
        if instant {
            for spring in springs {
                spring.jump(spring.target);
            }
            return false;
        }
        let mut moving = false;
        for spring in springs {
            spring.step(dt);
            moving |= !spring.settled(0.01);
        }
        moving
    }

    /// Makes room for words this wide.
    fn fit(&mut self, words: f32, instant: bool) {
        self.width.target = words + 2. * PAD;
        if instant || self.width.value <= 0. {
            self.width.jump(self.width.target);
        }
        // Longer ones fit in it from the start, just with less around them.
        self.width.value = self.width.value.max(words + PAD);
    }

    /// Goes inside a `relative` chart that is `room` wide.
    pub fn render(&mut self, room: f32, theme: &Theme, window: &mut Window) -> Option<AnyElement> {
        let alpha = self.alpha.value.clamp(0., 1.);
        if alpha < 0.02 {
            return None;
        }
        let ink = |color: Hsla| with_alpha(color, color.a * alpha);
        let font = window.text_style().font();
        let bold = Font {
            weight: FontWeight::SEMIBOLD,
            ..font.clone()
        };
        let value = shaped(self.value.clone(), VALUE, bold, ink(theme.text), window);
        let detail = shaped(self.detail.clone(), DETAIL, font, ink(theme.text_muted), window);
        let words = value.width + px(GAP) + detail.width;
        self.fit(words.into(), theme.reduce_motion);
        if !self.width.settled(0.01) {
            window.request_animation_frame();
        }

        let shape = tile([self.x, self.y, self.width].map(|spring| spring.value), room);
        let theme = theme.clone();
        let drawn = canvas(
            |_, _, _| {},
            move |chart, _, window, cx| {
                let shape = shape.moved(chart.origin);
                glass::paint_over(&shape, Cut::Menu, alpha, &theme, window);
                let bounds = shape.bounds;
                let line = px(18.);
                let at = bounds.center() - point(words / 2., line / 2.);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let _ = value.paint(at, line, window, cx);
                    let at = at + point(value.width + px(GAP), px(0.));
                    let _ = detail.paint(at, line, window, cx);
                });
            },
        );
        // Over anything that would clip it.
        Some(deferred(drawn.absolute().inset_0()).into_any_element())
    }
}

/// Above the mark it points at, and inside the chart as far as it fits.
fn tile([x, y, width]: [f32; 3], room: f32) -> Shape {
    let (half, middle) = (width / 2., room / 2.);
    let x = x.clamp(half.min(middle), (room - half).max(middle));
    let corner = point(px(x - half), px(y - TALL));
    Shape::new(Bounds::new(corner, size(px(width), px(TALL))), radius::of(TALL))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_appears_as_wide_as_its_words_and_then_glides() {
        let mut tip = Tip::default();
        tip.show((40., 100.), "2 h", "ter");
        tip.fit(120., false);
        assert!(tip.width.settled(0.01) && tip.width.value == 120. + 2. * PAD);
        while tip.step(1. / 60., false) {}
        tip.show((90., 80.), "2 h 30 min", "qua");
        tip.fit(200., false);
        assert!(tip.step(1. / 60., false));
        let width = tip.width.value;
        assert!(width > 200. + PAD && width < 200. + 2. * PAD, "{width}");
        tip.fit(100., false);
        tip.step(1. / 60., false);
        assert!(tip.width.value > 200., "it takes its time to shrink");
        // At once, with less motion.
        tip.fit(60., true);
        assert_eq!(tip.width.value, 60. + 2. * PAD);
    }

    #[test]
    fn it_stays_inside_the_chart_if_it_fits() {
        let at = |x: f32, width: f32, room: f32| {
            let bounds = tile([x, 50., width], room).bounds;
            (f32::from(bounds.left()), f32::from(bounds.right()))
        };
        assert_eq!(at(300., 200., 600.), (200., 400.));
        assert_eq!(at(10., 200., 600.), (0., 200.));
        assert_eq!(at(595., 200., 600.), (400., 600.));
        // Too small for it: over its middle.
        assert_eq!(at(10., 200., 100.), (-50., 150.));
    }
}
