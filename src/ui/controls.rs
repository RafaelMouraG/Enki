//! What sets values. Switches and sliders are a groove in the glass, with a lit drop
//! of the accent color that runs along it.

use std::{rc::Rc, time::Instant};

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, AnyElement, App,
    Bounds, BoxShadow, ClickEvent, Corners, CursorStyle, DispatchPhase, ElementId, Entity, Hitbox,
    HitboxBehavior, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    SharedString, Window,
};

use crate::{
    assets::Icon,
    motion::Spring,
    native::{self, Haptic},
    theme::{mix_hsla, tabular_font, with_alpha, Theme},
    ui::{
        components::{icon_button, icon_sized, ClickHandler, Symbol},
        glass,
        pill::Flow,
    },
};

/// Between a groove and its drop.
const INSET: f32 = 3.;
const SWITCH: (f32, f32) = (46., 26.);
/// How far the drop of a switch reaches for the other side while it's held.
const REACH: f32 = 5.;
pub const SLIDER_WIDTH: f32 = 260.;
const SLIDER_HEIGHT: f32 = 26.;
const SLIDER_DROP: f32 = 34.;
const STEPPER: f32 = 34.;

/// What a drop remembers between frames.
struct Droplet {
    flow: Flow,
    /// 1 where it's lit, 0 where it's off.
    lit: Spring,
    /// 1 with the button down on it.
    held: Spring,
    /// The stop the pointer took it to.
    drag: Option<usize>,
    moving: bool,
    last: Instant,
}

impl Droplet {
    fn new() -> Self {
        Self {
            flow: Flow::new(),
            lit: Spring::new(0., 3.2, 1.),
            held: Spring::new(0., 4., 0.7),
            drag: None,
            moving: false,
            last: Instant::now(),
        }
    }

    /// Finds the one that goes with this key, or makes it.
    fn keyed(id: &SharedString, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let key = ElementId::Name(format!("{id}-drop").into());
        window.use_keyed_state(key, cx, |_, _| Self::new())
    }

    /// Moves along to `place`, which depends on how far it's held. True while it's on
    /// its way.
    fn step(
        &mut self,
        stop: usize,
        lit: bool,
        place: impl Fn(f32) -> [f32; 4],
        instant: bool,
    ) -> bool {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if self.moving { dt.min(1. / 30.) } else { 1. / 120. };
        self.last = now;
        self.lit.target = f32::from(u8::from(lit));
        if instant || self.flow.is_new() {
            self.lit.jump(self.lit.target);
            self.held.jump(self.held.target);
        }
        self.moving = false;
        for spring in [&mut self.lit, &mut self.held] {
            spring.step(dt);
            self.moving |= !spring.settled(0.004);
        }
        self.moving |= self.flow.advance(stop, place(self.held.value), now, instant);
        self.moving
    }
}

/// Tells a drop when the button goes down on it and up again. `on_hold` gets where
/// that was, and so does `on_drag` until it's up.
fn hold(
    drop: &Entity<Droplet>,
    hitbox: Hitbox,
    window: &mut Window,
    on_hold: impl Fn(Pixels, &mut App) + 'static,
    on_drag: impl Fn(Pixels, &mut App) + 'static,
) {
    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
    let held = drop.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble
            && event.button == MouseButton::Left
            && hitbox.is_hovered(window)
        {
            held.update(cx, |drop, cx| {
                drop.held.target = 1.;
                cx.notify();
            });
            on_hold(event.position.x, cx);
        }
    });
    let held = drop.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble
            && held.read(cx).held.target > 0.
            && event.pressed_button == Some(MouseButton::Left)
        {
            on_drag(event.position.x, cx);
        }
    });
    let held = drop.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        // Whoever gets the click may end it there.
        if phase == DispatchPhase::Capture && held.read(cx).held.target > 0. {
            held.update(cx, |drop, cx| {
                drop.held.target = 0.;
                drop.drag = None;
                cx.notify();
            });
        }
    });
}

/// A switch.
pub fn toggle(
    id: impl Into<SharedString>,
    on: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let (id, theme) = (id.into(), theme.clone());
    let key = id.clone();
    let (width, height) = SWITCH;
    let drawn = canvas(
        move |bounds, window, cx| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            (Droplet::keyed(&key, window, cx), hitbox)
        },
        move |bounds, (drop, hitbox), window, cx| {
            let round = height - 2. * INSET;
            let place = |held: f32| {
                let reach = REACH * held;
                let (left, right) = if on {
                    (width - INSET - round - reach, width - INSET)
                } else {
                    (INSET, INSET + round + reach)
                };
                [left, INSET, right, height - INSET]
            };
            let (at, lit) = drop.update(cx, |drop, _| {
                if drop.step(usize::from(on), on, place, theme.reduce_motion) {
                    window.request_animation_frame();
                }
                (drop.flow.at(), drop.lit.value)
            });
            paint_groove(bounds, lit, &theme, window);
            paint_drop(within(bounds, at), lit, &theme, window);
            hold(&drop, hitbox, window, |_, _| {}, |_, _| {});
        },
    );
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, _| {
            native::haptic(Haptic::LevelChange)
        })
        .on_click(on_click)
        .child(drawn.absolute().inset_0())
        .into_any_element()
}

/// A groove with a dot for each stop. The drop goes from stop to stop, with a
/// trackpad tick at each one.
pub fn slider(
    id: impl Into<SharedString>,
    stops: usize,
    value: usize,
    width: f32,
    theme: &Theme,
    on_change: impl Fn(usize, &mut App) + 'static,
) -> AnyElement {
    let (id, theme) = (id.into(), theme.clone());
    let width = width.max(SLIDER_DROP + 24.);
    let last = stops.max(2) - 1;
    let value = value.min(last);
    let first = INSET + SLIDER_DROP / 2.;
    let span = width - 2. * first;
    let middle = move |stop: usize| first + span * stop as f32 / last as f32;

    let drawn = canvas(
        move |bounds, window, cx| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            (Droplet::keyed(&id, window, cx), hitbox)
        },
        move |bounds, (drop, hitbox), window, cx| {
            let place = |held: f32| {
                let (half, out) = (SLIDER_DROP / 2. + 2. * held, INSET - held);
                [middle(value) - half, out, middle(value) + half, SLIDER_HEIGHT - out]
            };
            let at = drop.update(cx, |drop, _| {
                if drop.step(value, true, place, theme.reduce_motion) {
                    window.request_animation_frame();
                }
                drop.flow.at()
            });
            paint_groove(bounds, 0., &theme, window);
            let [left, _, right, _] = at;
            let before = [INSET, INSET, right.max(INSET), SLIDER_HEIGHT - INSET];
            let (faint, strong) = if theme.is_dark { (0.10, 0.62) } else { (0.14, 0.5) };
            let shine = linear_gradient(
                90.,
                linear_color_stop(with_alpha(theme.accent, faint), 0.),
                linear_color_stop(with_alpha(theme.accent, strong), 1.),
            );
            let round = px(SLIDER_HEIGHT / 2. - INSET);
            glass::paint_fill(within(bounds, before), round, shine, window);
            for stop in 0..=last {
                let x = middle(stop);
                // The ones under the drop would shine through its edge.
                if x > left - 3. && x < right + 3. {
                    continue;
                }
                let ink = with_alpha(theme.text, if x < left { 0.55 } else { 0.28 });
                let y = SLIDER_HEIGHT / 2.;
                let dot = within(bounds, [x - 1.5, y - 1.5, x + 1.5, y + 1.5]);
                glass::paint_fill(dot, px(1.5), ink, window);
            }
            paint_drop(within(bounds, at), 1., &theme, window);

            let stop_at = move |x: Pixels| {
                let along = (f32::from(x - bounds.left()) - first) / span;
                (along.clamp(0., 1.) * last as f32).round() as usize
            };
            // Says so once for each stop on the way.
            let go = {
                let drop = drop.clone();
                Rc::new(move |x: Pixels, cx: &mut App| {
                    let stop = stop_at(x);
                    let before = drop.read(cx).drag.unwrap_or(value);
                    drop.update(cx, |drop, _| drop.drag = Some(stop));
                    if stop != before {
                        native::haptic(Haptic::LevelChange);
                        on_change(stop, cx);
                    }
                })
            };
            let along = go.clone();
            hold(
                &drop,
                hitbox,
                window,
                move |x, cx| go(x, cx),
                move |x, cx| along(x, cx),
            );
        },
    );
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(SLIDER_HEIGHT))
        .child(drawn.absolute().inset_0())
        .into_any_element()
}

/// Left, top, right and bottom inside of `bounds`.
fn within(bounds: Bounds<Pixels>, [left, top, right, bottom]: [f32; 4]) -> Bounds<Pixels> {
    Bounds::from_corners(
        bounds.origin + point(px(left), px(top)),
        bounds.origin + point(px(right.max(left)), px(bottom.max(top))),
    )
}

fn paint_groove(bounds: Bounds<Pixels>, lit: f32, theme: &Theme, window: &mut Window) {
    let round = bounds.size.height / 2.;
    let (shade, glow) = if theme.is_dark { (0.30, 0.20) } else { (0.08, 0.20) };
    glass::paint_fill(bounds, round, with_alpha(gpui::black(), shade), window);
    if lit > 0.01 {
        let tint = with_alpha(theme.accent, glow * lit.min(1.));
        glass::paint_fill(bounds, round, tint, window);
    }
    glass::paint_rim(bounds, round, 0.75, theme, window);
}

/// Shines on its groove, and a little beyond.
fn paint_drop(bounds: Bounds<Pixels>, lit: f32, theme: &Theme, window: &mut Window) {
    let lit = lit.clamp(0., 1.);
    let round = bounds.size.height / 2.;
    let shadow = |color: Hsla, blur: f32, down: f32| BoxShadow {
        color,
        offset: point(px(0.), px(down)),
        blur_radius: px(blur),
        spread_radius: px(0.),
    };
    let (near, far) = if theme.is_dark { (0.65, 0.40) } else { (0.40, 0.18) };
    let shadows = [
        shadow(with_alpha(gpui::black(), 0.22 * (1. - 0.6 * lit)), 4., 1.),
        shadow(with_alpha(theme.accent, near * lit), 10., 0.),
        shadow(with_alpha(theme.accent, far * lit), 26., 0.),
    ];
    // GPUI doesn't count what's blurred, and what comes next has to go above it.
    window.paint_layer(bounds.dilate(px(28.)), |window| {
        window.paint_shadows(bounds, Corners::all(round), &shadows)
    });
    let off = with_alpha(gpui::white(), if theme.is_dark { 0.42 } else { 1. });
    let color = mix_hsla(off, theme.accent, lit);
    glass::paint_fill(bounds, round, color, window);
    let shine = linear_gradient(
        165.,
        linear_color_stop(with_alpha(gpui::white(), 0.28), 0.),
        linear_color_stop(with_alpha(gpui::white(), 0.), 0.75),
    );
    glass::paint_fill(bounds, round, shine, window);
    if theme.is_dark {
        glass::paint_rim(bounds, round, 0.9, theme, window);
    }
}

/// `−  8  +`. A side without anything to do has reached its end.
pub fn stepper(
    id: impl Into<SharedString>,
    value: impl IntoElement,
    (less, more): (Option<ClickHandler>, Option<ClickHandler>),
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = id.into();
    let room = STEPPER - 8.;
    let mut side = |name: &str, glyph: Icon, step: Option<ClickHandler>| match step {
        Some(step) => {
            let symbol = Symbol {
                glyph,
                size: 13.,
                room,
                ink: theme.text_muted,
            };
            icon_button(format!("{id}-{name}"), symbol, theme, window, cx, step)
        }
        None => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(room))
            .child(icon_sized(glyph, px(13.), theme.text_faint.opacity(0.5)))
            .into_any_element(),
    };
    let (less, more) = (side("dec", Icon::Minus, less), side("inc", Icon::Plus, more));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(STEPPER))
        .px(px(4.))
        .rounded_full()
        .child(glass::knob(px(STEPPER / 2.), false, None, theme))
        .child(less)
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.))
                .min_w(px(40.))
                .text_size(px(13.5))
                .font(tabular_font())
                .text_color(theme.text)
                .child(value),
        )
        .child(more)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_appears_in_place_and_swells_while_held() {
        let mut drop = Droplet::new();
        let place = |held: f32| [10. - held, 0., 30. + held, 20.];
        assert!(!drop.step(1, true, place, false));
        assert_eq!((drop.flow.at(), drop.lit.value), ([10., 0., 30., 20.], 1.));
        drop.held.target = 1.;
        assert!(drop.step(1, true, place, false));
        let at = drop.flow.at();
        assert!(at[0] < 10. && at[2] > 30., "{at:?}");
        // At once, with less motion.
        assert!(!drop.step(0, false, |_| [0., 0., 20., 20.], true));
        assert_eq!((drop.flow.at(), drop.lit.value), ([0., 0., 20., 20.], 0.));
    }
}
