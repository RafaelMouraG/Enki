mod actions;
mod assets;
mod color;
#[cfg(debug_assertions)]
mod debug;
mod media;
mod motion;
mod native;
mod notify;
mod paths;
mod scene;
mod settings;
mod state;
mod store;
mod theme;
mod timer;
mod tray;
mod ui;
mod video;
mod wallpaper;

use gpui::{
    point, prelude::*, px, size, App, Application, Bounds, Focusable, Global, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowHandle, WindowKind,
    WindowOptions,
};

use crate::{
    assets::Assets,
    theme::Theme,
    ui::{mini::MiniView, root::RootView},
};

#[derive(Default)]
struct Windows {
    main: Option<WindowHandle<RootView>>,
    mini: Option<WindowHandle<MiniView>>,
}

impl Global for Windows {}

#[cfg(debug_assertions)]
pub fn main_window_handle(cx: &App) -> Option<gpui::AnyWindowHandle> {
    cx.global::<Windows>().main.map(Into::into)
}

#[cfg(debug_assertions)]
pub fn mini_window_handle(cx: &App) -> Option<gpui::AnyWindowHandle> {
    cx.global::<Windows>().mini.map(Into::into)
}

/// Debug scripts run in the background instead of taking the keyboard.
fn takes_focus() -> bool {
    #[cfg(debug_assertions)]
    return !debug::quiet();
    #[cfg(not(debug_assertions))]
    true
}

/// Where debug scripts open windows: the last pixels of the screen, so they
/// don't cover what the user is doing.
fn out_of_the_way(cx: &App) -> gpui::Point<gpui::Pixels> {
    cx.primary_display()
        .map_or(point(px(0.), px(0.)), |display| {
            let area = display.bounds();
            point(area.right() - px(2.), area.top() + px(60.))
        })
}

fn background_appearance(cx: &App) -> WindowBackgroundAppearance {
    if Theme::get(cx).native_backdrop {
        // The native backdrop (Liquid Glass or video player) sits under GPUI's view.
        WindowBackgroundAppearance::Transparent
    } else if cfg!(target_os = "linux") {
        // Client-side decorations round the corners; an opaque surface paints them black.
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// Pushes the glass setting to every open window.
pub fn sync_window_backgrounds(cx: &mut App) {
    let appearance = background_appearance(cx);
    for window in cx.windows() {
        window
            .update(cx, |_, window, _| {
                window.set_background_appearance(appearance)
            })
            .ok();
    }
}

fn open_main_window(cx: &mut App) -> Option<WindowHandle<RootView>> {
    let mut bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
    if !takes_focus() {
        bounds.origin = out_of_the_way(cx);
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Enki".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(19.))),
        }),
        window_background: background_appearance(cx),
        window_min_size: Some(size(px(640.), px(500.))),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("enki".into()),
        focus: takes_focus(),
        show: true,
        ..Default::default()
    };
    let model = state::model(cx);
    let open = || {
        cx.open_window(options, |window, cx| {
            window.on_window_should_close(cx, |window, _| {
                native::glass_cleanup(window);
                true
            });
            let view = cx.new(|cx| RootView::new(model, window, cx));
            window.focus(&view.focus_handle(cx));
            view
        })
    };
    let handle = native::with_correct_blending(open)
        .map_err(|err| eprintln!("enki: could not open window: {err:#}"))
        .ok()?;
    cx.global_mut::<Windows>().main = Some(handle);
    Some(handle)
}

/// The window, unless it was closed.
fn still_open<V: 'static>(window: Option<WindowHandle<V>>, cx: &App) -> Option<WindowHandle<V>> {
    window.filter(|window| cx.windows().contains(&(*window).into()))
}

pub fn show_main_window(cx: &mut App) {
    match still_open(cx.global::<Windows>().main, cx) {
        // Later: a shortcut gets here while its own window is busy with the key,
        // and a busy window can't be reached.
        Some(main) => cx.defer(move |cx| {
            main.update(cx, |_, window, _| window.activate_window()).ok();
        }),
        None => {
            open_main_window(cx);
        }
    }
    if takes_focus() {
        cx.activate(true);
    }
}

fn open_mini_window(cx: &mut App, previous_bounds: Option<WindowBounds>) {
    let on_top = state::model(cx).read(cx).settings.mini_on_top;
    let window_bounds = previous_bounds.unwrap_or_else(|| {
        let mini_size = size(px(ui::mini::WIDTH), px(ui::mini::HEIGHT));
        // Top-right corner of the main display, below the menu bar.
        let origin = cx
            .primary_display()
            .map(|d| {
                let b = d.bounds();
                point(
                    b.origin.x + b.size.width - mini_size.width - px(24.),
                    b.origin.y + px(48.),
                )
            })
            .unwrap_or(point(px(80.), px(80.)));
        let origin = if takes_focus() {
            origin
        } else {
            out_of_the_way(cx)
        };
        WindowBounds::Windowed(Bounds::new(origin, mini_size))
    });
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        titlebar: None,
        kind: if on_top {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        is_resizable: false,
        is_minimizable: false,
        window_background: background_appearance(cx),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("enki".into()),
        focus: false,
        show: true,
        ..Default::default()
    };
    let model = state::model(cx);
    let open = || {
        cx.open_window(options, |window, cx| {
            window.on_window_should_close(cx, |window, _| {
                native::glass_cleanup(window);
                true
            });
            cx.new(|cx| MiniView::new(model, window, cx))
        })
    };
    match native::with_correct_blending(open) {
        Ok(handle) => cx.global_mut::<Windows>().mini = Some(handle),
        Err(err) => eprintln!("enki: could not open mini window: {err:#}"),
    }
}

/// Closes the mini window and tells where it was.
fn close_mini_window(mini: WindowHandle<MiniView>, cx: &mut App) -> Option<WindowBounds> {
    mini.update(cx, |_, window, _| {
        let bounds = window.window_bounds();
        native::glass_cleanup(window);
        window.remove_window();
        bounds
    })
    .ok()
}

pub fn toggle_mini_window(cx: &mut App) {
    // Later: the mini window's own button and shortcut get here while it's busy with
    // them. Taking a busy window for a closed one opened another every time.
    cx.defer(|cx| match still_open(cx.global::<Windows>().mini, cx) {
        Some(mini) => {
            close_mini_window(mini, cx);
        }
        None => open_mini_window(cx, None),
    });
}

/// Recreates the mini window if currently open so changes like `mini_on_top`
/// (which maps to `WindowKind`) take effect immediately.
pub fn sync_mini_window(cx: &mut App) {
    let Some(mini) = still_open(cx.global::<Windows>().mini, cx) else {
        return;
    };
    if let Some(bounds) = close_mini_window(mini, cx) {
        open_mini_window(cx, Some(bounds));
    }
}

fn main() {
    // GPUI reports GPU and platform problems through `log`; RUST_LOG=info shows more.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    #[cfg(debug_assertions)]
    if debug::render_scene() {
        return;
    }
    let app = Application::new().with_assets(Assets);
    app.on_reopen(show_main_window);
    app.run(|cx: &mut App| {
        if let Err(err) = cx.text_system().add_fonts(vec![scene::glyphs::MEDIUM.into()]) {
            log::warn!("display font: {err:#}");
        }
        cx.set_global(Windows::default());
        ui::text_input::bind_keys(cx);
        actions::register(cx);
        state::init(cx);
        open_main_window(cx);
        #[cfg(debug_assertions)]
        if std::env::var("ENKI_DEBUG_MINI").is_ok() {
            toggle_mini_window(cx);
        }
        #[cfg(debug_assertions)]
        debug::run_script(cx);
        cx.on_window_closed(|cx| {
            // Without the tray there's no way back once every window is gone.
            let menu_bar = state::model(cx).read(cx).settings.menu_bar;
            if cx.windows().is_empty() && !menu_bar {
                cx.quit();
            }
        })
        .detach();
        if takes_focus() {
            cx.activate(true);
        }
    });
}
