//! The scale on the side of the tank. Its marks line up with the water level,
//! so the surface reads as minutes and dragging the level sets how long the next
//! focus session will be.

use gpui::{
    canvas, div, fill, point, prelude::*, px, size, AnyElement, App, Bounds, CursorStyle,
    DispatchPhase, ElementId, Entity, HitboxBehavior, Hsla, MouseButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, TextRun, Window,
};

use crate::{
    native::{self, Haptic},
    scene::{GaugeBox, Tank, GAUGE_MINUTES},
    state::Enki,
    theme::{tabular_font, with_alpha, Theme},
    ui::{components::glass_styled, water::Tide},
};

/// Width of the strip that shows the scale and can be dragged.
pub const WIDTH: f32 = 90.;
/// Distances from the right edge of the window.
const FLOAT_X: f32 = 68.;
const MARKS_X: f32 = 40.;
const LABELS_X: f32 = 11.;

const LABELED: [u32; 7] = [5, 10, 15, 30, 45, 60, 90];

#[derive(Default)]
struct Grip {
    held: bool,
    hovered: bool,
}

/// `adjustable` while the level can be dragged; `shown` fades the scale.
#[allow(clippy::too_many_arguments)]
pub fn gauge(
    tide: &Tide,
    tank: Tank,
    adjustable: bool,
    shown: f32,
    model: &Entity<Enki>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let grip = window.use_keyed_state(ElementId::Name("gauge-grip".into()), cx, |_, _| {
        Grip::default()
    });
    let (held, hovered) = {
        let grip = grip.read(cx);
        (grip.held && adjustable, grip.hovered && adjustable)
    };
    let ink = if theme.is_dark {
        gpui::white()
    } else {
        gpui::black()
    };
    let strength = shown * if held || hovered { 0.85 } else { 0.42 };
    let model_minutes = model.read(cx).settings.focus_minutes;

    let tide = tide.clone();
    let model = model.clone();
    let strip = canvas(
        move |bounds, window, _| {
            adjustable.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal))
        },
        move |bounds, hitbox, window, cx| {
            let right = bounds.right();
            if adjustable {
                tide.stage.place_gauge(GaugeBox {
                    x: f32::from(right - tide.offset.x) - FLOAT_X,
                    grabbed: held || hovered,
                    held,
                });
            }
            let y_of = |minutes: f32| bounds.top() + px(tank.y_for(minutes));
            marks(right, y_of, with_alpha(ink, strength), window, cx);

            let Some(hitbox) = hitbox else {
                return;
            };
            if held {
                window.set_window_cursor_style(CursorStyle::ResizeUpDown);
            } else {
                window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
            }
            let top = bounds.top();
            let minutes_at = move |y: Pixels| {
                let minutes = tank.minutes_at((y - top).into()).round();
                minutes.clamp(1., GAUGE_MINUTES) as u32
            };
            let set = {
                let model = model.clone();
                move |y: Pixels, cx: &mut App| {
                    let minutes = minutes_at(y);
                    let before = model.read(cx).settings.focus_minutes;
                    if minutes != before {
                        // A firmer tick every five minutes.
                        native::haptic(if minutes.is_multiple_of(5) {
                            Haptic::LevelChange
                        } else {
                            Haptic::Alignment
                        });
                        model.update(cx, |m, cx| m.try_focus_minutes(minutes, cx));
                    }
                }
            };
            window.on_mouse_event({
                let (grip, set, hitbox) = (grip.clone(), set.clone(), hitbox.clone());
                move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && e.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        grip.update(cx, |grip, cx| {
                            grip.held = true;
                            cx.notify();
                        });
                        set(e.position.y, cx);
                    }
                }
            });
            window.on_mouse_event({
                let (grip, hitbox) = (grip.clone(), hitbox.clone());
                move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let over = hitbox.is_hovered(window);
                    if grip.read(cx).hovered != over {
                        grip.update(cx, |grip, cx| {
                            grip.hovered = over;
                            cx.notify();
                        });
                    }
                    if grip.read(cx).held && e.pressed_button == Some(MouseButton::Left) {
                        set(e.position.y, cx);
                    }
                }
            });
            window.on_mouse_event({
                let grip = grip.clone();
                move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && grip.read(cx).hovered {
                        grip.update(cx, |grip, cx| {
                            grip.hovered = false;
                            cx.notify();
                        });
                    }
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && grip.read(cx).held {
                    grip.update(cx, |grip, cx| {
                        grip.held = false;
                        cx.notify();
                    });
                    model.update(cx, |m, cx| m.keep_focus_minutes(cx));
                }
            });
        },
    )
    .size_full();

    let level = tank.y_for(model_minutes as f32);
    let hint = (hovered && !held).then(|| {
        div()
            .absolute()
            .right(px(FLOAT_X + 16.))
            .top(px(level - 14.))
            .flex()
            .items_center()
            .h(px(28.))
            .px(px(12.))
            .rounded_full()
            .whitespace_nowrap()
            .text_size(px(12.5))
            .text_color(theme.text)
            .map(|d| {
                if theme.liquid() {
                    d.child(glass_styled("gauge-hint", px(14.), true, theme))
                } else {
                    d.bg(theme.popover)
                }
            })
            .child(div().relative().child("Arraste"))
    });
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(WIDTH))
        .children(hint)
        .child(strip)
        .into_any_element()
}

fn marks(
    right: Pixels,
    y_of: impl Fn(f32) -> Pixels,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    for step in 1..=(GAUGE_MINUTES as u32 / 5) {
        let minutes = step * 5;
        let labeled = LABELED.contains(&minutes);
        let length = if labeled { 12. } else { 6. };
        let y = y_of(minutes as f32).round();
        let mark = Bounds::new(
            point(right - px(MARKS_X), y),
            size(px(length), px(1.)),
        );
        let alpha = if labeled { color.a } else { color.a * 0.55 };
        window.paint_quad(fill(mark, with_alpha(color, alpha)));
        if labeled {
            label(minutes, point(right - px(LABELS_X), y), color, window, cx);
        }
    }
}

/// Minutes, right-aligned to `at` and centered on it.
fn label(
    minutes: u32,
    at: gpui::Point<Pixels>,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    let text: SharedString = minutes.to_string().into();
    let run = TextRun {
        len: text.len(),
        font: tabular_font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text, px(10.), &[run], None);
    let height = px(14.);
    let origin = point(at.x - line.width + px(2.), at.y - height / 2.);
    let _ = line.paint(origin, height, window, cx);
}
