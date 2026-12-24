//! Focus Wrapped: most-listened tracks and artists by period.

use std::path::PathBuf;

use gpui::{
    div, img, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, App, Context, Div,
    FontWeight, Hsla, ImageSource, ObjectFit, Window,
};

use crate::{
    assets::Icon,
    store::{MusicWrapped, TopArtist, TopTrack, WrappedPeriod},
    theme::{display_font, radius, tabular_font, with_alpha, Theme},
    ui::{
        components::{
            button, card, count_up, icon_sized, page_title, section_label, segmented, ButtonKind,
            SegmentOption, StyledExt as _, SurfaceExt as _,
        },
        content_viewport, format_minutes, on_model, page_padding_x,
        root::RootView,
        vinyl,
    },
};

const PAGE_MAX_W: f32 = 820.;
/// Below this the poster shrinks and its numbers go two by two.
const COMPACT_W: f32 = 560.;

pub fn render(view: &mut RootView, window: &mut Window, cx: &mut Context<RootView>) -> AnyElement {
    let model = view.model.clone();
    let mut theme = Theme::get(cx).clone();
    if let Some(cover) = model.read(cx).cover.as_ref().filter(|_| theme.scene) {
        // In the colors of the cover, like the water behind the page.
        theme = theme.around(cover.tint);
    }
    let (wrapped, period, focus_only, tracking_enabled, sidebar_open) = {
        let enki = model.read(cx);
        (
            enki.wrapped.clone(),
            enki.wrapped_period,
            enki.wrapped_focus_only,
            enki.settings.now_playing && enki.settings.track_music,
            enki.settings.sidebar_open,
        )
    };
    let (avail_w, _) = content_viewport(window, sidebar_open);
    let pad_x = page_padding_x(avail_w);
    let inner_w = avail_w.min(PAGE_MAX_W) - 2. * pad_x;

    let period_switcher = segmented(
        "wrapped-period",
        &theme,
        window,
        cx,
        WrappedPeriod::ALL
            .into_iter()
            .map(|p| SegmentOption {
                label: p.label().into(),
                icon: None,
                selected: p == period,
                on_click: Box::new(on_model(&model, move |m, cx| m.set_wrapped_period(p, cx))),
            })
            .collect(),
    );

    let scope_switcher = segmented(
        "wrapped-scope",
        &theme,
        window,
        cx,
        vec![
            SegmentOption {
                label: "Só em foco".into(),
                icon: None,
                selected: focus_only,
                on_click: Box::new(on_model(&model, |m, cx| {
                    m.set_wrapped_focus_only(true, cx)
                })),
            },
            SegmentOption {
                label: "Tudo".into(),
                icon: None,
                selected: !focus_only,
                on_click: Box::new(on_model(&model, |m, cx| {
                    m.set_wrapped_focus_only(false, cx)
                })),
            },
        ],
    );

    let filters = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(period_switcher)
        .child(scope_switcher);

    let body: Vec<AnyElement> = if wrapped.total_plays == 0 {
        let subtitle = if !tracking_enabled {
            "Ative \"Música tocando agora\" e \"Histórico de música\" para montar seu Wrapped de Foco."
        } else if focus_only {
            "Ouça Spotify ou Apple Music enquanto o timer de foco estiver rodando. Faixas tocadas por pelo menos 20s aparecem aqui."
        } else {
            "Nenhuma música registrada neste período ainda. Faixas tocadas por pelo menos 20s com o Enki aberto aparecem aqui."
        };
        let enable_btn = (!tracking_enabled).then(|| {
            button(
                "wrapped-enable-tracking",
                "Ativar rastreamento de música",
                ButtonKind::Secondary,
                &theme,
                window,
                cx,
                on_model(&model, |m, cx| {
                    m.update_settings(cx, |s| {
                        s.now_playing = true;
                        s.track_music = true;
                    });
                }),
            )
        });
        let when = match period {
            WrappedPeriod::Week => "nos últimos 7 dias",
            WrappedPeriod::Month => "neste mês",
            WrappedPeriod::Year => "neste ano",
            WrappedPeriod::All => "por enquanto",
        };
        // Next to the record if there's room.
        let (beside, below) = if inner_w < COMPACT_W {
            (None, enable_btn)
        } else {
            (enable_btn, None)
        };
        let blank = Poster {
            art: None,
            badge: "Trilha do seu foco".to_string(),
            headline: format!("Nada {when}"),
            about: vec![subtitle.to_string()],
            action: beside,
        };
        let poster = blank.render(inner_w, &theme, window, cx);
        vec![hero_card(inner_w, &theme)
            .child(poster)
            .children(below.map(|button| div().flex().child(button)))
            .into_any_element()]
    } else {
        let hero = wrapped_hero(&wrapped, period, focus_only, inner_w, &theme, window, cx);

        let two_cols = inner_w >= 620.;
        // The rows are measured more than once. Without a definite width, one
        // long title leaves every bar empty.
        let column = if two_cols { (inner_w - 16.) / 2. } else { inner_w };
        let tracks_card = div()
            .flex()
            .flex_col()
            .w(px(column))
            .min_w_0()
            .child(section_label(&theme, "Top músicas"))
            .child(top_tracks_card(&wrapped.top_tracks, &theme));

        let artists_card = div()
            .flex()
            .flex_col()
            .w(px(column))
            .min_w_0()
            .child(section_label(&theme, "Top artistas"))
            .child(top_artists_card(&wrapped.top_artists, &theme));

        let rankings = div()
            .flex()
            .when(!two_cols, |d| d.flex_col())
            .gap(px(16.))
            .child(tracks_card)
            .child(artists_card)
            .into_any_element();

        let focus_pct = if wrapped.total_seconds > 0 {
            ((wrapped.focus_seconds as f64 * 100.0) / wrapped.total_seconds as f64).round() as u32
        } else {
            0
        };
        let footer_text = match (focus_only, wrapped.top_player.as_deref()) {
            (true, Some(player)) => format!(
                "Mostrando apenas músicas ouvidas durante sessões de foco · Player favorito: {player}"
            ),
            (true, None) => "Mostrando apenas músicas ouvidas durante sessões de foco.".to_string(),
            (false, Some(player)) => format!(
                "{focus_pct}% do tempo ouvido foi durante sessões de foco · Player favorito: {player}"
            ),
            (false, None) => format!("{focus_pct}% do tempo ouvido foi durante sessões de foco."),
        };
        let footer = div()
            .px(px(4.))
            .text_size(px(12.5))
            .text_color(theme.text_faint)
            .child(footer_text)
            .into_any_element();

        vec![hero, rankings, footer]
    };

    div()
        .id("wrapped-page")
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
                .child(page_title(&theme, "Wrapped"))
                .child(filters)
                .children(body),
        )
        .into_any_element()
}

/// The poster on top: the record, whose it is, and the period in numbers.
#[allow(clippy::too_many_arguments)]
fn wrapped_hero(
    wrapped: &MusicWrapped,
    period: WrappedPeriod,
    focus_only: bool,
    inner_w: f32,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let top_track = wrapped.top_tracks.first();
    let top_artist = wrapped.top_artists.first();

    let headline = top_artist
        .map(|a| a.artist.clone())
        .or_else(|| top_track.map(|t| t.title.clone()))
        .unwrap_or_else(|| "Sua trilha sonora".to_string());
    let about: Vec<String> = [
        top_artist.map(|a| format!("Artista nº 1, com {}", format_listen_time(a.seconds))),
        top_track.map(|t| match top_artist {
            // Someone else's song says whose it is.
            Some(a) if !t.artist.is_empty() && !t.artist.eq_ignore_ascii_case(&a.artist) => {
                format!("Música nº 1: {}, de {}", t.title, t.artist)
            }
            _ => format!("Música nº 1: {}", t.title),
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    let badge = if focus_only {
        format!("Trilha do seu foco · {}", period.title().to_lowercase())
    } else {
        format!("Sua trilha · {}", period.title().to_lowercase())
    };

    let poster = Poster {
        art: wrapped.cover().map(str::to_string),
        badge,
        headline,
        about,
        action: None,
    }
    .render(inner_w, theme, window, cx);

    let compact = inner_w < COMPACT_W;
    let size = if compact { 22. } else { 27. };
    let count = |n: f32| format!("{:.0}", n.round());
    let number = |id: &'static str, value: f32, format: fn(f32) -> String, label: &'static str| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(1.))
            .child(count_up(id, value, size, theme, format))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .ellipsis_child(label),
            )
    };
    let numbers = [
        number(
            "wrapped-time",
            wrapped.total_seconds as f32,
            |seconds| format_listen_time(seconds as u64),
            "ouvindo",
        ),
        number("wrapped-plays", wrapped.total_plays as f32, count, "reproduções"),
        number("wrapped-artists", wrapped.distinct_artists as f32, count, "artistas"),
        number("wrapped-tracks", wrapped.distinct_tracks as f32, count, "músicas"),
    ];
    // Side by side with hairlines in between, or two by two.
    let row = |numbers: Vec<Div>| {
        div()
            .flex()
            .children(numbers.into_iter().enumerate().map(|(ix, number)| {
                number.when(ix > 0, |d| {
                    d.border_l_1().border_color(theme.border_strong).pl(px(16.))
                })
            }))
    };
    let numbers = if compact {
        let mut left = Vec::from(numbers);
        let right = left.split_off(2);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(row(left))
            .child(row(right))
    } else {
        row(numbers.into())
    };

    hero_card(inner_w, theme)
        .child(poster)
        .child(numbers)
        .into_any_element()
}

/// Lit from the corner with the color of the cover.
fn hero_card(inner_w: f32, theme: &Theme) -> Div {
    let compact = inner_w < COMPACT_W;
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(if compact { 16. } else { 22. }))
        .p(px(if compact { 16. } else { 24. }))
        .rounded(radius::LG)
        .surface("wrapped-hero", radius::LG, theme)
        .child(div().absolute().inset_0().rounded(radius::LG).bg(linear_gradient(
            125.,
            linear_color_stop(with_alpha(theme.accent, 0.26), 0.),
            linear_color_stop(with_alpha(theme.accent, 0.), 0.85),
        )))
}

/// A record next to whose it is.
struct Poster {
    art: Option<String>,
    badge: String,
    headline: String,
    about: Vec<String>,
    action: Option<AnyElement>,
}

impl Poster {
    fn render(self, inner_w: f32, theme: &Theme, window: &mut Window, cx: &mut App) -> Div {
        let compact = inner_w < COMPACT_W;
        let sleeve = if compact { 92. } else { 156. };
        let pad = if compact { 16. } else { 24. };
        let room = inner_w - 2. * pad - vinyl::width(sleeve) - 16.;
        // Big names get big letters, long ones still fit.
        let letters = self.headline.chars().count().max(1) as f32;
        let size = (room / (letters * 0.60)).clamp(21., if compact { 30. } else { 46. });
        let wraps = letters * 0.60 * size > room;
        let headline = div()
            .pb(px(4.))
            .text_size(px(size))
            .line_height(px(size * 1.2))
            .font(display_font())
            .text_color(theme.text);
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(vinyl::record(self.art.as_deref(), sleeve, theme, window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    // Definite, for the lines to wrap at the width they get.
                    .w(px(room))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.accent_text)
                            .ellipsis_child(self.badge),
                    )
                    .child(if wraps {
                        headline.child(self.headline)
                    } else {
                        headline.ellipsis_child(self.headline)
                    })
                    .children(self.about.into_iter().map(|line| {
                        div()
                            .text_size(px(13.5))
                            .line_height(px(19.))
                            .text_color(theme.text_muted)
                            .child(line)
                    }))
                    .children(self.action.map(|action| div().flex().pt(px(8.)).child(action))),
            )
    }
}

fn top_tracks_card(tracks: &[TopTrack], theme: &Theme) -> AnyElement {
    let max_secs = tracks.first().map(|t| t.seconds).unwrap_or(1).max(1);
    card("wrapped-top-tracks", theme)
        .children(tracks.iter().enumerate().map(|(ix, track)| {
            let ratio = (track.seconds as f32 / max_secs as f32).clamp(0.08, 1.0);
            let plays_label = format!("{}×", track.plays);
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(14.))
                .py(px(10.))
                .when(ix > 0, |d| d.border_t_1().border_color(theme.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(rank_badge(ix + 1, theme.accent_text, theme))
                        .child(album_thumb(
                            track.art_path.as_deref(),
                            36.,
                            radius::SM,
                            theme,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .ellipsis_child(track.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.text_muted)
                                        .ellipsis_child(if track.artist.is_empty() {
                                            "Artista desconhecido".to_string()
                                        } else {
                                            track.artist.clone()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .flex_none()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font(tabular_font())
                                        .text_color(theme.text)
                                        .child(format_listen_time(track.seconds)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font(tabular_font())
                                        .text_color(theme.text_faint)
                                        .child(plays_label),
                                ),
                        ),
                )
                .child(progress_bar(ratio, theme.accent_text, theme))
        }))
        .into_any_element()
}

fn top_artists_card(artists: &[TopArtist], theme: &Theme) -> AnyElement {
    if artists.is_empty() {
        return card("wrapped-top-artists", theme)
            .child(
                div()
                    .p(px(20.))
                    .text_size(px(13.))
                    .text_color(theme.text_faint)
                    .child("Nenhum artista identificado ainda."),
            )
            .into_any_element();
    }
    let max_secs = artists.first().map(|a| a.seconds).unwrap_or(1).max(1);
    card("wrapped-top-artists", theme)
        .children(artists.iter().enumerate().map(|(ix, artist)| {
            let ratio = (artist.seconds as f32 / max_secs as f32).clamp(0.08, 1.0);
            let tracks_label = if artist.distinct_tracks == 1 {
                "1 música".to_string()
            } else {
                format!("{} músicas", artist.distinct_tracks)
            };
            let plays_label = format!("{}×", artist.plays);
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(14.))
                .py(px(10.))
                .when(ix > 0, |d| d.border_t_1().border_color(theme.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(rank_badge(ix + 1, theme.accent_text, theme))
                        .child(artist_avatar(
                            &artist.artist,
                            artist.art_path.as_deref(),
                            theme,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .ellipsis_child(artist.artist.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.text_muted)
                                        .child(tracks_label),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .flex_none()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font(tabular_font())
                                        .text_color(theme.text)
                                        .child(format_listen_time(artist.seconds)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font(tabular_font())
                                        .text_color(theme.text_faint)
                                        .child(plays_label),
                                ),
                        ),
                )
                .child(progress_bar(ratio, theme.accent_text, theme))
        }))
        .into_any_element()
}

fn rank_badge(rank: usize, color: Hsla, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .justify_center()
        .w(px(20.))
        .text_size(px(if rank == 1 { 19. } else { 15. }))
        .font(display_font())
        .text_color(if rank == 1 { color } else { theme.text_faint })
        .child(rank.to_string())
        .into_any_element()
}

fn album_thumb(art_path: Option<&str>, size: f32, r: gpui::Pixels, theme: &Theme) -> AnyElement {
    if let Some(path) = art_path.map(PathBuf::from).filter(|p| p.exists()) {
        return img(ImageSource::from(path))
            .size(px(size))
            .flex_none()
            .rounded(r)
            .object_fit(ObjectFit::Cover)
            .into_any_element();
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(r)
        .bg(theme.surface_active)
        .child(icon_sized(
            Icon::Music,
            px((size * 0.42).clamp(14., 28.)),
            theme.text_muted,
        ))
        .into_any_element()
}

fn artist_avatar(name: &str, art_path: Option<&str>, theme: &Theme) -> AnyElement {
    if let Some(path) = art_path.map(PathBuf::from).filter(|p| p.exists()) {
        return img(ImageSource::from(path))
            .size(px(36.))
            .flex_none()
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element();
    }
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "♪".to_string());
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded_full()
        .bg(with_alpha(theme.accent, 0.16))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.accent_text)
        .child(initial)
        .into_any_element()
}

fn progress_bar(ratio: f32, color: Hsla, theme: &Theme) -> AnyElement {
    div()
        .w_full()
        .h(px(3.))
        .rounded_full()
        .bg(theme.ring_track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(ratio))
                .rounded_full()
                .bg(with_alpha(color, 0.85)),
        )
        .into_any_element()
}

fn format_listen_time(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format_minutes(seconds)
    }
}
