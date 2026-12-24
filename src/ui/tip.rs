//! The readout of a chart: it glides from mark to mark instead of blinking.

use gpui::{deferred, div, prelude::*, px, AnyElement, Div, FontWeight, SharedString};

use crate::{
    motion::Spring,
    theme::{radius, tabular_font, Theme},
};

/// Room for the widest text; the pill itself is centered in it.
const SLOT: f32 = 260.;
/// Half of a typical pill, to keep it inside the chart.
const HALF: f32 = 92.;

pub struct Tip {
    x: Spring,
    /// Where the bottom of the pill is.
    y: Spring,
    alpha: Spring,
    value: SharedString,
    detail: SharedString,
}

impl Default for Tip {
    fn default() -> Self {
        Self {
            x: Spring::new(0., 3.6, 0.86),
            y: Spring::new(0., 3.6, 0.86),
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
        at: (f32, f32),
        value: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) {
        self.show_from((0., 5.), at, value, detail);
    }

    /// Comes in from this far away when it wasn't showing.
    pub fn show_from(
        &mut self,
        (dx, dy): (f32, f32),
        (x, y): (f32, f32),
        value: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) {
        if self.alpha.value < 0.05 {
            self.x.jump(x + dx);
            self.y.jump(y + dy);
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
        let springs = [&mut self.x, &mut self.y, &mut self.alpha];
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

    fn pill(&self, theme: &Theme) -> Div {
        div()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .rounded(radius::MD)
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border_strong)
            .shadow(theme.popover_shadow())
            .whitespace_nowrap()
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(self.value.clone()),
            )
            .when(!self.detail.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .font(tabular_font())
                        .text_color(theme.text_muted)
                        .child(self.detail.clone()),
                )
            })
    }

    /// Above the point it's about. Goes inside a `relative` chart that is `width`
    /// wide.
    pub fn render(&self, width: f32, theme: &Theme) -> Option<AnyElement> {
        let alpha = self.alpha.value.clamp(0., 1.);
        if alpha < 0.02 {
            return None;
        }
        let x = self
            .x
            .value
            .clamp(HALF.min(width / 2.), (width - HALF).max(width / 2.));
        // Hung from its bottom edge, over anything that would clip it.
        let slot = div()
            .absolute()
            .left(px(x - SLOT / 2.))
            .top(px(self.y.value - 60.))
            .w(px(SLOT))
            .h(px(60.))
            .flex()
            .items_end()
            .justify_center()
            .opacity(alpha)
            .child(self.pill(theme));
        Some(deferred(slot).into_any_element())
    }

    /// To the right of the point it's about.
    pub fn render_beside(&self, theme: &Theme) -> Option<AnyElement> {
        let alpha = self.alpha.value.clamp(0., 1.);
        let slot = div()
            .absolute()
            .left(px(self.x.value))
            .top(px(self.y.value - 20.))
            .h(px(40.))
            .flex()
            .items_center()
            .opacity(alpha)
            .child(self.pill(theme).rounded_full().px(px(12.)));
        (alpha >= 0.02).then(|| deferred(slot).into_any_element())
    }
}
