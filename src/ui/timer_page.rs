//! The main screen: clock, controls, the music player and the day so far. The
//! clock is part of the water scene; without it, it's a ring. Before a session
//! the title bar picks the phase and a scale on the side sets its length; both
//! make way for the time it ends once it's under way.

use std::time::{Duration, Instant};

use gpui::{
    div, ease_in_out, linear_color_stop, linear_gradient, point, prelude::*, px, radians,
    Animation, AnimationExt as _, AnyElement, App, Context, FontWeight, MouseButton, SharedString,
    Transformation, Window,
};

use crate::{
    assets::Icon,
    native::{self, Haptic},
    scene::{clock_width, glass::Cut, Day, Tank},
    theme::{clock_font, mix_hsla, radius, tabular_font, Theme},
    timer::Phase,
    ui::{
        components::{
            ease_out_cubic, glass_shadow, hover_track, icon_button, icon_sized, segmented, symbol,
            ClickHandler, SegmentOption, StyledExt as _, Symbol,
        },
        day::{self, day, Today},
        gauge, glass, on_model, player,
        ring::ring,
        root::{faded, RootView, TITLEBAR_HEIGHT},
        Room, Wish,
    },
};

const RING: f32 = 300.;
/// The bar with the controls and the tiles in it. The one that starts and pauses is
/// wider than the ones next to it.
const BAR: f32 = 62.;
const BAR_PAD: f32 = 6.;
const TOGGLE: f32 = 84.;
const SIDE: f32 = 54.;
const CHIP_H: f32 = 32.;
/// Clear of the scale on the right.
const GAUGE_ROOM: f32 = 84.;
/// Left free around everything but the clock, which sets its own size.
const SIDES: f32 = 16.;

/// Width of a clock reading as a multiple of its digits' height, which hours make
/// smaller.
fn reading(text: &str) -> (f32, f32) {
    let shrink = if text.matches(':').count() > 1 { 0.68 } else { 1. };
    (clock_width(text), shrink)
}

/// What the page asks for in a window of this size.
pub fn wish(view: &RootView, (width, height): (f32, f32), cx: &App) -> Wish {
    let inner = if Theme::get(cx).scene {
        let (ratio, shrink) = reading(&view.model.read(cx).clock_text());
        let below = height - TITLEBAR_HEIGHT;
        ratio * shrink * (width * 0.165).min(below * 0.235).clamp(60., 230.)
    } else {
        RING
    };
    Wish {
        inner,
        right: GAUGE_ROOM,
    }
}

pub fn render(
    view: &mut RootView,
    room: &Room,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let model = view.model.clone();
    let theme = Theme::get(cx).clone();
    let theme = &theme;
    let now = Instant::now();
    let (
        phase,
        is_running,
        progress,
        clock_text,
        reduce_motion,
        current_task,
        playing,
        today,
    ) = {
        let enki = model.read(cx);
        let timer = &enki.timer;
        let so_far = enki.stats.today();
        let focusing = !(timer.is_idle() || timer.phase().is_break());
        (
            timer.phase(),
            timer.is_running(),
            timer.progress(now),
            enki.clock_text(),
            enki.settings.reduce_motion,
            enki.current_task_title().map(str::to_string),
            enki.playing.clone(),
            Today {
                day: Day {
                    done: so_far.pomodoros,
                    goal: enki.settings.daily_goal,
                    until_rest: timer.until_long_break(),
                    set: timer.cycle_length(),
                },
                focus_seconds: so_far.focus_seconds,
                streak: enki.stats.streak,
                filling: if focusing { timer.progress(now) } else { 0. },
            },
        )
    };
    let tide = view.tide.clone();
    let avail_h = room.height;
    let main_gap = if avail_h < 580. { 18. } else { 28. };
    // What everything but the clock takes, from the gap below it to the bottom.
    let below_clock = {
        let extras = [(current_task.is_some(), CHIP_H), (playing.is_some(), player::CARD)];
        let mut used = main_gap + BAR + 24. + day::HEIGHT + 10.;
        let mut gap = main_gap;
        for (_, height) in extras.into_iter().filter(|(shown, _)| *shown) {
            used += gap + height;
            gap = 8.;
        }
        used
    };
    let color = theme.phase_color(phase.is_break());

    let clock_block: AnyElement = match &tide {
        Some(tide) => {
            // The scene draws the digits; this only keeps their place.
            let cap = room.inner / reading(&clock_text).0;
            // Low enough that the usual lengths have water at the digits' feet.
            let window_h = avail_h + TITLEBAR_HEIGHT;
            let wish = window_h * 0.44 - cap * 0.58 - TITLEBAR_HEIGHT;
            let drop_by = wish.min(avail_h - cap * 1.16 - below_clock).max(0.);
            div()
                .flex_none()
                .w(px(room.inner))
                .h(px(cap * 1.16))
                .mt(px(drop_by))
                .child(tide.digits(&clock_text, cap, theme))
                .into_any_element()
        }
        None => {
            let ring_size = (avail_h - below_clock)
                .min(room.inner)
                .clamp(160., RING);
            let clock_font_size = (ring_size * (76. / RING)).round();
            let clock_line_height = (ring_size * (84. / RING)).round();
            let clock = div()
                .text_size(px(clock_font_size))
                .line_height(px(clock_line_height))
                .font(clock_font(FontWeight::LIGHT))
                .text_color(theme.text)
                .child(clock_text);
            let ring_block = div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(ring_size))
                .child(div().absolute().inset_0().child(ring(
                    progress,
                    px(ring_size),
                    px(7.),
                    theme.ring_track,
                    color,
                )))
                .child(clock);

            // Fade/scale in when the phase changes; keyed by phase so it replays.
            if reduce_motion {
                ring_block.into_any_element()
            } else {
                ring_block
                    .with_animation(
                        SharedString::from(format!("ring-{}", phase.key())),
                        Animation::new(Duration::from_millis(380)).with_easing(ease_in_out),
                        |el, t| el.opacity(0.35 + 0.65 * t),
                    )
                    .into_any_element()
            }
        }
    };

    let around = radius::of(BAR);
    let corners = around - px(BAR_PAD);
    let mut tile = |id: &'static str, glyph: Icon, on_click: ClickHandler| -> AnyElement {
        let track = hover_track(id, theme.reduce_motion, window, cx);
        let main = id == "timer-toggle";
        let place = div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(corners);
        let is_dark = theme.is_dark;
        let (body, foot) = (theme.primary_button, theme.primary_button_foot);
        let ink = if main { theme.primary_button_fg } else { theme.text };
        let face = track.animate(place, 230, ease_out_cubic, move |d, t| {
            let t = t.clamp(0., 1.);
            let symbol = icon_sized(glyph, px(if main { 24. } else { 20. }), ink);
            d.when(main, |d| {
                d.bg(linear_gradient(
                    170.,
                    linear_color_stop(body, 0.35),
                    linear_color_stop(mix_hsla(foot, body, t), 1.),
                ))
                .shadow(glass_shadow(is_dark, 0.4, 0.4 * t))
            })
            // They show what they do: one goes back, the other ahead.
            .child(match glyph {
                Icon::RotateCcw => {
                    symbol.with_transformation(Transformation::rotate(radians(-0.7 * t)))
                }
                Icon::Skip => {
                    symbol.with_transformation(Transformation::translate(point(px(2. * t), px(0.))))
                }
                _ => symbol,
            })
        });
        div()
            .id(id)
            .relative()
            .flex_none()
            .w(px(if main { TOGGLE } else { SIDE }))
            .h(px(BAR - 2. * BAR_PAD))
            .rounded(corners)
            .cursor_pointer()
            .active(|s| s.opacity(0.84))
            .on_hover(track.on_hover())
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                native::haptic(if main {
                    Haptic::LevelChange
                } else {
                    Haptic::Generic
                })
            })
            .on_click(on_click)
            .when(!main, |d| {
                d.child(glass::knob(corners, true, Some(track.lift()), theme))
            })
            .child(face)
            .into_any_element()
    };

    let reset = tile(
        "timer-reset",
        Icon::RotateCcw,
        Box::new(on_model(&model, |m, cx| m.reset_timer(cx))),
    );
    let toggle = tile(
        "timer-toggle",
        if is_running { Icon::Pause } else { Icon::Play },
        Box::new(on_model(&model, |m, cx| m.toggle_timer(cx))),
    );
    let skip = tile(
        "timer-skip",
        Icon::Skip,
        Box::new(on_model(&model, |m, cx| m.skip_phase(cx))),
    );

    let controls = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .p(px(BAR_PAD))
        .rounded(around)
        .child(glass::pane("timer-controls", around, Cut::Panel, None, theme))
        .child(reset)
        .child(toggle)
        .child(skip);

    let music = playing.map(|playing| player::card(view, &playing, theme, window, cx));

    let chip = current_task.map(|title| {
        let mut side = |id: &'static str, glyph: Icon, on_click: ClickHandler| {
            let one = Symbol {
                glyph,
                size: 13.,
                room: CHIP_H - 8.,
                ink: theme.text_muted,
            };
            icon_button(id, one, theme, window, cx, on_click)
        };
        let done = side(
            "complete-current-task",
            Icon::Check,
            Box::new(on_model(&model, |m, cx| m.complete_current_task(cx))),
        );
        let clear = side(
            "clear-current-task",
            Icon::X,
            Box::new(on_model(&model, |m, cx| m.set_current_task(None, cx))),
        );
        let corners = radius::of(CHIP_H);
        div()
            .id("current-task-chip")
            .relative()
            .flex()
            .items_center()
            .h(px(CHIP_H))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(corners)
            .text_color(theme.text)
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .child(glass::pane("current-task", corners, Cut::Panel, None, theme))
            .child(symbol(Icon::Target, 15., true, false, theme).mr(px(7.)))
            .child(div().relative().max_w(px(360.)).mr(px(6.)).ellipsis_child(title))
            .child(done)
            .child(clear)
    });

    // Left out when it's empty, or there would be a gap above nothing.
    let has_below = chip.is_some() || music.is_some();
    let below = div()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .max_w(px(560.))
        .gap(px(8.))
        .children(chip.map(|chip| div().flex().justify_center().child(chip)))
        .children(music);

    div()
        .id("timer-page")
        .flex()
        .flex_col()
        .items_center()
        .size_full()
        .pl(px(room.left + SIDES))
        .pr(px(room.right + SIDES))
        .pb(px(10.))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .when(tide.is_none(), |d| d.justify_center())
                .flex_1()
                .w_full()
                .gap(px(main_gap))
                .pb(px(24.))
                .child(clock_block)
                .child(controls)
                .children(has_below.then_some(below)),
        )
        .child(day(
            &today,
            tide.as_ref(),
            (room.width - 2. * SIDES).min(560.),
            theme,
            window,
            cx,
        ))
        .into_any_element()
}

/// The middle of the title bar: a switch to pick the phase, then what's going on
/// and until when.
pub fn heading(view: &RootView, window: &mut Window, cx: &mut Context<RootView>) -> AnyElement {
    let theme = Theme::get(cx).clone();
    let model = view.model.clone();
    let (phase, running, left) = {
        let timer = &model.read(cx).timer;
        (timer.phase(), timer.is_running(), timer.remaining(Instant::now()))
    };
    // One leaves before the other comes.
    let underway = view.parts.underway.value;
    if underway < 0.5 {
        let phases = [Phase::Focus, Phase::ShortBreak, Phase::LongBreak]
            .into_iter()
            .map(|p| SegmentOption {
                label: p.label().into(),
                icon: None,
                selected: p == phase,
                on_click: Box::new(on_model(&model, move |m, cx| m.select_phase(p, cx))),
            })
            .collect();
        let switch = segmented("phase", true, &theme, window, cx, phases);
        return faded(1. - 2. * underway, switch.into_any_element()).into_any_element();
    }

    let what = div()
        .relative()
        .flex()
        .gap(px(5.))
        .pl(px(16.))
        .pr(px(10.))
        .font(tabular_font())
        .text_color(theme.text)
        .map(|d| {
            if running {
                d.child(
                    div()
                        .text_color(theme.text_muted)
                        .child(format!("{} até", phase.label())),
                )
                .child(ends_at(left))
            } else {
                d.child("Pausado")
            }
        });
    const TALL: f32 = 36.;
    let around = radius::of(TALL);
    let corners = around - px(4.);
    let track = hover_track("timer-extend", theme.reduce_motion, window, cx);
    let (muted, ink) = (theme.text_muted, theme.text);
    let extend = div()
        .id("timer-extend")
        .relative()
        .h(px(TALL - 8.))
        .rounded(corners)
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_hover(track.on_hover())
        .on_mouse_down(MouseButton::Left, |_, _, _| native::haptic(Haptic::Generic))
        .on_click(on_model(&model, |m, cx| {
            m.extend_timer(Duration::from_secs(5 * 60), cx)
        }))
        .child(glass::knob(corners, false, Some(track.lift()), &theme))
        .child(track.animate(
            div()
                .relative()
                .flex()
                .items_center()
                .h_full()
                .px(px(11.))
                .whitespace_nowrap(),
            210,
            ease_out_cubic,
            move |d, t| {
                d.text_color(mix_hsla(muted, ink, t.clamp(0., 1.)))
                    .child("+5 min")
            },
        ));
    let line = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(TALL))
        .pr(px(4.))
        .rounded(around)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(glass::pane("timer-status", around, Cut::Panel, None, &theme))
        .child(what)
        .child(extend);
    faded(2. * underway - 1., line.into_any_element()).into_any_element()
}

/// The scale on the right edge of the window, next to the page. It's there to
/// set how long a session will be, so it's gone while one is under way.
pub fn side_gauge(
    view: &RootView,
    height: f32,
    room: &Room,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Option<AnyElement> {
    let tide = view.tide.clone()?;
    let theme = Theme::get(cx).clone();
    let adjustable = {
        let timer = &view.model.read(cx).timer;
        timer.is_idle() && timer.phase() == Phase::Focus
    };
    let shown = view.parts.scale.value;
    let fits = room.width >= 360. && room.height >= 400.;
    (fits && shown > 0.01).then(|| {
        let tank = Tank::for_height(height);
        gauge::gauge(&tide, tank, adjustable, shown, &view.model, &theme, window, cx)
    })
}

/// The wall-clock time a countdown reaches zero.
fn ends_at(remaining: Duration) -> String {
    let end = chrono::Local::now() + remaining;
    end.format("%H:%M").to_string()
}
