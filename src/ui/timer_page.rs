//! The main screen: clock, controls, the music player and the day so far. The
//! clock is part of the water scene; without it, it's a ring. Before a session
//! the title bar picks the phase and a scale on the side sets its length; both
//! make way for the time it ends once it's under way.

use std::time::{Duration, Instant};

use gpui::{
    div, ease_in_out, prelude::*, px, Animation, AnimationExt as _, AnyElement, App, Context,
    FontWeight, MouseButton, SharedString, Window,
};

use crate::{
    assets::Icon,
    native::{self, Haptic},
    scene::{clock_width, Day, Tank},
    theme::{clock_font, mix_hsla, tabular_font, with_alpha, Theme},
    timer::Phase,
    ui::{
        components::{
            ease_out_cubic, glass, glass_shadow, glass_styled, hover_track, icon, icon_sized,
            liquid_highlights, segmented, ClickHandler, SegmentOption, StyledExt as _,
        },
        day::{self, day, Today},
        gauge, on_model, player,
        ring::ring,
        root::{faded, RootView, TITLEBAR_HEIGHT},
        Room, Wish,
    },
};

const RING: f32 = 300.;
const PLAYER_RADIUS: gpui::Pixels = px(18.);
const CONTROLS_H: f32 = 64.;
const CHIP_H: f32 = 30.;
const PLAYER_H: f32 = 60.;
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
        has_wallpaper,
        current_task,
        now_playing,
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
            enki.wallpaper.is_some(),
            enki.current_task_title().map(str::to_string),
            enki.now_playing.clone(),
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
        let extras = [(current_task.is_some(), CHIP_H), (now_playing.is_some(), PLAYER_H)];
        let mut used = main_gap + CONTROLS_H + 24. + day::HEIGHT + 10.;
        let mut gap = main_gap;
        for (_, height) in extras.into_iter().filter(|(shown, _)| *shown) {
            used += gap + height;
            gap = 8.;
        }
        used
    };
    let color = theme.phase_color(phase.is_break());
    let liquid = theme.liquid();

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

    let mut round = |id: &'static str,
                     glyph: Icon,
                     size: f32,
                     primary: bool,
                     on_click: ClickHandler|
     -> AnyElement {
        let track = hover_track(id, theme.reduce_motion, window, cx);
        let is_dark = theme.is_dark;
        let r = px(size / 2.);
        let (bg, fg, hover_bg) = if primary {
            (
                theme.primary_button,
                theme.primary_button_fg,
                mix_hsla(
                    theme.primary_button,
                    if is_dark { gpui::white() } else { gpui::black() },
                    0.12,
                ),
            )
        } else {
            (
                with_alpha(gpui::white(), if is_dark { 0.075 } else { 0.62 }),
                theme.text,
                with_alpha(gpui::white(), if is_dark { 0.16 } else { 0.86 }),
            )
        };
        let glassy = liquid && !primary;
        let border_rest = if primary {
            with_alpha(gpui::white(), if is_dark { 0.25 } else { 0.12 })
        } else if is_dark {
            with_alpha(gpui::white(), 0.16)
        } else {
            with_alpha(gpui::black(), 0.1)
        };
        let border_hover = if primary {
            with_alpha(gpui::white(), if is_dark { 0.55 } else { 0.28 })
        } else if is_dark {
            with_alpha(gpui::white(), 0.38)
        } else {
            with_alpha(gpui::black(), 0.18)
        };
        let icon_size = px(if primary { 22. } else { 17. });

        // Visual-only hover layer inside a stationary outer button:
        // rock-steady glass/icon (zero jitter) and reliable single-click hitbox.
        let visual = track.animate(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .rounded_full()
                .border_1(),
            230,
            ease_out_cubic,
            move |d, t| {
                let tc = t.clamp(0.0, 1.0);
                d.map(|d| {
                    if glassy {
                        d.bg(with_alpha(
                            gpui::white(),
                            if is_dark {
                                0.03 + 0.12 * tc
                            } else {
                                0.22 + 0.36 * tc
                            },
                        ))
                    } else {
                        d.bg(mix_hsla(bg, hover_bg, tc))
                    }
                })
                .border_color(mix_hsla(border_rest, border_hover, tc))
                .shadow(glass_shadow(is_dark, if primary { 0.55 } else { 0.28 }, tc))
                .when(!primary || is_dark, |d| {
                    d.child(liquid_highlights(
                        r,
                        is_dark,
                        if primary { 0.3 } else { 0.85 },
                        tc,
                    ))
                })
                .child(div().relative().child(icon_sized(glyph, icon_size, fg)))
            },
        );

        div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .cursor_pointer()
            .active(|s| s.opacity(0.84))
            .on_hover(track.on_hover())
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                native::haptic(if primary {
                    Haptic::LevelChange
                } else {
                    Haptic::Generic
                })
            })
            .on_click(on_click)
            .when(glassy, |d| d.child(glass_styled(id, r, true, theme)))
            .child(visual)
            .into_any_element()
    };

    let reset_btn = round(
        "timer-reset",
        Icon::RotateCcw,
        46.,
        false,
        Box::new(on_model(&model, |m, cx| m.reset_timer(cx))),
    );
    let toggle_btn = round(
        "timer-toggle",
        if is_running { Icon::Pause } else { Icon::Play },
        64.,
        true,
        Box::new(on_model(&model, |m, cx| m.toggle_timer(cx))),
    );
    let skip_btn = round(
        "timer-skip",
        Icon::Skip,
        46.,
        false,
        Box::new(on_model(&model, |m, cx| m.skip_phase(cx))),
    );

    let controls = div()
        .flex()
        .items_center()
        .gap(px(20.))
        .child(reset_btn)
        .child(toggle_btn)
        .child(skip_btn);

    let player_card = now_playing.as_ref().map(|np| {
        let row = player::contents(np, &model, theme, true, window, cx)
            .relative()
            .h_full()
            .pl(px(8.))
            .pr(px(10.));
        div()
            .relative()
            .flex_none()
            .min_w(px(300.))
            .max_w_full()
            .h(px(PLAYER_H))
            .rounded(PLAYER_RADIUS)
            .map(|d| {
                if liquid {
                    d.child(glass("player", PLAYER_RADIUS, theme))
                } else {
                    d.bg(if has_wallpaper {
                        with_alpha(theme.surface, 0.86)
                    } else {
                        theme.surface
                    })
                    .border_1()
                    .border_color(theme.border_strong)
                    .shadow(theme.card_shadow())
                }
            })
            .child(row)
    });

    // The accent is also the water's color, so it can't be the chip's there.
    let wet = tide.is_some();
    let chip_ink = if wet { theme.text } else { theme.accent_text };
    // Left out when it's empty, or there would be a gap above nothing.
    let has_below = current_task.is_some() || player_card.is_some();
    let below = div()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .max_w(px(560.))
        .gap(px(8.))
        .when_some(current_task, |d, title| {
            d.child(
                div().flex().justify_center().child(
                    div()
                        .id("current-task-chip")
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(CHIP_H))
                        .pl(px(10.))
                        .pr(px(6.))
                        .rounded_full()
                        .map(|d| match (wet, liquid) {
                            (true, true) => {
                                d.child(glass_styled("current-task", px(15.), true, theme))
                            }
                            (true, false) => d.bg(with_alpha(theme.surface, 0.8)),
                            _ => d.bg(theme.accent_soft),
                        })
                        .text_color(chip_ink)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            div()
                                .relative()
                                .child(icon(Icon::Target).size(px(13.)).text_color(chip_ink)),
                        )
                        .child(div().relative().max_w(px(360.)).ellipsis_child(title))
                        .child(
                            div()
                                .id("complete-current-task")
                                .relative()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.7))
                                .on_mouse_down(MouseButton::Left, |_, _, _| {
                                    native::haptic(Haptic::Generic)
                                })
                                .child(
                                    icon(Icon::Check).size(px(12.)).text_color(chip_ink),
                                )
                                .on_click(on_model(&model, |m, cx| m.complete_current_task(cx))),
                        )
                        .child(
                            div()
                                .id("clear-current-task")
                                .relative()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.7))
                                .child(icon(Icon::X).size(px(12.)).text_color(chip_ink))
                                .on_click(on_model(&model, |m, cx| m.set_current_task(None, cx))),
                        ),
                ),
            )
        })
        .children(player_card);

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
        let switch = segmented("phase", &theme, window, cx, phases);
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
    let track = hover_track("timer-extend", theme.reduce_motion, window, cx);
    let (muted, ink) = (theme.text_muted, theme.text);
    let hover_bg = with_alpha(gpui::white(), if theme.is_dark { 0.09 } else { 0.45 });
    let extend = div()
        .id("timer-extend")
        .relative()
        .h(px(28.))
        .rounded_full()
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_hover(track.on_hover())
        .on_mouse_down(MouseButton::Left, |_, _, _| native::haptic(Haptic::Generic))
        .on_click(on_model(&model, |m, cx| {
            m.extend_timer(Duration::from_secs(5 * 60), cx)
        }))
        .child(track.animate(
            div()
                .flex()
                .items_center()
                .h_full()
                .px(px(12.))
                .rounded_full()
                .whitespace_nowrap(),
            210,
            ease_out_cubic,
            move |d, t| {
                let t = t.clamp(0., 1.);
                d.bg(mix_hsla(with_alpha(hover_bg, 0.), hover_bg, t))
                    .text_color(mix_hsla(muted, ink, t))
                    .child("+5 min")
            },
        ));
    let line = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(36.))
        .pr(px(4.))
        .rounded_full()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .map(|d| {
            if theme.liquid() {
                d.child(glass_styled("timer-status", px(18.), true, &theme))
            } else {
                d.bg(with_alpha(theme.surface, if theme.is_dark { 0.7 } else { 0.85 }))
                    .border_1()
                    .border_color(theme.border)
            }
        })
        .child(what)
        .child(div().relative().w(px(1.)).h(px(14.)).bg(theme.border_strong))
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
