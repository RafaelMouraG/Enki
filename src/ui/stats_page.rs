//! Stats: today, streaks, the last 7 days as tubes filling up, 26 weeks as
//! bubbles on a pond, recent focus sessions, manual logging and CSV export.

use std::time::Instant;

use chrono::{DateTime, Datelike, Duration as Days, Local, NaiveDate, Weekday};
use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Context, Div, Entity, FontWeight, Hsla,
    SharedString, Window,
};

use crate::{
    assets::Icon,
    state::Enki,
    store::{DayStat, SessionItem},
    theme::{radius, tabular_font, with_alpha, Theme},
    ui::{
        components::{
            button, card, count_up, icon, icon_sized, page_title, section_header, section_label,
            ButtonKind, StyledExt as _, SurfaceExt as _,
        },
        content_viewport,
        drops::drop,
        format_minutes, on_model, page_padding_x, pond,
        root::RootView,
        vessel::{paint_water, Fluid, Shape, WaterInk},
        week,
    },
};

const PAGE_MAX_W: f32 = 820.;

pub fn render(view: &mut RootView, window: &mut Window, cx: &mut Context<RootView>) -> AnyElement {
    let model = view.model.clone();
    let theme = Theme::get(cx).clone();
    let theme = &theme;
    let (stats, today_stat, today_date, goal, focus_minutes, recent_sessions, sidebar_open) = {
        let enki = model.read(cx);
        let stats = enki.stats.clone();
        let today_stat = stats.today();
        let today_date = stats
            .days
            .last()
            .map(|(d, _)| *d)
            .unwrap_or_else(|| Local::now().date_naive());
        (
            stats,
            today_stat,
            today_date,
            enki.settings.daily_goal.max(1),
            enki.settings.focus_minutes,
            enki.recent_sessions.clone(),
            enki.settings.sidebar_open,
        )
    };
    let (avail_w, _) = content_viewport(window, sidebar_open);
    let pad_x = page_padding_x(avail_w);
    let inner_w = avail_w.min(PAGE_MAX_W) - 2. * pad_x;

    let export_csv = {
        let model = model.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let dir = dirs::document_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let suggested = format!("enki-sessoes-{}.csv", Local::now().format("%Y-%m-%d"));
            let receiver = cx.prompt_for_new_path(&dir, Some(suggested.as_str()));
            let model = model.clone();
            cx.spawn(async move |cx| {
                let path = match receiver.await {
                    Ok(Ok(Some(path))) => path,
                    Ok(Ok(None)) | Err(_) => return,
                    Ok(Err(err)) => {
                        model
                            .update(cx, |m, cx| {
                                m.error = Some(format!("Erro ao escolher arquivo CSV: {err:#}"));
                                cx.notify();
                            })
                            .ok();
                        return;
                    }
                };
                let csv = match model.update(cx, |m, _| m.export_sessions_csv()) {
                    Ok(Ok(content)) => content,
                    Ok(Err(err)) => {
                        model
                            .update(cx, |m, cx| {
                                m.error =
                                    Some(format!("Não foi possível exportar o CSV: {err:#}"));
                                cx.notify();
                            })
                            .ok();
                        return;
                    }
                    Err(_) => return,
                };
                let write_res = cx
                    .background_executor()
                    .spawn(async move { std::fs::write(&path, csv) })
                    .await;
                if let Err(err) = write_res {
                    model
                        .update(cx, |m, cx| {
                            m.error = Some(format!("Não foi possível gravar o CSV: {err}"));
                            cx.notify();
                        })
                        .ok();
                }
            })
            .detach();
        }
    };

    let add_manual_btn = button(
        "stats-add-manual",
        "+ Registrar foco",
        ButtonKind::Secondary,
        theme,
        window,
        cx,
        on_model(&model, |m, cx| {
            let minutes = m.settings.focus_minutes;
            m.add_manual_session(minutes, cx);
        }),
    );
    let export_csv_btn = button(
        "stats-export-csv",
        "Exportar CSV",
        ButtonKind::Secondary,
        theme,
        window,
        cx,
        export_csv,
    );

    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(page_title(theme, "Estatísticas"))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(add_manual_btn)
                .child(export_csv_btn),
        );

    let week = stats.last(7);
    let week_seconds: u64 = week.iter().map(|(_, s)| s.focus_seconds).sum();
    let figure_size = if inner_w < 440. { 25. } else { 30. };
    let days_of = |count: f32| {
        let count = count.round() as u32;
        format!("{count} {}", if count == 1 { "dia" } else { "dias" })
    };
    let hint = |text: String| {
        div()
            .text_size(px(12.5))
            .line_height(px(17.))
            .text_color(theme.text_muted)
            .child(text)
            .into_any_element()
    };

    let water = today_water(
        today_stat.pomodoros as f32 / goal as f32,
        theme,
        window,
        cx,
    );
    let (glyph, color) = if today_stat.pomodoros >= goal {
        (Icon::Check, theme.text)
    } else {
        (Icon::Drop, theme.accent_text)
    };
    let t_today = tile("Hoje", glyph, color, Some(water), theme)
        .child(count_up(
            "stats-today",
            today_stat.pomodoros as f32,
            figure_size,
            theme,
            move |n| format!("{:.0} de {goal}", n.round()),
        ))
        .child(hint(match goal.saturating_sub(today_stat.pomodoros) {
            0 => "Meta do dia cumprida".to_string(),
            1 => "Falta 1 pomodoro".to_string(),
            left => format!("Faltam {left} pomodoros"),
        }));
    let t_focus = tile("Foco hoje", Icon::Clock, theme.rest, None, theme)
        .child(count_up(
            "stats-focus",
            today_stat.focus_seconds as f32,
            figure_size,
            theme,
            |seconds| format_minutes(seconds as u64),
        ))
        .child(hint(format!(
            "{} em 7 dias",
            format_minutes(week_seconds)
        )));
    let outline = with_alpha(theme.text, if theme.is_dark { 0.42 } else { 0.34 });
    let t_streak = tile("Sequência", Icon::Flame, gpui::rgb(0xf0954a).into(), None, theme)
        .child(count_up(
            "stats-streak",
            stats.streak as f32,
            figure_size,
            theme,
            days_of,
        ))
        // The last seven days, today last.
        .child(
            div()
                .flex()
                .items_center()
                .h(px(17.))
                .gap(px(3.))
                .children(week.iter().map(|(_, day)| {
                    let level = if day.pomodoros > 0 { 1. } else { 0. };
                    drop(14., level, theme.accent_text, outline)
                })),
        );
    let t_record = tile("Recorde", Icon::Trophy, gpui::rgb(0xf2c14e).into(), None, theme)
        .child(count_up(
            "stats-record",
            stats.best_streak as f32,
            figure_size,
            theme,
            days_of,
        ))
        .child(hint(match stats.best_streak.saturating_sub(stats.streak) {
            _ if stats.best_streak == 0 => "Comece hoje".to_string(),
            0 => "É a sequência atual".to_string(),
            1 => "Falta 1 dia para igualar".to_string(),
            left => format!("Faltam {left} dias para igualar"),
        }));
    let tiles: AnyElement = if inner_w >= 640. {
        div()
            .flex()
            .gap(px(12.))
            .child(t_today)
            .child(t_focus)
            .child(t_streak)
            .child(t_record)
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().gap(px(12.)).child(t_today).child(t_focus))
            .child(div().flex().gap(px(12.)).child(t_streak).child(t_record))
            .into_any_element()
    };

    let daily_avg = week_seconds / 7;
    let delta = week_delta_label(week_seconds, stats.prev_week_focus_seconds);
    let week_header = section_header(
        theme,
        "Últimos 7 dias",
        div()
            .flex()
            .gap(px(6.))
            .child(format!("Média de {}/dia", format_minutes(daily_avg)))
            .when_some(delta, |d, (label, positive)| {
                d.child("·").child(
                    div()
                        .when(positive, |d| {
                            d.text_color(theme.text).font_weight(FontWeight::MEDIUM)
                        })
                        .child(label),
                )
            }),
    );

    let goal_seconds = goal as u64 * focus_minutes as u64 * 60;
    let bars = week::week(
        week,
        goal_seconds,
        inner_w,
        theme,
        window,
        cx,
    );
    let heatmap = pond::pond(
        &stats.days,
        inner_w - 40.,
        theme,
        window,
        cx,
    );
    let active = stats.days.iter().filter(|(_, s)| s.focus_seconds > 0).count();
    let half_year: u64 = stats.days.iter().map(|(_, s)| s.focus_seconds).sum();
    let heatmap = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .px(px(20.))
        .pt(px(16.))
        .pb(px(12.))
        .child(div().flex().justify_center().child(heatmap))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(format!(
                    "{active} dias com foco · {} no total",
                    format_minutes(half_year)
                ))
                .child(pond::legend(theme)),
        );

    let sessions_subtitle = match stats.completion_rate() {
        Some(rate) => format!(
            "{} concluídas · {} parciais · {rate}%",
            stats.completed_focus, stats.skipped_focus
        ),
        None => "Histórico de foco".to_string(),
    };
    let sessions_header = section_header(theme, "Sessões recentes", sessions_subtitle);
    let sessions = recent_sessions_card(&recent_sessions, today_date, &model, theme);

    div()
        .id("stats-page")
        .size_full()
        .px(view.margin())
        .overflow_y_scroll()
        .track_scroll(&view.scroll)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .w_full()
                .max_w(px(PAGE_MAX_W))
                .mx_auto()
                .px(px(pad_x))
                .pt(px(24.))
                .pb(px(48.))
                .child(header)
                .child(tiles)
                .child(week_header)
                .child(card("stats-bars", theme).child(bars))
                .child(section_label(theme, "Últimos 6 meses"))
                .child(card("stats-heatmap", theme).child(heatmap))
                .child(sessions_header)
                .child(sessions),
        )
        .into_any_element()
}

/// A headline number on glass; children go below its label.
fn tile(
    label: &'static str,
    glyph: Icon,
    color: Hsla,
    behind: Option<AnyElement>,
    theme: &Theme,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(6.))
        .flex_1()
        .min_w_0()
        .px(px(16.))
        .pt(px(13.))
        .pb(px(14.))
        .rounded(radius::LG)
        .overflow_hidden()
        .surface(format!("stats-tile-{label}"), radius::LG, theme)
        .children(behind)
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(13.))
                .text_color(theme.text_muted)
                .child(label)
                .child(icon_sized(glyph, px(15.), color)),
        )
}

/// Fills the tile it's in with water, as far as the goal has been reached.
fn today_water(level: f32, theme: &Theme, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("stats-today-water", cx, |_, _| {
        (Fluid::empty(0.1), Instant::now())
    });
    let (moving, fluid) = state.update(cx, |(fluid, last), _| {
        let now = Instant::now();
        let dt = now.saturating_duration_since(*last).as_secs_f32();
        *last = now;
        if theme.reduce_motion {
            fluid.fill(level.min(1.));
            return (false, fluid.clone());
        }
        fluid.pour(level.min(1.));
        (fluid.step(dt.min(1. / 24.)), fluid.clone())
    });
    if moving {
        window.request_animation_frame();
    }
    let ink = WaterInk::new(theme).faded(if theme.is_dark { 0.55 } else { 0.5 });
    let corner = f32::from(radius::LG);
    let calm = theme.reduce_motion;
    div()
        .id("stats-today-water")
        .absolute()
        .inset_0()
        .on_hover(move |entered, _, cx| {
            if *entered && !calm {
                state.update(cx, |(fluid, _), cx| {
                    fluid.poke(48.);
                    cx.notify();
                });
            }
        })
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let shape = Shape {
                        bounds,
                        top: corner,
                        bottom: corner,
                    };
                    paint_water(shape, &fluid, ink, window);
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

fn recent_sessions_card(
    sessions: &[SessionItem],
    today: NaiveDate,
    model: &Entity<Enki>,
    theme: &Theme,
) -> AnyElement {
    if sessions.is_empty() {
        return card("stats-recent-sessions", theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .py(px(32.))
                    .px(px(16.))
                    .text_color(theme.text_faint)
                    .child(icon_sized(Icon::Clock, px(24.), theme.text_faint))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .child("Nenhuma sessão registrada ainda."),
                    ),
            )
            .into_any_element();
    }

    let hover_bg = theme.surface_hover;
    let danger = theme.danger;
    let outline = with_alpha(theme.text, if theme.is_dark { 0.42 } else { 0.34 });

    card("stats-recent-sessions", theme)
        .children(sessions.iter().enumerate().map(|(ix, session)| {
            let first = ix == 0;
            let id = session.id.clone();
            let group = SharedString::from(format!("session-{}", session.id));
            let del_group = SharedString::from(format!("session-del-{}", session.id));

            let title = session_label(session);
            let when = format_session_time(session.started_at, today);
            let duration = format_session_duration(session.seconds);

            let delete_btn = div()
                .id(SharedString::from(format!("del-session-{}", session.id)))
                .group(del_group.clone())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(26.))
                .rounded(radius::SM)
                .cursor_pointer()
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .hover(move |s| s.bg(hover_bg))
                .child(
                    icon(Icon::Trash)
                        .size(px(14.))
                        .text_color(theme.text_faint)
                        .group_hover(del_group, move |s| s.text_color(danger)),
                )
                .on_click(on_model(model, move |m, cx| m.delete_session(&id, cx)));

            div()
                .id(SharedString::from(format!("session-row-{}", session.id)))
                .group(group)
                .flex()
                .items_center()
                .gap(px(12.))
                .min_h(px(52.))
                .px(px(16.))
                .py(px(10.))
                .when(!first, |d| d.border_t_1().border_color(theme.border))
                // Full for a finished pomodoro, half full for a partial one.
                .child(drop(
                    20.,
                    if session.completed { 1. } else { 0.5 },
                    theme.accent_text,
                    outline,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if session.completed {
                                    theme.text
                                } else {
                                    theme.text_muted
                                })
                                .ellipsis_child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.text_faint)
                                .child(when),
                        ),
                )
                .when(!session.completed, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(with_alpha(theme.text_muted, 0.14))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child("Parcial"),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .font(tabular_font())
                        .text_color(theme.text_muted)
                        .child(duration),
                )
                .child(delete_btn)
        }))
        .into_any_element()
}

fn session_label(session: &SessionItem) -> String {
    let task = session
        .task_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let intention = session
        .intention
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (task, intention) {
        (Some(t), Some(i)) => format!("{t} · {i}"),
        (Some(t), None) => t.to_string(),
        (None, Some(i)) => i.to_string(),
        (None, None) => "Sessão de foco".to_string(),
    }
}

/// The value and the detail of a day's readout.
pub(super) fn day_detail(date: NaiveDate, stat: DayStat) -> (String, String) {
    let when = format!(
        "{}, {} {}",
        weekday_short(date.weekday()),
        date.day(),
        month_short(date.month())
    );
    if stat.focus_seconds == 0 {
        return ("Sem foco".to_string(), when);
    }
    let pomos = match stat.pomodoros {
        1 => "1 pomodoro".to_string(),
        n => format!("{n} pomodoros"),
    };
    (format_session_duration(stat.focus_seconds), format!("{when} · {pomos}"))
}

fn format_session_time(ts: i64, today: NaiveDate) -> String {
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return String::new();
    };
    let local = utc.with_timezone(&Local);
    let date = local.date_naive();
    let time = local.format("%H:%M");
    if date == today {
        format!("Hoje, {time}")
    } else if date == today - Days::days(1) {
        format!("Ontem, {time}")
    } else {
        format!("{} {}, {time}", date.day(), month_short(date.month()))
    }
}

fn format_session_duration(seconds: u64) -> String {
    if (1..60).contains(&seconds) {
        format!("{seconds} s")
    } else {
        format_minutes(seconds)
    }
}

/// Returns `(label, is_positive)` comparing current 7-day focus against previous 7 days.
fn week_delta_label(current: u64, previous: u64) -> Option<(String, bool)> {
    if previous == 0 {
        return (current > 0).then(|| ("novo ritmo vs. semana anterior".to_string(), true));
    }
    let pct = (((current as f64 - previous as f64) / previous as f64) * 100.0).round() as i64;
    match pct.cmp(&0) {
        std::cmp::Ordering::Greater => Some((format!("+{pct}% vs. semana anterior"), true)),
        std::cmp::Ordering::Less => Some((format!("{pct}% vs. semana anterior"), false)),
        std::cmp::Ordering::Equal => Some(("0% vs. semana anterior".to_string(), false)),
    }
}

pub(super) fn weekday_short(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "seg",
        Weekday::Tue => "ter",
        Weekday::Wed => "qua",
        Weekday::Thu => "qui",
        Weekday::Fri => "sex",
        Weekday::Sat => "sáb",
        Weekday::Sun => "dom",
    }
}

pub(super) fn month_short(month: u32) -> &'static str {
    [
        "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
    ][(month as usize).saturating_sub(1).min(11)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn day_detail_formatting() {
        let date = NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
        let detail = |focus_seconds, pomodoros| {
            let stat = DayStat {
                focus_seconds,
                pomodoros,
            };
            let (value, detail) = day_detail(date, stat);
            format!("{value} | {detail}")
        };
        assert_eq!(detail(100 * 60, 4), "1 h 40 min | qua, 14 out · 4 pomodoros");
        assert_eq!(detail(25 * 60, 1), "25 min | qua, 14 out · 1 pomodoro");
        assert_eq!(detail(0, 0), "Sem foco | qua, 14 out");
    }

    #[test]
    fn week_delta_formatting() {
        assert_eq!(week_delta_label(0, 0), None);
        assert_eq!(
            week_delta_label(1500, 0),
            Some(("novo ritmo vs. semana anterior".to_string(), true))
        );
        assert_eq!(
            week_delta_label(125, 100),
            Some(("+25% vs. semana anterior".to_string(), true))
        );
        assert_eq!(
            week_delta_label(80, 100),
            Some(("-20% vs. semana anterior".to_string(), false))
        );
        assert_eq!(
            week_delta_label(100, 100),
            Some(("0% vs. semana anterior".to_string(), false))
        );
    }

    #[test]
    fn session_time_formatting() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
        let ts = |d: NaiveDate, h: u32, m: u32| {
            Local
                .from_local_datetime(&d.and_hms_opt(h, m, 0).unwrap())
                .unwrap()
                .timestamp()
        };
        assert_eq!(format_session_time(ts(today, 14, 20), today), "Hoje, 14:20");
        assert_eq!(
            format_session_time(ts(today - Days::days(1), 9, 15), today),
            "Ontem, 09:15"
        );
        assert_eq!(
            format_session_time(ts(today - Days::days(2), 16, 0), today),
            "12 out, 16:00"
        );
    }
}
