//! The day at the foot of the timer: a bead for every session of the daily goal.
//! Finished ones are solid, the one under way fills up along with the timer and
//! a wider gap marks where the long break falls. Focus time and streak show up
//! below once there are any; pointing at the beads spells out the rest.
//!
//! The water scene lays the beads on the floor of its tank. Without it they're
//! plain circles.

use std::time::Instant;

use gpui::{
    canvas, div, point, prelude::*, px, quad, size, AnyElement, App, BorderStyle, Bounds,
    ContentMask, Corners, Edges, Hsla, Window,
};

use crate::{
    scene::Day,
    theme::{tabular_font, with_alpha, Theme},
    ui::{format_minutes, tip::Tip, water::Tide},
};

/// Distance between beads, when there's room for it.
const STEP: f32 = 24.;
const RADIUS: f32 = 6.5;
const BEADS_H: f32 = 28.;
const NOTE_H: f32 = 16.;
/// Room the whole thing takes, with something to note or not.
pub const HEIGHT: f32 = BEADS_H + NOTE_H;

pub struct Today {
    pub day: Day,
    pub focus_seconds: u64,
    pub streak: u32,
    /// How far along the session under way is.
    pub filling: f32,
}

impl Today {
    fn note(&self) -> Option<String> {
        let focus = (self.focus_seconds >= 60)
            .then(|| format!("{} de foco hoje", format_minutes(self.focus_seconds)));
        // One day isn't a streak yet.
        let streak = (self.streak > 1).then(|| format!("{} dias seguidos", self.streak));
        match (focus, streak) {
            (Some(focus), Some(streak)) => Some(format!("{focus}  ·  {streak}")),
            (focus, streak) => focus.or(streak),
        }
    }

    fn readout(&self) -> (String, &'static str, Option<u32>) {
        let Day {
            done, goal, set, ..
        } = self.day;
        let value = format!("{done} de {goal} pomodoros");
        match self.day.until_rest {
            // Every break is a long one.
            _ if set <= 1 => (value, "hoje", None),
            0 => (value, "pausa longa agora", None),
            1 => (value, "pausa longa no próximo", None),
            n => (value, "para a pausa longa", Some(n)),
        }
    }
}

/// How far apart the beads are and how big, to fit in `room`.
fn fit(day: &Day, room: f32) -> (f32, f32, f32) {
    let places = day.places();
    let span = places.last().copied().unwrap_or(0.) * 2.;
    let step = (room / (span + 1.)).min(STEP);
    let radius = (step * (RADIUS / STEP)).max(2.5);
    (step, radius, (span + 1.) * step)
}

struct Pointed {
    tip: Tip,
    last: Instant,
}

/// `room` is the width it can take.
pub fn day(
    today: &Today,
    tide: Option<&Tide>,
    room: f32,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (step, radius, width) = fit(&today.day, room);
    let state = window.use_keyed_state("timer-day", cx, |_, _| Pointed {
        tip: Tip::default(),
        last: Instant::now(),
    });
    let (moving, tip) = state.update(cx, |pointed, _| {
        let now = Instant::now();
        let dt = now.saturating_duration_since(pointed.last).as_secs_f32();
        pointed.last = now;
        let moving = pointed.tip.step(dt.min(1. / 24.), theme.reduce_motion);
        (moving, pointed.tip.render(width, theme))
    });
    if moving {
        window.request_animation_frame();
    }

    let beads = match tide {
        Some(tide) => tide.beads(today.day, step, radius),
        None => circles(today, step, radius, theme),
    };
    let (value, detail, left) = today.readout();
    let detail = match left {
        Some(n) => format!("faltam {n} {detail}"),
        None => detail.to_string(),
    };
    let note = today.note().map(|note| {
        div()
            .text_size(px(12.))
            .line_height(px(NOTE_H))
            .font(tabular_font())
            .whitespace_nowrap()
            .text_color(if tide.is_some() {
                with_alpha(theme.text, 0.86)
            } else {
                theme.text_muted
            })
            .child(note)
    });
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .h(px(HEIGHT))
        .child(
            div()
                .id("timer-day")
                .relative()
                .flex_none()
                .w(px(width))
                .h(px(BEADS_H))
                .on_hover(move |entered, _, cx| {
                    state.update(cx, |pointed, cx| {
                        pointed.last = Instant::now();
                        if *entered {
                            let above = BEADS_H / 2. - radius - 7.;
                            let at = (width / 2., above);
                            pointed.tip.show(at, value.clone(), detail.clone());
                        } else {
                            pointed.tip.hide();
                        }
                        cx.notify();
                    });
                })
                .child(beads)
                .children(tip),
        )
        .children(note)
        .into_any_element()
}

fn circles(today: &Today, step: f32, radius: f32, theme: &Theme) -> AnyElement {
    let places = today.day.places();
    let (done, filling) = (today.day.done as usize, today.filling);
    let (full, outline) = (theme.accent_text, with_alpha(theme.text_faint, 0.7));
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for (ix, place) in places.iter().enumerate() {
                let center = bounds.center() + point(px(place * step), px(0.));
                let circle = Bounds::centered_at(center, size(px(radius * 2.), px(radius * 2.)));
                let level = match ix.cmp(&done) {
                    std::cmp::Ordering::Less => 1.,
                    std::cmp::Ordering::Equal => filling,
                    std::cmp::Ordering::Greater => 0.,
                };
                paint_circle(circle, level, full, outline, window);
            }
        },
    )
    .size_full()
    .into_any_element()
}

fn paint_circle(
    circle: Bounds<gpui::Pixels>,
    level: f32,
    full: Hsla,
    outline: Hsla,
    window: &mut Window,
) {
    let corners = Corners::all(circle.size.width / 2.);
    let clear = gpui::transparent_black();
    if level < 0.995 {
        window.paint_quad(quad(
            circle,
            corners,
            clear,
            Edges::all(px(1.25)),
            outline,
            BorderStyle::Solid,
        ));
    }
    if level > 0.005 {
        let mut filled = circle;
        filled.origin.y += circle.size.height * (1. - level.min(1.));
        window.with_content_mask(Some(ContentMask { bounds: filled }), |window| {
            window.paint_quad(quad(
                circle,
                corners,
                full,
                px(0.),
                clear,
                BorderStyle::Solid,
            ));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today(done: u32, focus_seconds: u64, streak: u32) -> Today {
        Today {
            day: Day {
                done,
                goal: 8,
                until_rest: 4,
                set: 4,
            },
            focus_seconds,
            streak,
            filling: 0.,
        }
    }

    #[test]
    fn it_only_notes_what_there_is() {
        assert_eq!(today(0, 0, 0).note(), None);
        assert_eq!(today(0, 0, 1).note(), None, "one day isn't a streak");
        assert_eq!(today(0, 0, 3).note().as_deref(), Some("3 dias seguidos"));
        let first = today(1, 25 * 60, 1).note();
        assert_eq!(first.as_deref(), Some("25 min de foco hoje"));
        let both = today(3, 75 * 60, 5).note();
        assert_eq!(
            both.as_deref(),
            Some("1 h 15 min de foco hoje  ·  5 dias seguidos")
        );
    }

    #[test]
    fn the_beads_fit_in_the_window() {
        let roomy = fit(&today(0, 0, 0).day, 560.);
        assert_eq!(roomy.0, STEP);
        let mut busy = today(0, 0, 0).day;
        busy.goal = 24;
        let (step, radius, width) = fit(&busy, 300.);
        assert!(width <= 300.01, "{width}");
        assert!(radius * 2. < step, "they don't touch");
    }
}
