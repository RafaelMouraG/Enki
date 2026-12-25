//! The last seven days as test tubes: a day fills its tube with the time spent
//! focused, up to the daily goal at the rim.

use std::time::Instant;

use chrono::{Datelike, NaiveDate};
use gpui::{
    canvas, div, point, prelude::*, px, size, AnyElement, App, Bounds, FontWeight, PathBuilder,
    SharedString, Window,
};

use crate::{
    motion::Spring,
    store::DayStat,
    theme::{tabular_font, with_alpha, Theme},
    ui::{
        drops::drop,
        format_minutes,
        stats_page::{day_detail, weekday_short},
        tip::Tip,
        vessel::{paint_tube, Fluid, WaterInk},
    },
};

const TOP: f32 = 16.;
const PLOT: f32 = 132.;
const NAMES: f32 = 46.;
const AXIS_W: f32 = 46.;
const GOAL_W: f32 = 62.;
const TUBE_W: f32 = 26.;

pub type Day = (NaiveDate, DayStat);

/// The time axis, in minutes.
#[derive(Debug, PartialEq)]
struct Scale {
    top: u32,
    ticks: Vec<u32>,
}

/// The rim is the goal unless some day went past it.
fn scale(most: u32, goal: u32) -> Scale {
    const STEPS: [u32; 8] = [15, 30, 60, 120, 180, 240, 360, 720];
    let highest = most.max(goal).max(30);
    let step = STEPS
        .into_iter()
        .find(|step| highest <= step * 4)
        .unwrap_or(1440);
    let top = if most > goal {
        most.div_ceil(step) * step
    } else {
        highest
    };
    let ticks = (0..=top / step).map(|ix| ix * step).collect();
    Scale { top, ticks }
}

struct Week {
    fluids: Vec<Fluid>,
    /// How lit each tube is.
    lit: Vec<Spring>,
    hovered: Option<usize>,
    tip: Tip,
    last: Instant,
}

impl Week {
    fn new(days: usize) -> Self {
        Self {
            fluids: (0..days)
                .map(|ix| Fluid::empty(0.16 + ix as f32 * 0.055))
                .collect(),
            lit: vec![Spring::new(0., 3., 1.); days],
            hovered: None,
            tip: Tip::default(),
            last: Instant::now(),
        }
    }

    fn advance(&mut self, levels: &[f32], now: Instant, instant: bool) -> bool {
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        let dt = dt.min(1. / 24.);
        let mut moving = self.tip.step(dt, instant);
        for (ix, (fluid, level)) in self.fluids.iter_mut().zip(levels).enumerate() {
            if instant {
                fluid.fill(*level);
            } else {
                fluid.pour(*level);
                moving |= fluid.step(dt);
            }
            let lit = &mut self.lit[ix];
            lit.target = if self.hovered == Some(ix) { 1. } else { 0. };
            if instant {
                lit.jump(lit.target);
            }
            lit.step(dt);
            moving |= !lit.settled(0.01);
        }
        moving
    }
}

/// `width` is the space inside the card; `goal` is in seconds.
pub fn week(
    days: &[Day],
    goal: u64,
    width: f32,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let count = days.len().max(1);
    let most = days.iter().map(|(_, stat)| stat.focus_seconds).max();
    let goal = (goal / 60) as u32;
    let scale = scale(most.unwrap_or(0).div_ceil(60) as u32, goal);
    let level = |minutes: f32| minutes / scale.top as f32;
    let levels: Vec<f32> = days
        .iter()
        .map(|(_, stat)| level(stat.focus_seconds as f32 / 60.))
        .collect();

    let compact = width < 460.;
    let goal_w = if compact { 14. } else { GOAL_W };
    let band = (width - AXIS_W - goal_w) / count as f32;
    let tube_w = TUBE_W.min(band * 0.6);
    let center = move |ix: usize| AXIS_W + (ix as f32 + 0.5) * band;
    let height_of = move |level: f32| TOP + PLOT * (1. - level);

    let state = window.use_keyed_state("stats-week", cx, |_, _| Week::new(count));
    let (moving, fluids, lit, hovered, tip) = state.update(cx, |week, _| {
        if week.fluids.len() != count {
            *week = Week::new(count);
        }
        let moving = week.advance(&levels, Instant::now(), theme.reduce_motion);
        let lit: Vec<f32> = week.lit.iter().map(|lit| lit.value).collect();
        let tip = week.tip.render(width, theme, window);
        (moving, week.fluids.clone(), lit, week.hovered, tip)
    });
    if moving {
        window.request_animation_frame();
    }

    // The dashed line of the goal speaks for the ticks next to it.
    let apart = |minutes: &&u32| minutes.abs_diff(goal) * 14 > scale.top;
    let ticks = scale.ticks.iter().filter(apart).map(|minutes| {
        let label = match minutes {
            0 => "0".to_string(),
            minutes => format_minutes(*minutes as u64 * 60).replace(" min", ""),
        };
        div()
            .absolute()
            .left_0()
            .top(px(height_of(level(*minutes as f32)) - 8.))
            .w(px(AXIS_W - 12.))
            .h(px(16.))
            .flex()
            .items_center()
            .justify_end()
            .child(label)
    });
    let goal_y = height_of(level(goal as f32));
    let goal_label = (!compact).then(|| {
        div()
            .absolute()
            .right(px(8.))
            .top(px(goal_y - 15.))
            .w(px(goal_w - 14.))
            .h(px(30.))
            .flex()
            .flex_col()
            .justify_center()
            .text_color(theme.text_muted)
            .line_height(px(14.))
            .whitespace_nowrap()
            .child("meta")
            .child(format_minutes(goal as u64 * 60).replace(" min", ""))
    });

    let lines: Vec<f32> = scale
        .ticks
        .iter()
        .filter(apart)
        .map(|minutes| height_of(level(*minutes as f32)))
        .collect();
    let plot = {
        let theme = theme.clone();
        let ink = WaterInk::new(&theme);
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let origin = bounds.origin;
                let span = width - AXIS_W - goal_w;
                for y in lines {
                    let line = Bounds::new(
                        origin + point(px(AXIS_W), px(y.round())),
                        size(px(span), px(1.)),
                    );
                    window.paint_quad(gpui::fill(line, theme.border));
                }
                for (ix, fluid) in fluids.iter().enumerate() {
                    let tube = Bounds::new(
                        origin + point(px(center(ix) - tube_w / 2.), px(TOP)),
                        size(px(tube_w), px(PLOT)),
                    );
                    let is_today = ix + 1 == fluids.len();
                    let strength = if is_today { 1. } else { 0.74 + 0.26 * lit[ix] };
                    paint_tube(tube, fluid, ink.faded(strength), lit[ix], &theme, window);
                }
                let mut goal_line = PathBuilder::stroke(px(1.5)).dash_array(&[px(6.), px(4.)]);
                goal_line.move_to(origin + point(px(AXIS_W), px(goal_y)));
                goal_line.line_to(origin + point(px(AXIS_W + span), px(goal_y)));
                if let Ok(goal_line) = goal_line.build() {
                    window.paint_path(goal_line, with_alpha(theme.text_muted, 0.6));
                }
            },
        )
        .absolute()
        .inset_0()
    };

    let columns = days.iter().enumerate().map(|(ix, &(date, stat))| {
        let is_hovered = hovered == Some(ix);
        let strong = is_hovered || ix + 1 == count;
        let state = state.clone();
        let tip_y = height_of(levels[ix].min(1.)) - 9.;
        div()
            .id(SharedString::from(format!("stats-day-{ix}")))
            .absolute()
            .top_0()
            .left(px(AXIS_W + ix as f32 * band))
            .w(px(band))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .gap(px(3.))
            .pb(px(8.))
            .on_hover(move |entered, _, cx| {
                state.update(cx, |week, cx| {
                    if *entered {
                        // Knocked from the side the pointer came from.
                        let from = week
                            .hovered
                            .map_or(1., |was| if was < ix { 1. } else { -1. });
                        week.hovered = Some(ix);
                        week.fluids[ix].poke(from * 52.);
                        let (value, detail) = day_detail(date, stat);
                        week.tip.show((center(ix), tip_y), value, detail);
                    } else if week.hovered == Some(ix) {
                        week.hovered = None;
                        week.tip.hide();
                    }
                    cx.notify();
                });
            })
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .text_color(if strong { theme.text } else { theme.text_muted })
                    .when(strong, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(weekday_short(date.weekday())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .h(px(14.))
                    .text_size(px(11.))
                    .font(tabular_font())
                    .text_color(theme.text_faint)
                    .when(stat.pomodoros > 0, |d| {
                        d.child(drop(9., 1., theme.text_faint, theme.text_faint))
                            .child(stat.pomodoros.to_string())
                    }),
            )
    });

    div()
        .relative()
        .w(px(width))
        .h(px(TOP + PLOT + NAMES))
        .text_size(px(11.))
        .text_color(theme.text_faint)
        .child(plot)
        .children(ticks)
        .children(goal_label)
        .children(columns)
        .children(tip)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_goal_is_the_rim_until_someone_beats_it() {
        let within = scale(130, 240);
        assert_eq!(within.top, 240);
        assert_eq!(within.ticks, [0, 60, 120, 180, 240]);
        let odd = scale(100, 200);
        assert_eq!(
            (odd.top, odd.ticks.as_slice()),
            (200, &[0, 60, 120, 180][..])
        );
        let beaten = scale(250, 200);
        assert_eq!(beaten.top, 360);
        assert!(beaten.ticks.len() <= 5);
        assert_eq!(scale(0, 0).top, 30);
    }

    #[test]
    fn it_comes_to_rest() {
        let mut week = Week::new(7);
        let levels = [0.2, 0.5, 0., 0.9, 1., 0.4, 0.6];
        let mut now = week.last;
        let mut frames = 0;
        while week.advance(&levels, now, false) {
            now += std::time::Duration::from_millis(16);
            frames += 1;
            assert!(frames < 600);
        }
        assert!(!week.advance(&levels, now, true));
    }
}
