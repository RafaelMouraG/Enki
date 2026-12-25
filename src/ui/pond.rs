//! Six months of focus as bubbles on a pond, one per day: the more pomodoros,
//! the bigger the bubble. The pointer leaves a wake that travels through the
//! grid and bounces off its edges.

use std::time::Instant;

use chrono::{Datelike, NaiveDate};
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, quad, size, AnyElement,
    App, BorderStyle, Bounds, Corners, Entity, MouseButton, Pixels, Point, SharedString, Window,
};

use crate::{
    store::DayStat,
    theme::{mix_hsla, with_alpha, Theme},
    ui::{
        stats_page::{day_detail, month_short},
        tip::Tip,
        vessel::WaterInk,
    },
};

const ROWS: usize = 7;
/// Distance between days: whatever fits, within these limits.
const PITCH: (f32, f32) = (11., 24.);
const LABELS_W: f32 = 30.;
const MONTHS_H: f32 = 20.;
/// Pomodoros that make the biggest bubble.
const FULL: f32 = 8.;
/// Cells per second a wave travels, and how fast it dies down.
const SPEED: f32 = 11.;
const DRAG: f32 = 2.3;
const TICK: f32 = 1. / 120.;

pub type Day = (NaiveDate, DayStat);

pub struct Pond {
    cols: usize,
    /// Height of the water under each day and how fast it's moving, column by
    /// column.
    height: Vec<f32>,
    speed: Vec<f32>,
    /// Time not simulated yet.
    owed: f32,
    /// Seconds since it appeared.
    age: f32,
    last: Instant,
    bounds: Bounds<Pixels>,
    pointer: Option<Point<f32>>,
    hovered: Option<usize>,
    tip: Tip,
}

impl Pond {
    pub fn new() -> Self {
        Self {
            cols: 0,
            height: Vec::new(),
            speed: Vec::new(),
            owed: 0.,
            age: 0.,
            last: Instant::now(),
            bounds: Bounds::default(),
            pointer: None,
            hovered: None,
            tip: Tip::default(),
        }
    }

    fn resize(&mut self, cols: usize) {
        if self.cols != cols {
            self.cols = cols;
            self.height = vec![0.; cols * ROWS];
            self.speed = vec![0.; cols * ROWS];
        }
    }

    /// Pushes the water down around a point given in cells.
    fn push(&mut self, at: Point<f32>, strength: f32) {
        for col in 0..self.cols {
            for row in 0..ROWS {
                let (dx, dy) = (col as f32 - at.x, row as f32 - at.y);
                let near = (-(dx * dx + dy * dy) / 1.3).exp();
                self.speed[col * ROWS + row] -= strength * near;
            }
        }
    }

    fn tick(&mut self) {
        let cols = self.cols;
        for col in 0..cols {
            for row in 0..ROWS {
                let ix = col * ROWS + row;
                let own = self.height[ix];
                // Edges mirror the water, so waves bounce back.
                let at = |inside: bool, other: usize| if inside { self.height[other] } else { own };
                let around = at(col > 0, ix.wrapping_sub(ROWS))
                    + at(col + 1 < cols, ix + ROWS)
                    + at(row > 0, ix.wrapping_sub(1))
                    + at(row + 1 < ROWS, ix + 1);
                let pull = SPEED * SPEED * (around - 4. * own) - 9. * own;
                self.speed[ix] += pull * TICK;
            }
        }
        let keep = (-DRAG * TICK).exp();
        for (height, speed) in self.height.iter_mut().zip(&mut self.speed) {
            *speed *= keep;
            *height = (*height + *speed * TICK).clamp(-1.5, 1.5);
        }
    }

    fn rough(&self) -> bool {
        let calm = |v: &f32, limit: f32| v.abs() < limit;
        !(self.height.iter().all(|v| calm(v, 0.02)) && self.speed.iter().all(|v| calm(v, 0.2)))
    }

    /// Moves on to `now` and returns whether there's more to come.
    fn advance(&mut self, now: Instant, instant: bool) -> bool {
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        // After a quiet spell, don't make up for the time that passed.
        let dt = dt.min(1. / 24.);
        let tip = self.tip.step(dt, instant);
        if instant {
            self.age = f32::MAX;
            self.height.fill(0.);
            self.speed.fill(0.);
            return false;
        }
        self.age += dt;
        let arriving = self.age < arrival(self.cols, ROWS) + ARRIVES_IN;
        let mut rough = self.rough();
        if rough {
            self.owed += dt;
            while self.owed >= TICK {
                self.owed -= TICK;
                self.tick();
            }
            rough = self.rough();
            if !rough {
                self.height.fill(0.);
                self.speed.fill(0.);
            }
        }
        rough || arriving || tip
    }
}

const ARRIVES_IN: f32 = 0.46;

/// When a day shows up: the grid fills in from the oldest corner.
fn arrival(col: usize, row: usize) -> f32 {
    0.12 + col as f32 * 0.016 + row as f32 * 0.012
}

/// Grows a little too much before landing on 1.
fn pop(t: f32) -> f32 {
    let t = t.clamp(0., 1.) - 1.;
    1. + 2.4 * t * t * t + 1.4 * t * t
}

/// Radius of a day's bubble, as a part of the biggest one: areas compare.
fn bubble(pomodoros: u32) -> f32 {
    (pomodoros as f32 / FULL).min(1.).sqrt()
}

/// Empty cells before the first day, so that columns start on Mondays.
fn lead(days: &[Day]) -> usize {
    days.first().map_or(0, |(date, _)| {
        date.weekday().num_days_from_monday() as usize
    })
}

/// A circle whose edges fall on whole device pixels: GPUI cuts anything past a
/// quad's bounds, which flattens the sides of small circles in between.
fn disc(center: Point<Pixels>, radius: f32, window: &Window) -> (Bounds<Pixels>, Corners<Pixels>) {
    let scale = window.scale_factor();
    let snap = |v: f32| (v * scale).round() / scale;
    let side = snap(radius * 2.).max(1. / scale);
    let corner = |v: Pixels| px(snap(f32::from(v) - side / 2.));
    (
        Bounds::new(
            point(corner(center.x), corner(center.y)),
            size(px(side), px(side)),
        ),
        Corners::all(px(side / 2.)),
    )
}

fn paint_bubble(
    center: Point<Pixels>,
    radius: f32,
    amount: f32,
    ink: WaterInk,
    lift: f32,
    window: &mut Window,
) {
    let clear = gpui::transparent_black();
    let alpha = 0.42 + 0.58 * amount;
    let light = (lift * 0.5).clamp(0., 0.4);
    let top = mix_hsla(ink.top, ink.line, 0.10 + light);
    let bottom = mix_hsla(ink.bottom, ink.top, light);
    let (bounds, corners) = disc(center, radius, window);
    window.paint_quad(quad(
        bounds,
        corners,
        linear_gradient(
            160.,
            linear_color_stop(with_alpha(top, alpha), 0.),
            linear_color_stop(with_alpha(bottom, alpha), 1.),
        ),
        px(0.),
        clear,
        BorderStyle::Solid,
    ));
    if radius > 4.2 {
        // The window reflected on it.
        let glint = radius * 0.17;
        let at = center - point(px(radius * 0.36), px(radius * 0.40));
        let (bounds, corners) = disc(at, glint, window);
        window.paint_quad(quad(
            bounds,
            corners,
            with_alpha(gpui::white(), 0.30 + 0.45 * amount),
            px(0.),
            clear,
            BorderStyle::Solid,
        ));
    }
}

pub fn pond(
    days: &[Day],
    width: f32,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let lead = lead(days);
    let cols = (lead + days.len()).div_ceil(ROWS).max(1);
    let pitch = ((width - LABELS_W) / cols as f32).clamp(PITCH.0, PITCH.1);
    let (grid_w, grid_h) = (pitch * cols as f32, pitch * ROWS as f32);

    let state: Entity<Pond> = window.use_keyed_state("stats-pond", cx, |_, _| Pond::new());
    let (moving, hovered, tip) = state.update(cx, |pond, _| {
        pond.resize(cols);
        let moving = pond.advance(Instant::now(), theme.reduce_motion);
        let tip = pond.tip.render(grid_w + LABELS_W, theme, window);
        (moving, pond.hovered, tip)
    });
    if moving {
        window.request_animation_frame();
    }

    let months = (0..cols).filter_map(|col| {
        let first = (col * ROWS).saturating_sub(lead);
        let (date, _) = days.get(first)?;
        (date.day() <= 7 && col + 1 < cols).then(|| {
            div()
                .absolute()
                .left(px(LABELS_W + col as f32 * pitch + pitch * 0.12))
                .top_0()
                .child(month_short(date.month()))
        })
    });
    let weekdays = [(0, "seg"), (2, "qua"), (4, "sex")]
        .into_iter()
        .map(|(row, label)| {
            div()
                .absolute()
                .left_0()
                .top(px(MONTHS_H + row as f32 * pitch))
                .h(px(pitch))
                .flex()
                .items_center()
                .child(label)
        });

    let ink = WaterInk::new(theme);
    let empty = with_alpha(theme.text, if theme.is_dark { 0.24 } else { 0.22 });
    let ring = theme.text;
    let painted: Vec<u32> = days.iter().map(|(_, stat)| stat.pomodoros).collect();
    let days: std::rc::Rc<[Day]> = days.into();
    let bubbles = {
        let (before, state) = (state.clone(), state.clone());
        canvas(
            move |bounds, _, cx| before.update(cx, |pond, _| pond.bounds = bounds),
            move |bounds, _, window, cx| {
                let pond = state.read(cx);
                let biggest = pitch * 0.46;
                for (ix, pomodoros) in painted.iter().copied().enumerate() {
                    let cell = ix + lead;
                    let (col, row) = (cell / ROWS, cell % ROWS);
                    let age = (pond.age - arrival(col, row)) / ARRIVES_IN;
                    if age <= 0. {
                        continue;
                    }
                    let height = pond.height.get(cell).copied().unwrap_or(0.);
                    let center = bounds.origin
                        + point(
                            px((col as f32 + 0.5) * pitch),
                            px((row as f32 + 0.5) * pitch - height * pitch * 0.16),
                        );
                    let amount = bubble(pomodoros);
                    let is_hovered = hovered == Some(ix);
                    let grown = pop(age) * (1. + height * 0.34) * if is_hovered { 1.1 } else { 1. };
                    let radius = (biggest * amount).max(pitch * 0.075) * grown.max(0.);
                    if pomodoros == 0 {
                        let (dot, corners) = disc(center, radius, window);
                        window.paint_quad(gpui::fill(dot, empty).corner_radii(corners));
                    } else {
                        paint_bubble(center, radius, amount, ink, height, window);
                    }
                    let is_today = ix + 1 == painted.len();
                    if is_hovered || is_today {
                        let around = radius.max(pitch * 0.2) + 2.5;
                        let (circle, corners) = disc(center, around, window);
                        window.paint_quad(quad(
                            circle,
                            corners,
                            gpui::transparent_black(),
                            px(1.5),
                            with_alpha(ring, if is_hovered { 0.95 } else { 0.55 }),
                            BorderStyle::Solid,
                        ));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    };

    let calm = theme.reduce_motion;
    let cell_at = move |pond: &Pond, position: Point<Pixels>| {
        let at = position - pond.bounds.origin;
        point(f32::from(at.x) / pitch - 0.5, f32::from(at.y) / pitch - 0.5)
    };
    let (over, out, press) = (state.clone(), state.clone(), state);
    let surface = div()
        .id("stats-pond")
        .absolute()
        .left(px(LABELS_W))
        .top(px(MONTHS_H))
        .w(px(grid_w))
        .h(px(grid_h))
        .on_mouse_move(move |event, _, cx| {
            over.update(cx, |pond, cx| {
                let at = cell_at(pond, event.position);
                let from = pond.pointer.replace(at).unwrap_or(at);
                if !calm {
                    let moved = (at.x - from.x).hypot(at.y - from.y).min(3.);
                    pond.push(at, moved * 5.5);
                }
                let (col, row) = (at.x.round().max(0.), at.y.round().clamp(0., 6.));
                let day = (col as usize * ROWS + row as usize)
                    .checked_sub(lead)
                    .and_then(|ix| Some((ix, *days.get(ix)?)));
                pond.hovered = day.map(|(ix, _)| ix);
                match day {
                    Some((_, (date, stat))) => {
                        let (value, detail) = day_detail(date, stat);
                        let x = LABELS_W + (col + 0.5) * pitch;
                        let y = MONTHS_H + (row + 0.5) * pitch - pitch * 0.5 - 8.;
                        pond.tip.show((x, y), value, detail);
                    }
                    None => pond.tip.hide(),
                }
                cx.notify();
            });
        })
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            press.update(cx, |pond, cx| {
                if !calm {
                    let at = cell_at(pond, event.position);
                    pond.push(at, 46.);
                }
                cx.notify();
            });
        })
        .on_hover(move |entered, _, cx| {
            if !entered {
                out.update(cx, |pond, cx| {
                    pond.pointer = None;
                    pond.hovered = None;
                    pond.tip.hide();
                    cx.notify();
                });
            }
        })
        .child(bubbles);

    div()
        .relative()
        .flex_none()
        .w(px(LABELS_W + grid_w))
        .h(px(MONTHS_H + grid_h))
        .text_size(px(11.))
        .text_color(theme.text_faint)
        .children(months)
        .children(weekdays)
        .child(surface)
        .children(tip)
        .into_any_element()
}

/// `Menos · • ● Mais`
pub fn legend(theme: &Theme) -> AnyElement {
    const SAMPLES: [u32; 5] = [0, 1, 3, 5, 8];
    const BOX: f32 = 18.;
    let ink = WaterInk::new(theme);
    let empty = with_alpha(theme.text, if theme.is_dark { 0.24 } else { 0.22 });
    let samples = SAMPLES.map(|pomodoros| {
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let amount = bubble(pomodoros);
                let radius = (BOX * 0.46 * amount).max(1.6);
                if pomodoros == 0 {
                    let (dot, corners) = disc(bounds.center(), radius, window);
                    window.paint_quad(gpui::fill(dot, empty).corner_radii(corners));
                } else {
                    paint_bubble(bounds.center(), radius, amount, ink, 0., window);
                }
            },
        )
        .size(px(BOX))
    });
    let word = |text: &'static str| div().px(px(4.)).child(SharedString::from(text));
    div()
        .flex()
        .items_center()
        .text_size(px(11.5))
        .text_color(theme.text_faint)
        .child(word("Menos"))
        .children(samples)
        .child(word("Mais"))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_push_travels_and_dies_down() {
        let mut pond = Pond::new();
        pond.resize(26);
        pond.push(point(2., 3.), 40.);
        let far = 14 * ROWS + 3;
        let mut now = pond.last;
        let (mut reached, mut seconds) = (0f32, 0f32);
        while pond.advance(now, false) {
            now += Duration::from_millis(16);
            seconds += 0.016;
            reached = reached.max(pond.height[far].abs());
            assert!(pond.height.iter().all(|v| v.is_finite() && v.abs() <= 1.5));
            assert!(seconds < 8., "never calms down");
        }
        assert!(reached > 0.02, "the wave never got there: {reached}");
        assert!(pond.height.iter().all(|v| *v == 0.));
    }

    #[test]
    fn bubbles_compare_by_area() {
        assert_eq!(bubble(0), 0.);
        assert!((bubble(2).powi(2) * 2. - bubble(4).powi(2)).abs() < 1e-6);
        assert_eq!(bubble(8), 1.);
        assert_eq!(bubble(20), 1.);
        assert!((pop(1.) - 1.).abs() < 1e-6 && pop(0.).abs() < 1e-6);
    }

    #[test]
    fn weeks_start_on_monday() {
        let day = |d| {
            (
                NaiveDate::from_ymd_opt(2026, 12, d).unwrap(),
                DayStat::default(),
            )
        };
        assert_eq!(lead(&[day(21)]), 0); // a Monday
        assert_eq!(lead(&[day(27)]), 6);
        assert_eq!(lead(&[]), 0);
    }
}
