//! The main screen: phase switcher, clock, controls and the music player. The
//! clock is part of the water scene; without it, it's a ring.

use std::time::{Duration, Instant};

use gpui::{
    div, ease_in_out, prelude::*, px, Animation, AnimationExt as _, AnyElement, Context, Focusable,
    FontWeight, MouseButton, SharedString, Window,
};

use crate::{
    assets::Icon,
    native::{self, Haptic},
    scene::{clock_width, Tank},
    theme::{clock_font, mix_hsla, tabular_font, with_alpha, Theme},
    timer::Phase,
    ui::{
        components::{
            ease_out_cubic, glass, glass_shadow, glass_styled, hover_track, icon, icon_sized,
            liquid_highlights, segmented, ClickHandler, SegmentOption, StyledExt as _,
            SurfaceExt as _,
        },
        content_viewport,
        drops::{drop, drops},
        format_minutes, gauge, on_model, page_padding_x, player,
        ring::ring,
        root::{RootView, TITLEBAR_HEIGHT},
    },
};

const RING: f32 = 300.;
const PLAYER_RADIUS: gpui::Pixels = px(18.);

pub fn render(view: &mut RootView, window: &mut Window, cx: &mut Context<RootView>) -> AnyElement {
    let intention_focused = view.intention_input.focus_handle(cx).is_focused(window);
    let model = view.model.clone();
    let theme = Theme::get(cx).clone();
    let theme = &theme;
    let now = Instant::now();
    let (
        phase,
        is_running,
        is_paused,
        is_idle,
        progress,
        clock_text,
        phase_caption,
        reduce_motion,
        has_wallpaper,
        current_task,
        has_intention,
        now_playing,
        today,
        streak,
        goal,
        sidebar_open,
        cycle,
        ends_in,
    ) = {
        let enki = model.read(cx);
        let timer = &enki.timer;
        (
            timer.phase(),
            timer.is_running(),
            timer.is_paused(),
            timer.is_idle(),
            timer.progress(now),
            enki.clock_text(),
            enki.phase_caption(),
            enki.settings.reduce_motion,
            enki.wallpaper.is_some(),
            enki.current_task_title().map(str::to_string),
            !enki.intention.trim().is_empty(),
            enki.now_playing.clone(),
            enki.stats.today(),
            enki.stats.streak,
            enki.settings.daily_goal.max(1),
            enki.settings.sidebar_open,
            (timer.cycle_position(), timer.cycle_length()),
            timer.remaining(now),
        )
    };
    let tide = view.tide.clone();
    let (avail_w, avail_h) = content_viewport(window, sidebar_open);
    let pad_x = page_padding_x(avail_w);
    let ring_size = if avail_h < 600. || avail_w < 440. {
        (avail_h * 0.44)
            .min(avail_w - 2. * pad_x - 16.)
            .clamp(200., RING)
    } else {
        RING
    };
    let clock_font_size = (ring_size * (76. / RING)).round();
    let clock_line_height = (ring_size * (84. / RING)).round();
    let main_gap = if avail_h < 580. { 16. } else { 28. };
    let color = theme.phase_color(phase.is_break());
    let liquid = theme.liquid();

    let phases = [Phase::Focus, Phase::ShortBreak, Phase::LongBreak]
        .into_iter()
        .map(|p| SegmentOption {
            label: p.label().into(),
            icon: None,
            selected: p == phase,
            on_click: Box::new(on_model(&model, move |m, cx| m.select_phase(p, cx))),
        })
        .collect();
    let phase_bar = segmented("phase", theme, window, cx, phases);

    let status = if is_running {
        phase_caption
    } else if is_paused {
        "Pausado".to_string()
    } else {
        match phase {
            Phase::Focus => phase_caption,
            _ => format!("{} · pronta", phase.label()),
        }
    };

    let clock_block: AnyElement = match &tide {
        Some(tide) => {
            // The scene draws the digits; this only keeps their place.
            let long = clock_text.matches(':').count() > 1;
            let cap = (avail_w * 0.185).min(avail_h * 0.235).clamp(60., 230.)
                * if long { 0.68 } else { 1. };
            let width = clock_width(&clock_text) * cap;
            let done = cycle.0 as f32 - if phase == Phase::Focus { 1. } else { 0. };
            let poured = if phase == Phase::Focus { progress } else { 0. };
            let drop_color = if phase.is_break() {
                theme.rest
            } else {
                theme.accent_text
            };
            let status = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(9.))
                .h(px(32.))
                .px(px(13.))
                .rounded_full()
                .map(|d| {
                    if liquid {
                        d.child(glass_styled("timer-status", px(16.), true, theme))
                    } else {
                        d.bg(with_alpha(theme.surface, 0.8))
                    }
                })
                .when(cycle.1 <= 8, |d| {
                    d.child(drops(cycle.1, done + poured, 14., drop_color, theme))
                })
                .child(
                    div()
                        .relative()
                        .text_size(px(13.))
                        .font(tabular_font())
                        .text_color(theme.text)
                        .child(status),
                )
                .when(is_running, |d| {
                    d.child(
                        div()
                            .relative()
                            .text_size(px(13.))
                            .font(tabular_font())
                            .text_color(theme.text_muted)
                            .child(format!("até {}", ends_at(ends_in))),
                    )
                });
            // Low enough that the usual lengths have water at the digits' feet.
            let used = 2. * 12. + 36. + cap * 1.16 + 14. + 32. + 104. + 34. + 52.
                + 3. * main_gap
                + if now_playing.is_some() { 68. } else { 0. };
            let window_h = avail_h + TITLEBAR_HEIGHT;
            let wish = window_h * 0.44 - cap * 0.58 - TITLEBAR_HEIGHT - 12. - 36. - main_gap;
            let drop_by = wish.min(avail_h - used).max(0.);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .gap(px(14.))
                .pt(px(drop_by))
                .child(
                    div()
                        .flex_none()
                        .w(px(width))
                        .h(px(cap * 1.16))
                        .child(tide.digits(&clock_text, cap, theme)),
                )
                .child(status)
                .into_any_element()
        }
        None => {
            let clock = div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(clock_font_size))
                        .line_height(px(clock_line_height))
                        .font(clock_font(FontWeight::LIGHT))
                        .text_color(theme.text)
                        .child(clock_text),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(if is_paused {
                            theme.text_faint
                        } else {
                            theme.text_muted
                        })
                        .child(status),
                );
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

    let extend_button = (!is_idle).then(|| {
        let track = hover_track("timer-extend", theme.reduce_motion, window, cx);
        let is_dark = theme.is_dark;
        let rest_bg = if liquid {
            with_alpha(gpui::white(), if is_dark { 0.04 } else { 0.28 })
        } else {
            with_alpha(gpui::white(), if is_dark { 0.08 } else { 0.65 })
        };
        let hover_bg = if liquid {
            with_alpha(gpui::white(), if is_dark { 0.14 } else { 0.58 })
        } else {
            with_alpha(gpui::white(), if is_dark { 0.16 } else { 0.88 })
        };
        let rest_border = with_alpha(
            if is_dark {
                gpui::white()
            } else {
                gpui::black()
            },
            if is_dark { 0.16 } else { 0.1 },
        );
        let hover_border = with_alpha(
            if is_dark {
                gpui::white()
            } else {
                gpui::black()
            },
            if is_dark { 0.36 } else { 0.18 },
        );
        let muted = theme.text_muted;
        let text_color = theme.text;

        let visual = track.animate(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .h_full()
                .px(px(14.))
                .rounded_full()
                .border_1()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM),
            230,
            ease_out_cubic,
            move |d, t| {
                let tc = t.clamp(0.0, 1.0);
                d.bg(mix_hsla(rest_bg, hover_bg, tc))
                    .border_color(mix_hsla(rest_border, hover_border, tc))
                    .text_color(mix_hsla(muted, text_color, tc))
                    .shadow(glass_shadow(is_dark, 0.25, tc))
                    .child(liquid_highlights(px(15.), is_dark, 0.85, tc))
                    .child(div().relative().child("+5 min"))
            },
        );

        div()
            .id("timer-extend")
            .relative()
            .flex()
            .h(px(30.))
            .rounded_full()
            .cursor_pointer()
            .active(|s| s.opacity(0.84))
            .on_hover(track.on_hover())
            .on_mouse_down(MouseButton::Left, |_, _, _| native::haptic(Haptic::Generic))
            .on_click(on_model(&model, |m, cx| {
                m.extend_timer(Duration::from_secs(5 * 60), cx)
            }))
            .when(liquid, |d| {
                d.child(glass_styled("timer-extend", px(15.), true, theme))
            })
            .child(visual)
            .into_any_element()
    });

    let controls_block = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(controls)
        .child(
            div()
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .children(extend_button),
        );

    // The current task (or a quick focus intention) and, when something is playing, the player.
    let player_card = now_playing.as_ref().map(|np| {
        let row = player::contents(np, &model, theme, true, window, cx)
            .relative()
            .size_full()
            .pl(px(8.))
            .pr(px(10.));
        div()
            .relative()
            .h(px(60.))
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

    let intention_chip = (current_task.is_none() && phase == Phase::Focus).then(|| {
        let input = view.intention_input.clone();
        let clear_input = input.clone();
        let clear_model = model.clone();
        div().flex().justify_center().child(
            div()
                .id("session-intention")
                .relative()
                .flex()
                .items_center()
                .gap(px(8.))
                .w_full()
                .max_w(px(320.))
                .h(px(34.))
                .px(px(12.))
                .rounded_full()
                .map(|d| {
                    if liquid {
                        d.child(glass_styled("session-intention", px(17.), true, theme))
                    } else {
                        d.bg(if has_wallpaper {
                            with_alpha(theme.surface, 0.8)
                        } else {
                            theme.surface
                        })
                    }
                })
                .border_1()
                .border_color(if intention_focused {
                    theme.accent
                } else if liquid {
                    gpui::transparent_black()
                } else {
                    theme.border
                })
                .text_size(px(13.))
                .text_color(theme.text)
                .child(
                    icon(Icon::Target)
                        .size(px(13.))
                        .text_color(if intention_focused || has_intention {
                            theme.accent_text
                        } else {
                            theme.text_faint
                        }),
                )
                .child(input)
                .when(has_intention, |d| {
                    d.child(
                        div()
                            .id("clear-intention")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.7))
                            .child(icon(Icon::X).size(px(12.)).text_color(theme.text_muted))
                            .on_click(move |_, _, cx| {
                                clear_input.update(cx, |i, cx| i.clear(cx));
                                clear_model.update(cx, |m, cx| m.set_intention(String::new(), cx));
                            }),
                    )
                }),
        )
    });
    // The accent is also the water's color, so it can't be the chip's there.
    let wet = tide.is_some();
    let chip_ink = if wet { theme.text } else { theme.accent_text };
    let below = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(560.))
        .gap(px(8.))
        .children(intention_chip)
        .when_some(current_task, |d, title| {
            d.child(
                div().flex().justify_center().child(
                    div()
                        .id("current-task-chip")
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(if wet { 30. } else { 26. }))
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

    let goal_progress = today.pomodoros as f32 / goal as f32;
    let narrow = avail_w - 2. * pad_x < 420.;
    let status_bar = div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .w_full()
        .max_w(px(560.))
        .min_h(px(36.))
        .map(|d| {
            // Straight on the water it would get lost in the light.
            match (tide.is_some(), liquid) {
                (true, true) => d
                    .relative()
                    .px(px(16.))
                    .child(glass_styled("timer-footer", px(18.), true, theme)),
                (true, false) => d
                    .px(px(16.))
                    .rounded(px(18.))
                    .surface("timer-footer", px(18.), theme),
                (false, _) => d.px(px(4.)),
            }
        })
        .text_size(px(12.5))
        .text_color(theme.text_muted)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(16.))
                .gap_y(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon_sized(Icon::Clock, px(13.), theme.text_faint))
                        .child(format!(
                            "{} {}",
                            format_minutes(today.focus_seconds),
                            if narrow { "hoje" } else { "de foco hoje" }
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon_sized(Icon::Flame, px(13.), theme.text_faint))
                        .child(match streak {
                            0 if narrow => "0 dias".to_string(),
                            0 => "Sem sequência".to_string(),
                            1 if narrow => "1 dia".to_string(),
                            n if narrow => format!("{n} dias"),
                            1 => "1 dia seguido".to_string(),
                            n => format!("{n} dias seguidos"),
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(drop(
                    15.,
                    goal_progress,
                    theme.accent_text,
                    theme.text_faint,
                ))
                .child(format!("{}/{goal} pomodoros", today.pomodoros)),
        );

    div()
        .id("timer-page")
        .flex()
        .flex_col()
        .items_center()
        .size_full()
        .px(px(pad_x))
        .pb(px(16.))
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
                .py(px(12.))
                .child(phase_bar)
                .child(clock_block)
                .child(controls_block)
                .child(below),
        )
        .child(status_bar)
        .into_any_element()
}

/// The scale on the right edge of the window, next to the page.
pub fn side_gauge(
    view: &RootView,
    height: f32,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Option<AnyElement> {
    let tide = view.tide.clone()?;
    let theme = Theme::get(cx).clone();
    let (sidebar_open, adjustable) = {
        let enki = view.model.read(cx);
        let ready = enki.timer.is_idle() && enki.timer.phase() == Phase::Focus;
        (enki.settings.sidebar_open, ready)
    };
    let (avail_w, avail_h) = content_viewport(window, sidebar_open);
    (avail_w >= 460. && avail_h >= 400.).then(|| {
        let tank = Tank::for_height(height);
        gauge::gauge(&tide, tank, adjustable, &view.model, &theme, window, cx)
    })
}

/// The wall-clock time a countdown reaches zero.
fn ends_at(remaining: Duration) -> String {
    let end = chrono::Local::now() + remaining;
    end.format("%H:%M").to_string()
}
