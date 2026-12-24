//! Settings, laid out like Zeron's: section title, labeled cards of rows.

use gpui::{
    anchored, deferred, div, img, linear_color_stop, linear_gradient, prelude::*, px, AnyElement,
    App, Context, Corner, Div, Entity, FontWeight, Hsla, ImageSource, ObjectFit, PathPromptOptions,
    SharedString, Window,
};

use crate::{
    assets::Icon,
    color::from_linear,
    notify,
    scene::{self, Look, Quality},
    settings::{Accent, BackgroundEffect, ColorScheme, Glass, Settings, Sound},
    state::{Enki, SettingsSection},
    theme::{display_font, radius, with_alpha, Theme},
    ui::{
        components::{
            button, card, icon, icon_sized, keycap, page_title, section_label, setting_row, slider,
            stepper, toggle, ButtonKind, StyledExt as _, SurfaceExt as _, SLIDER_WIDTH,
        },
        content_viewport, page_padding_x,
        root::RootView,
    },
};

const PAGE_MAX_W: f32 = 760.;

/// Click handler that edits settings.
fn set(
    model: &Entity<Enki>,
    f: impl Fn(&mut Settings) + 'static,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let model = model.clone();
    move |_, _, cx| model.update(cx, |m, cx| m.update_settings(cx, |s| f(s)))
}

/// Fixed positions for a settings slider.
struct Stops {
    id: &'static str,
    values: &'static [u32],
    unit: &'static str,
}

const FOCUS_STOPS: Stops = Stops {
    id: "focus-min",
    values: &[5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 60, 75, 90],
    unit: " min",
};
const SHORT_STOPS: Stops = Stops {
    id: "short-min",
    values: &[1, 2, 3, 4, 5, 7, 10, 15],
    unit: " min",
};
const LONG_STOPS: Stops = Stops {
    id: "long-min",
    values: &[5, 10, 15, 20, 25, 30, 45, 60],
    unit: " min",
};
const EVERY_STOPS: Stops = Stops {
    id: "every",
    values: &[2, 3, 4, 5, 6, 7, 8],
    unit: " focos",
};
const DIM_STOPS: Stops = Stops {
    id: "dim",
    values: &[0, 10, 20, 30, 40, 50, 60, 70, 80, 90],
    unit: "%",
};

/// A detent slider with its value on the left. A value saved off the grid
/// (older settings) shows at the nearest stop until the slider moves.
fn stop_slider(
    stops: &'static Stops,
    current: u32,
    slider_width: f32,
    apply: fn(&mut Settings, u32),
    model: &Entity<Enki>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::get(cx).clone();
    let ix = stops
        .values
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| v.abs_diff(current))
        .map_or(0, |(ix, _)| ix);
    let model = model.clone();
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .min_w(px(64.))
                .text_right()
                .text_size(px(13.))
                .font(crate::theme::tabular_font())
                .text_color(theme.text)
                .child(format!("{current}{}", stops.unit)),
        )
        .child(slider(
            stops.id,
            stops.values.len(),
            ix,
            slider_width,
            &theme,
            window,
            cx,
            move |ix, cx| {
                let value = stops.values[ix];
                model.update(cx, |m, cx| m.update_settings(cx, |s| apply(s, value)));
            },
        ))
        .into_any_element()
}

pub fn render(
    view: &mut RootView,
    section: SettingsSection,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let sidebar_open = view.model.read(cx).settings.sidebar_open;
    let (avail_w, _) = content_viewport(window, sidebar_open);
    let pad_x = page_padding_x(avail_w);
    let inner_w = avail_w.min(PAGE_MAX_W) - 2. * pad_x;
    let slider_w = if inner_w < 500. { 190. } else { SLIDER_WIDTH };

    let content: Vec<AnyElement> = match section {
        SettingsSection::General => general(view, window, cx),
        SettingsSection::Appearance => appearance(view, inner_w, slider_w, window, cx),
        SettingsSection::Timer => timer(view, slider_w, window, cx),
        SettingsSection::Notifications => notifications(view, window, cx),
        SettingsSection::Shortcuts => shortcuts(cx),
    };
    let theme = Theme::get(cx);
    div()
        .id("settings-page")
        .size_full()
        .px(view.margin())
        .overflow_y_scroll()
        .track_scroll(&view.scroll)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .w_full()
                .max_w(px(PAGE_MAX_W))
                .mx_auto()
                .px(px(pad_x))
                .pt(px(24.))
                .pb(px(64.))
                .child(page_title(theme, section.label()).pb(px(12.)))
                .children(content),
        )
        .into_any_element()
}

fn general(view: &mut RootView, window: &mut Window, cx: &mut Context<RootView>) -> Vec<AnyElement> {
    let model = view.model.clone();
    let theme = Theme::get(cx).clone();
    let theme = &theme;
    let s = model.read(cx).settings.clone();
    let goal = s.daily_goal;
    let clear_music_btn = button(
        "clear-music-history",
        "Limpar",
        ButtonKind::Ghost,
        theme,
        window,
        cx,
        {
            let model = model.clone();
            move |_, _, cx| model.update(cx, |m, cx| m.clear_music_history(cx))
        },
    );
    vec![
        card("settings-card-1", theme)
            .child(setting_row(
                theme,
                true,
                if cfg!(target_os = "macos") {
                    "Mostrar na barra de menus"
                } else {
                    "Mostrar na bandeja do sistema"
                },
                Some(
                    "Tempo restante sempre visível, com atalhos para iniciar, pausar e pular."
                        .into(),
                ),
                toggle(
                    "set-menubar",
                    s.menu_bar,
                    theme,
                    set(&model, |s| s.menu_bar = !s.menu_bar),
                ),
            ))
            .child(setting_row(
                theme,
                false,
                "Janela mini sempre por cima",
                Some("O modo mini flutua sobre as outras janelas.".into()),
                toggle(
                    "set-mini-top",
                    s.mini_on_top,
                    theme,
                    set(&model, |s| s.mini_on_top = !s.mini_on_top),
                ),
            ))
            .child(setting_row(
                theme,
                false,
                "Música tocando agora",
                Some(if cfg!(target_os = "macos") {
                    "Mostra e controla Spotify e Apple Music. Não precisa de login.".into()
                } else {
                    "Mostra e controla o player ativo (Spotify ou outro via MPRIS).".into()
                }),
                toggle(
                    "set-np",
                    s.now_playing,
                    theme,
                    set(&model, |s| s.now_playing = !s.now_playing),
                ),
            ))
            .child(setting_row(
                theme,
                false,
                "Histórico de música (Wrapped)",
                Some("Registra faixas tocadas para montar seu Wrapped na barra lateral.".into()),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(clear_music_btn)
                    .child(toggle(
                        "set-track-music",
                        s.track_music,
                        theme,
                        set(&model, |s| s.track_music = !s.track_music),
                    )),
            ))
            .child(setting_row(
                theme,
                false,
                "Meta diária",
                Some("Quantos pomodoros você quer completar por dia.".into()),
                stepper(
                    "goal",
                    format!("{goal}"),
                    theme,
                    set(&model, |s| {
                        s.daily_goal = s.daily_goal.saturating_sub(1).max(1)
                    }),
                    set(&model, |s| s.daily_goal = (s.daily_goal + 1).min(24)),
                ),
            ))
            .into_any_element(),
        section_label(theme, "Sobre").pt(px(20.)).into_any_element(),
        card("settings-card-2", theme)
            .child(setting_row(
                theme,
                true,
                format!("Enki {}", env!("CARGO_PKG_VERSION")),
                Some(format!("Histórico salvo em {}", crate::paths::data_dir().display()).into()),
                div(),
            ))
            .into_any_element(),
    ]
}

/// A miniature of the timer in one scheme, or half of it. `ends` says which of
/// the left and right corners are the preview's own.
fn tank_preview(dark: bool, ends: (bool, bool), width: f32, theme: &Theme) -> Div {
    let colors = Look::new(theme.accent, dark, theme.scrim, 0.);
    let [air_top, air_low, shallow, deep, ink] = [
        colors.air_top,
        colors.air_low,
        colors.shallow,
        colors.deep,
        colors.ink,
    ]
    .map(from_linear);
    let corner = radius::LG;
    // The little sidebar goes first when there's no room next to the clock.
    let sidebar = ends.0 && width >= 84.;
    let digits = ((width - if sidebar { 45. } else { 0. }) * 0.36).clamp(18., 30.);
    let pane = with_alpha(gpui::white(), if dark { 0.11 } else { 0.5 });
    let line = with_alpha(ink, 0.3);
    let round = move |d: Div, top: bool, bottom: bool| {
        d.when(top && ends.0, |d| d.rounded_tl(corner))
            .when(top && ends.1, |d| d.rounded_tr(corner))
            .when(bottom && ends.0, |d| d.rounded_bl(corner))
            .when(bottom && ends.1, |d| d.rounded_br(corner))
    };
    round(div(), true, true)
        .relative()
        .flex_1()
        .h_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(air_top, 0.),
            linear_color_stop(air_low, 0.6),
        ))
        .child(
            round(div(), false, true)
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .top(px(58.))
                .border_t_1()
                .border_color(with_alpha(gpui::white(), 0.65))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(shallow, 0.),
                    linear_color_stop(deep, 1.),
                )),
        )
        .when(sidebar, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(7.))
                    .top(px(7.))
                    .bottom(px(7.))
                    .w(px(38.))
                    .rounded(px(7.))
                    .bg(pane)
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .p(px(7.))
                    .children([18., 24., 20., 24.].map(|w| {
                        div().h(px(3.)).w(px(w)).rounded_full().bg(line)
                    })),
            )
        })
        .child(
            div()
                .absolute()
                .top(px(37.))
                .left(px(if sidebar { 45. } else { 0. }))
                .right_0()
                .flex()
                .justify_center()
                .text_size(px(digits))
                .line_height(px(36.))
                .font(display_font())
                .text_color(ink)
                .child("25"),
        )
}

fn scheme_tile(
    id: &'static str,
    scheme: ColorScheme,
    selected: bool,
    width: f32,
    theme: &Theme,
    model: &Entity<Enki>,
) -> AnyElement {
    let (label, glyph) = match scheme {
        ColorScheme::System => ("Sistema", Icon::Monitor),
        ColorScheme::Light => ("Claro", Icon::Sun),
        ColorScheme::Dark => ("Escuro", Icon::Moon),
    };
    let preview = div()
        .relative()
        .flex()
        .h(px(108.))
        .w_full()
        .map(|d| match scheme {
            ColorScheme::System => d
                .child(tank_preview(false, (true, false), width / 2., theme))
                .child(tank_preview(true, (false, true), width / 2., theme)),
            ColorScheme::Light => d.child(tank_preview(false, (true, true), width, theme)),
            ColorScheme::Dark => d.child(tank_preview(true, (true, true), width, theme)),
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius::LG)
                .map(|d| if selected { d.border_2() } else { d.border_1() })
                .border_color(if selected {
                    theme.accent
                } else {
                    theme.border_strong
                }),
        );
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .flex_1()
        .min_w(px(100.))
        .cursor_pointer()
        .child(preview)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(14.))
                .text_color(if selected {
                    theme.text
                } else {
                    theme.text_muted
                })
                .child(icon(glyph).size(px(15.)).text_color(if selected {
                    theme.accent_text
                } else {
                    theme.text_muted
                }))
                .child(label),
        )
        .on_click(set(model, move |s| s.color_scheme = scheme))
        .into_any_element()
}

/// A Zeron-style dropdown: a pill button that opens a small menu below it.
fn dropdown<T: Copy + PartialEq + 'static>(
    id: &'static str,
    view: &RootView,
    cx: &mut Context<RootView>,
    current: T,
    options: &[(T, &'static str)],
    on_select: impl Fn(T, &mut App) + Clone + 'static,
) -> AnyElement {
    let open = view.open_menu.as_ref().map(|m| m.as_ref()) == Some(id);
    let theme = Theme::get(cx).clone();
    let current_label = options
        .iter()
        .find(|(v, _)| *v == current)
        .map(|(_, l)| *l)
        .unwrap_or("");

    let trigger = div()
        .id(SharedString::from(format!("{id}-trigger")))
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(34.))
        .pl(px(14.))
        .pr(px(10.))
        .rounded(radius::MD)
        .bg(theme.control)
        .border_1()
        .border_color(if open {
            theme.accent
        } else {
            theme.border_strong
        })
        .cursor_pointer()
        .text_size(px(13.5))
        .text_color(theme.text)
        .hover(|s| s.bg(theme.control_hover))
        .child(current_label)
        .child(icon_sized(Icon::ChevronDown, px(14.), theme.text_muted))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open_menu = if this.open_menu.as_ref().map(|m| m.as_ref()) == Some(id) {
                None
            } else {
                Some(id.into())
            };
            cx.notify();
        }));

    let menu = open.then(|| {
        let items = options.iter().map(|(value, label)| {
            let value = *value;
            let selected = value == current;
            let on_select = on_select.clone();
            let hover = theme.surface_hover;
            div()
                .id(SharedString::from(format!("{id}-{label}")))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .h(px(32.))
                .px(px(10.))
                .rounded(radius::SM)
                .cursor_pointer()
                .text_size(px(13.5))
                .text_color(theme.text)
                .hover(move |s| s.bg(hover))
                .child(*label)
                .when(selected, |d| {
                    d.child(icon_sized(Icon::Check, px(14.), theme.accent_text))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_menu = None;
                    on_select(value, cx);
                    cx.notify();
                }))
        });
        div().absolute().top(px(40.)).right_0().child(
            deferred(
                anchored().anchor(Corner::TopRight).snap_to_window().child(
                    div()
                        .id(SharedString::from(format!("{id}-menu")))
                        .occlude()
                        .flex()
                        .flex_col()
                        .min_w(px(200.))
                        .p(px(4.))
                        .rounded(radius::MD)
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border_strong)
                        .shadow(theme.popover_shadow())
                        .children(items)
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.open_menu = None;
                            cx.notify();
                        })),
                ),
            )
            .with_priority(1),
        )
    });

    div()
        .relative()
        .child(trigger)
        .children(menu)
        .into_any_element()
}

fn appearance(
    view: &mut RootView,
    inner_w: f32,
    slider_w: f32,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Vec<AnyElement> {
    let model = view.model.clone();
    let enki = model.read(cx);
    let s = enki.settings.clone();
    let wallpaper = enki.wallpaper.clone();
    let theme = Theme::get(cx).clone();
    let theme = &theme;

    let gap = if inner_w < 460. { 10. } else { 16. };
    let tile_w = (inner_w - 2. * gap) / 3.;
    let schemes = div()
        .flex()
        .gap(px(gap))
        .pb(px(12.))
        .child(scheme_tile(
            "scheme-system",
            ColorScheme::System,
            s.color_scheme == ColorScheme::System,
            tile_w,
            theme,
            &model,
        ))
        .child(scheme_tile(
            "scheme-light",
            ColorScheme::Light,
            s.color_scheme == ColorScheme::Light,
            tile_w,
            theme,
            &model,
        ))
        .child(scheme_tile(
            "scheme-dark",
            ColorScheme::Dark,
            s.color_scheme == ColorScheme::Dark,
            tile_w,
            theme,
            &model,
        ));

    let using_wallpaper = s.match_wallpaper && wallpaper.is_some();
    let swatch = |id: SharedString, color: Hsla, selected: bool| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded(radius::MD)
            .border_2()
            .border_color(if selected {
                theme.text
            } else {
                with_alpha(theme.text, 0.0)
            })
            .cursor_pointer()
            .child(div().size(px(22.)).rounded(px(6.)).bg(color))
    };
    let mut swatches = div().flex().flex_wrap().items_center().gap(px(4.));
    if let Some(wp) = &wallpaper {
        let tint: Hsla = wp.tint.into();
        swatches = swatches.child(
            swatch("accent-wallpaper".into(), tint, using_wallpaper)
                .child(
                    div()
                        .absolute()
                        .child(icon_sized(Icon::Image, px(12.), gpui::white())),
                )
                .on_click(set(&model, |s| s.match_wallpaper = true)),
        );
    }
    for accent in Accent::ALL {
        let selected = !using_wallpaper && s.accent == accent;
        swatches = swatches.child(
            swatch(
                format!("accent-{}", accent.label()).into(),
                gpui::rgb(accent.rgb()).into(),
                selected,
            )
            .on_click(set(&model, move |s| {
                s.accent = accent;
                s.match_wallpaper = false;
            })),
        );
    }

    let colors = card("settings-card-3", theme)
        .child(setting_row(
            theme,
            true,
            "Cor de destaque",
            Some(if using_wallpaper {
                "Usando a cor do papel de parede; escolha outra para desligar.".into()
            } else {
                "Usada na água, na seleção e nos botões.".into()
            }),
            swatches,
        ))
        .child(setting_row(
            theme,
            false,
            "Usar cores do papel de parede",
            Some("Puxa destaque e um leve tom das superfícies da imagem de fundo.".into()),
            toggle(
                "match-wallpaper",
                s.match_wallpaper,
                theme,
                set(&model, |s| s.match_wallpaper = !s.match_wallpaper),
            ),
        ));

    let quality_model = model.clone();
    let quality = dropdown(
        "water-quality",
        view,
        cx,
        s.water_quality,
        &Quality::ALL.map(|q| (q, q.label())),
        move |q, cx| {
            quality_model.update(cx, |m, cx| m.update_settings(cx, |s| s.water_quality = q))
        },
    );
    let water = card("settings-card-water", theme)
        .child(setting_row(
            theme,
            true,
            "Relógio d'água",
            Some(match (s.water, scene::usable()) {
                (true, false) => {
                    "Não deu para desenhar a água nesta máquina, então o timer é um anel.".into()
                }
                (true, true) => {
                    "O nível da água é o tempo que falta: o foco esvazia, a pausa congela e o descanso enche de novo.".into()
                }
                (false, _) => "Desligado: o timer é um anel sobre o plano de fundo.".into(),
            }),
            toggle(
                "water",
                s.water,
                theme,
                set(&model, |s| s.water = !s.water),
            ),
        ))
        .when(s.water && scene::usable(), |d| {
            d.child(setting_row(
                theme,
                false,
                "Qualidade da água",
                Some(
                    match s.water_quality {
                        Quality::High => "Até 60 quadros por segundo e luz detalhada no fundo.",
                        Quality::Balanced => "Até 40 quadros por segundo; gasta menos bateria.",
                        Quality::Saver => "Até 24 quadros por segundo e luz mais simples.",
                    }
                    .into(),
                ),
                quality,
            ))
        });

    let glass_model = model.clone();
    let glass = dropdown(
        "glass",
        view,
        cx,
        s.glass,
        &Glass::ALL.map(|g| (g, g.label())),
        move |g, cx| glass_model.update(cx, |m, cx| m.update_settings(cx, |s| s.glass = g)),
    );
    let effect_model = model.clone();
    let effect = dropdown(
        "effect",
        view,
        cx,
        s.background_effect,
        &BackgroundEffect::ALL.map(|e| (e, e.label())),
        move |e, cx| {
            effect_model.update(cx, |m, cx| {
                m.update_settings(cx, |s| s.background_effect = e)
            })
        },
    );

    let pick_image = {
        let model = model.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Usar fundo".into()),
            });
            let model = model.clone();
            cx.spawn(async move |cx| {
                if let Ok(Ok(Some(paths))) = paths.await {
                    if let Some(path) = paths.into_iter().next() {
                        model
                            .update(cx, |m, cx| {
                                m.update_settings(cx, |s| s.background_image = Some(path))
                            })
                            .ok();
                    }
                }
            })
            .detach();
        }
    };

    let image_name = s
        .background_image
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string());
    let thumb: AnyElement = match &wallpaper {
        Some(wp) => div()
            .size(px(40.))
            .flex_none()
            .rounded(radius::MD)
            .overflow_hidden()
            .child(
                img(ImageSource::from(wp.thumb.clone()))
                    .size_full()
                    .rounded(radius::MD)
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
        None => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(radius::MD)
            .bg(theme.surface_active)
            .child(icon_sized(Icon::Image, px(18.), theme.text_muted))
            .into_any_element(),
    };
    let theme_ref = theme;
    let pick_btn = button(
        "pick-image",
        if image_name.is_some() {
            "Substituir"
        } else {
            "Escolher arquivo"
        },
        ButtonKind::Secondary,
        theme_ref,
        window,
        cx,
        pick_image,
    );
    let remove_btn = image_name.is_some().then(|| {
        button(
            "remove-image",
            "Remover",
            ButtonKind::Danger,
            theme_ref,
            window,
            cx,
            set(&model, |s| s.background_image = None),
        )
    });
    let image_row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(14.))
        .gap_y(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_t_1()
        .border_color(theme_ref.border)
        .child(thumb)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(140.))
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child("Plano de fundo"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme_ref.text_muted)
                        .ellipsis_child(image_name.clone().unwrap_or_else(|| {
                            "Imagens (PNG, JPG, WebP, GIF, HEIC…) e vídeos (MP4, MOV, WebM).".into()
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .child(pick_btn)
                .children(remove_btn),
        );

    let dim = stop_slider(
        &DIM_STOPS,
        s.background_dim as u32,
        slider_w,
        |s, v| s.background_dim = v as u8,
        &model,
        window,
        cx,
    );
    let material = card("settings-card-4", theme)
        .child(setting_row(
            theme,
            true,
            "Vidro",
            Some(match s.glass {
                Glass::Liquid if crate::native::glass_supported() => {
                    "Barra lateral e controles de vidro do sistema, que refratam o fundo.".into()
                }
                Glass::Liquid => "Barra lateral flutuante e controles com bordas de vidro.".into(),
                Glass::Translucent => {
                    "Com plano de fundo, a barra lateral fica translúcida sobre ele.".into()
                }
                Glass::Solid => "Superfícies opacas.".into(),
            }),
            glass,
        ))
        .child(image_row)
        .child(setting_row(
            theme,
            false,
            "Efeito de fundo",
            Some(match s.background_effect {
                BackgroundEffect::None => "Mostra o fundo original.".into(),
                _ => "Desfoca o fundo para o timer se destacar.".into(),
            }),
            effect,
        ))
        .child(setting_row(
            theme,
            false,
            "Escurecer fundo",
            Some("Quanto o fundo é coberto pela cor do tema.".into()),
            dim,
        ));

    let motion = card("settings-card-5", theme).child(setting_row(
        theme,
        true,
        "Reduzir animações",
        Some("Desliga transições entre fases.".into()),
        toggle(
            "reduce-motion",
            s.reduce_motion,
            theme,
            set(&model, |s| s.reduce_motion = !s.reduce_motion),
        ),
    ));

    vec![
        section_label(theme, "Esquema de cores").into_any_element(),
        schemes.into_any_element(),
        colors.into_any_element(),
        section_label(theme, "Relógio")
            .pt(px(20.))
            .into_any_element(),
        water.into_any_element(),
        section_label(theme, "Material e fundo")
            .pt(px(20.))
            .into_any_element(),
        material.into_any_element(),
        section_label(theme, "Movimento")
            .pt(px(20.))
            .into_any_element(),
        motion.into_any_element(),
    ]
}

fn timer(
    view: &mut RootView,
    slider_w: f32,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Vec<AnyElement> {
    let model = view.model.clone();
    let s = model.read(cx).settings.clone();
    let focus = stop_slider(
        &FOCUS_STOPS,
        s.focus_minutes,
        slider_w,
        |s, v| s.focus_minutes = v,
        &model,
        window,
        cx,
    );
    let short = stop_slider(
        &SHORT_STOPS,
        s.short_break_minutes,
        slider_w,
        |s, v| s.short_break_minutes = v,
        &model,
        window,
        cx,
    );
    let long = stop_slider(
        &LONG_STOPS,
        s.long_break_minutes,
        slider_w,
        |s, v| s.long_break_minutes = v,
        &model,
        window,
        cx,
    );
    let every = stop_slider(
        &EVERY_STOPS,
        s.long_break_every,
        slider_w,
        |s, v| s.long_break_every = v,
        &model,
        window,
        cx,
    );
    let theme = Theme::get(cx);
    let presets = [
        ("preset-classic", "Clássico", 25, 5, 15),
        ("preset-deep", "Profundo", 50, 10, 20),
        ("preset-short", "Curto", 15, 3, 10),
    ];
    let preset_row =
        div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .pb(px(12.))
            .children(presets.into_iter().map(|(id, name, f, sb, lb)| {
                let active = s.focus_minutes == f
                    && s.short_break_minutes == sb
                    && s.long_break_minutes == lb;
                let model = model.clone();
                let hover = theme.surface_hover;
                div()
                    .id(id)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(120.))
                    .gap(px(4.))
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(radius::LG)
                    .relative()
                    .surface(format!("{id}-glass"), radius::LG, theme)
                    .when(active, |d| d.bg(theme.accent_soft))
                    .border_1()
                    .border_color(if active { theme.accent } else { theme.border })
                    .cursor_pointer()
                    .when(!active, |d| d.hover(move |s| s.bg(hover)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if active {
                                        theme.accent_text
                                    } else {
                                        theme.text
                                    })
                                    .child(name),
                            )
                            .when(active, |d| {
                                d.child(icon_sized(Icon::Check, px(14.), theme.accent_text))
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font(crate::theme::tabular_font())
                            .text_color(if active {
                                theme.accent_text
                            } else {
                                theme.text_muted
                            })
                            .child(format!("{f}/{sb}/{lb} min")),
                    )
                    .on_click(move |_, _, cx| {
                        model.update(cx, |m, cx| m.apply_preset(f, sb, lb, cx));
                    })
            }));

    vec![
        section_label(theme, "Presets").into_any_element(),
        preset_row.into_any_element(),
        section_label(theme, "Durações")
            .pt(px(8.))
            .into_any_element(),
        card("settings-card-timer", theme)
            .child(setting_row(theme, true, "Foco", None, focus))
            .child(setting_row(theme, false, "Pausa curta", None, short))
            .child(setting_row(theme, false, "Pausa longa", None, long))
            .child(setting_row(
                theme,
                false,
                "Pausa longa a cada",
                Some("Número de focos completos em um ciclo.".into()),
                every,
            ))
            .into_any_element(),
        section_label(theme, "Automação")
            .pt(px(20.))
            .into_any_element(),
        card("settings-card-7", theme)
            .child(setting_row(
                theme,
                true,
                "Iniciar pausas automaticamente",
                Some("A pausa começa assim que o foco termina.".into()),
                toggle(
                    "auto-breaks",
                    s.auto_start_breaks,
                    theme,
                    set(&model, |s| s.auto_start_breaks = !s.auto_start_breaks),
                ),
            ))
            .child(setting_row(
                theme,
                false,
                "Iniciar foco automaticamente",
                Some("O próximo foco começa quando a pausa acaba.".into()),
                toggle(
                    "auto-focus",
                    s.auto_start_focus,
                    theme,
                    set(&model, |s| s.auto_start_focus = !s.auto_start_focus),
                ),
            ))
            .child(setting_row(
                theme,
                false,
                "Pausar música nas pausas",
                Some("Pausa a reprodução ao entrar na pausa e retoma no próximo foco.".into()),
                toggle(
                    "auto-pause-media",
                    s.auto_pause_media,
                    theme,
                    set(&model, |s| s.auto_pause_media = !s.auto_pause_media),
                ),
            ))
            .into_any_element(),
    ]
}

fn notifications(
    view: &mut RootView,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Vec<AnyElement> {
    let model = view.model.clone();
    let s = model.read(cx).settings.clone();
    let sound_model = model.clone();
    let sound = dropdown(
        "sound",
        view,
        cx,
        s.sound,
        &Sound::ALL.map(|v| (v, v.label())),
        move |v, cx| {
            notify::play(v);
            sound_model.update(cx, |m, cx| m.update_settings(cx, |s| s.sound = v));
        },
    );
    let theme = Theme::get(cx).clone();
    let theme = &theme;
    let test_btn = button(
        "test-notification",
        "Enviar teste",
        ButtonKind::Secondary,
        theme,
        window,
        cx,
        move |_, _, _| {
            notify::play(s.sound);
            notify::notify("Enki", "As notificações estão funcionando.");
        },
    );
    vec![card("settings-card-8", theme)
        .child(setting_row(
            theme,
            true,
            "Notificações",
            Some("Avisa quando cada fase termina.".into()),
            toggle(
                "notifications",
                s.notifications,
                theme,
                set(&model, |s| s.notifications = !s.notifications),
            ),
        ))
        .child(setting_row(
            theme,
            false,
            "Som",
            Some("Toca ao fim de cada fase.".into()),
            sound,
        ))
        .child(setting_row(
            theme,
            false,
            "Testar",
            Some("Envia uma notificação de exemplo agora.".into()),
            test_btn,
        ))
        .into_any_element()]
}

fn shortcuts(cx: &mut Context<RootView>) -> Vec<AnyElement> {
    let theme = Theme::get(cx);
    let cmd = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("Iniciar / pausar", vec!["Espaço".into()]),
        ("Pular fase", vec!["S".into()]),
        ("Reiniciar fase", vec!["R".into()]),
        ("Timer", vec![cmd.into(), "1".into()]),
        ("Tarefas", vec![cmd.into(), "2".into()]),
        ("Estatísticas", vec![cmd.into(), "3".into()]),
        ("Wrapped", vec![cmd.into(), "4".into()]),
        ("Nova tarefa", vec![cmd.into(), "N".into()]),
        (
            "Abrir/recolher barra lateral",
            vec![cmd.into(), "B".into()],
        ),
        ("Modo mini", vec![cmd.into(), "⇧".into(), "M".into()]),
        ("Configurações", vec![cmd.into(), ",".into()]),
    ];
    vec![card("settings-card-9", theme)
        .children(rows.into_iter().enumerate().map(|(ix, (label, keys))| {
            setting_row(
                theme,
                ix == 0,
                label,
                None,
                div()
                    .flex()
                    .gap(px(4.))
                    .children(keys.into_iter().map(|k| keycap(theme, k))),
            )
        }))
        .into_any_element()]
}
