//! Mini mode: a small floating window with just the clock. With the water on
//! it's a glass capsule holding it; dragging the window makes it slosh.

use std::time::Instant;

use gpui::{
    canvas, div, img, prelude::*, px, AnyElement, App, Context, Entity, FocusHandle, Focusable,
    FontWeight, ImageSource, MouseButton, ObjectFit, Pixels, Subscription, Window,
    WindowControlArea,
};

use crate::{
    assets::Icon,
    native::{self, GlassStyle},
    scene::{self, clock_width, glass::Cut, Tank, Wall},
    state::Enki,
    theme::{clock_font, radius, Theme, UI_FONT},
    ui::{
        components::{
            ease_out_cubic, hover_track, icon_button, icon_sized, StyledExt as _, Symbol,
            WindowDrag,
        },
        glass, on_model,
        ring::ring,
        water::{self, Tide, Water},
    },
};

pub const WIDTH: f32 = 300.;
pub const HEIGHT: f32 = 88.;
/// Corners of the capsule.
const CAPSULE: Pixels = px(26.);

pub struct MiniView {
    model: Entity<Enki>,
    drag: WindowDrag,
    water: Water,
    focus_handle: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl MiniView {
    pub fn new(model: Entity<Enki>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe_window_bounds(window, |this, window, _| this.water.window_moved(window)),
        ];
        Self {
            model,
            drag: WindowDrag::default(),
            water: Water::default(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Sets up what's under the interface: glass showing the desktop with water
    /// in front of it, or as much of that as there is.
    fn begin(&mut self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Option<Tide> {
        let layered = theme.scene && scene::has_own_layer();
        let backdrop = layered.then(|| native::Backdrop {
            color: gpui::transparent_black(),
            media: None,
            dim: gpui::transparent_black(),
            scene: Some(CAPSULE),
            pane: theme.native_glass.then_some(GlassStyle {
                radius: CAPSULE,
                tint: theme.glass_tint,
                clear: false,
                dark: theme.is_dark,
            }),
        });
        // Without the scene: glass over whatever is behind the window.
        native::glass_begin(window, theme.native_glass, backdrop);
        if !theme.scene {
            self.water.drain(cx);
            return None;
        }
        let size = window.viewport_size();
        let size = (
            f32::from(size.width).max(1.),
            f32::from(size.height).max(1.),
        );
        let enki = self.model.read(cx);
        let mut input = water::describe(enki, theme, size, window);
        input.tank = Some(Tank {
            top: 8.,
            bottom: size.1 - 5.,
        });
        let wall = if layered && theme.native_glass {
            Wall::SeeThrough
        } else {
            Wall::Plain
        };
        let finished = enki.finished_phases;
        fn access(view: &mut MiniView) -> &mut Water {
            &mut view.water
        }
        let mut water = std::mem::take(&mut self.water);
        let offset = water::no_offset();
        let tide = water.begin(access, input, wall, finished, offset, window, cx);
        self.water = water;
        Some(tide)
    }
}

impl Focusable for MiniView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for MiniView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let tide = self.begin(&theme, window, cx);
        let (is_break, is_running, progress, clock_text, caption) = {
            let enki = self.model.read(cx);
            let timer = &enki.timer;
            (
                timer.phase().is_break(),
                timer.is_running(),
                timer.progress(Instant::now()),
                enki.clock_text(),
                enki.current_task_title()
                    .map(str::to_string)
                    .unwrap_or_else(|| enki.phase_caption()),
            )
        };
        let color = theme.phase_color(is_break);
        let client_decorated = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        );

        let toggle_track = hover_track("mini-toggle", theme.reduce_motion, window, cx);
        let (ring_track, ink) = (theme.ring_track, theme.text);
        let glyph = if is_running { Icon::Pause } else { Icon::Play };
        // Runs along with the pointer, for the glass to know how much light it gets.
        let symbol = toggle_track.animate(div().relative(), 210, ease_out_cubic, move |d, _| {
            d.child(icon_sized(glyph, px(16.), ink))
        });

        let wet = tide.is_some();
        let toggle = div()
            .id("mini-toggle")
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(if wet { 44. } else { 48. }))
            .map(|d| if wet { d.rounded(radius::of(44.)) } else { d.rounded_full() })
            .flex_none()
            .cursor_pointer()
            .on_hover(toggle_track.on_hover())
            .on_mouse_down(MouseButton::Left, |_, _, _| {
                native::haptic(native::Haptic::LevelChange)
            })
            .on_click(on_model(&self.model, |m, cx| m.toggle_timer(cx)))
            .map(|d| {
                let lift = Some(toggle_track.lift());
                if wet {
                    // The water shows the progress.
                    let (cut, corners) = (Cut::Control, radius::of(44.));
                    return d.child(glass::pane("mini-toggle", corners, cut, lift, &theme));
                }
                let progress = ring(progress, px(48.), px(4.), ring_track, color);
                d.child(glass::knob(px(24.), true, lift, &theme))
                    .child(div().absolute().inset_0().child(progress))
            })
            .child(symbol);

        let small = |glyph: Icon| Symbol {
            glyph,
            size: 16.,
            room: 26.,
            ink: theme.text_muted,
        };
        let expand_btn = icon_button(
            "mini-expand",
            small(Icon::Expand),
            &theme,
            window,
            cx,
            |_, _, cx| {
                crate::show_main_window(cx);
                crate::toggle_mini_window(cx);
            },
        );
        let skip_btn = icon_button(
            "mini-skip",
            small(Icon::Skip),
            &theme,
            window,
            cx,
            on_model(&self.model, |m, cx| m.skip_phase(cx)),
        );

        let clock: AnyElement = match &tide {
            Some(tide) => {
                let long = clock_text.matches(':').count() > 1;
                let cap = if long { 25. } else { 32. };
                div()
                    .flex_none()
                    .w(px(clock_width(&clock_text) * cap))
                    .h(px(cap * 1.1))
                    .child(tide.digits(&clock_text, cap, &theme))
                    .into_any_element()
            }
            None => div()
                .text_size(px(28.))
                .line_height(px(32.))
                .font(clock_font(FontWeight::LIGHT))
                .child(clock_text)
                .into_any_element(),
        };
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .when(wet, |d| d.gap(px(6.)))
            .child(clock)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .ellipsis_child(caption),
            );
        // Frames painted by GPUI, where the scene has no layer of its own.
        let picture = self.water.image().cloned().map(|image| {
            img(ImageSource::Render(image))
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
                .rounded(CAPSULE)
        });

        let corners = if wet { CAPSULE } else { radius::CARD };
        div()
            .id("mini")
            .key_context("Enki")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(if wet { 20. } else { 14. }))
            .pr(px(10.))
            .font_family(UI_FONT)
            .text_color(theme.text)
            .relative()
            .map(|d| {
                if wet {
                    let bare = picture.is_none() && !scene::has_own_layer();
                    d.when(bare, |d| d.bg(theme.window_bg)).children(picture)
                } else if theme.native_glass {
                    d.child(glass::sheet("mini", radius::CARD, &theme))
                } else {
                    d.bg(theme.window_bg)
                }
            })
            .when(client_decorated, |d| {
                d.border_1().border_color(theme.border_strong)
            })
            .rounded(corners)
            .window_control_area(WindowControlArea::Drag)
            .when(client_decorated, |d| self.drag.attach(d))
            .children(tide.as_ref().map(Tide::pointer))
            .map(|d| {
                let buttons = div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(expand_btn)
                    .child(skip_btn);
                if wet {
                    d.child(words).child(toggle).child(buttons)
                } else {
                    d.child(toggle).child(words).child(buttons)
                }
            })
            .children(tide.as_ref().map(Tide::commit))
            .child(
                canvas(|_, _, _| {}, |_, _, window, _| native::glass_end(window))
                    .absolute()
                    .size_0(),
            )
    }
}
