//! Small themed building blocks shared by every page.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gpui::{
    div, fill, point, prelude::*, px, size, svg, Animation, AnimationExt as _, AnyElement, App,
    AvailableSpace, Bounds, BoxShadow, ClickEvent, ContentMask, Div, Element, ElementId,
    FontWeight, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton,
    MouseMoveEvent, Pixels, ShapedLine, SharedString, Size, Svg, TextStyle, Window,
};

use crate::{
    assets::Icon,
    native::{self, Haptic},
    scene::glass::Cut,
    theme::{display_font, mix_hsla, radius, with_alpha, Theme},
    ui::{
        glass::{self, Lift},
        pill::{pill, Highlight},
    },
};

/// Smooth cubic deceleration for color, sheen and shadow transitions.
pub fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[derive(Clone)]
struct HoverState {
    hovered: bool,
    from: f32,
    to: f32,
    current: Rc<Cell<f32>>,
    epoch: u64,
}

impl Default for HoverState {
    fn default() -> Self {
        Self {
            hovered: false,
            from: 0.0,
            to: 0.0,
            current: Rc::new(Cell::new(0.0)),
            epoch: 0,
        }
    }
}

/// Interruptible, keyed hover animation handle. Rapid enter/leave transitions
/// pick up from the exact in-flight visual progress with zero jump.
#[derive(Clone)]
pub struct HoverTrack {
    key: SharedString,
    from: f32,
    to: f32,
    current: Rc<Cell<f32>>,
    epoch: u64,
    reduce_motion: bool,
    state: gpui::Entity<HoverState>,
}

impl HoverTrack {
    /// How far along it is, for glass to light up with.
    pub fn lift(&self) -> Lift {
        self.current.clone()
    }

    pub fn on_hover(&self) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let state = self.state.clone();
        let reduce_motion = self.reduce_motion;
        move |entered, _, cx| {
            state.update(cx, |s, cx| {
                if s.hovered == *entered {
                    return;
                }
                s.hovered = *entered;
                let target = if *entered { 1.0 } else { 0.0 };
                s.from = if reduce_motion {
                    target
                } else {
                    s.current.get().clamp(0.0, 1.0)
                };
                s.to = target;
                s.epoch = s.epoch.wrapping_add(1);
                cx.notify();
            });
        }
    }

    /// Runs `apply(el, t)` with `t` smoothly interpolated between `0.0` and `1.0`.
    pub fn animate<E: IntoElement + 'static>(
        &self,
        el: E,
        duration_ms: u64,
        easing: impl Fn(f32) -> f32 + 'static,
        apply: impl Fn(E, f32) -> E + 'static,
    ) -> AnyElement {
        if self.epoch == 0 || self.reduce_motion || (self.to - self.from).abs() < 1e-4 {
            self.current.set(self.to);
            return apply(el, self.to).into_any_element();
        }
        let from = self.from;
        let to = self.to;
        let current = self.current.clone();
        el.with_animation(
            SharedString::from(format!("{}-hv-{}", self.key, self.epoch)),
            Animation::new(Duration::from_millis(duration_ms)).with_easing(easing),
            move |el, delta| {
                let raw = from + (to - from) * delta;
                current.set(raw.clamp(0.0, 1.0));
                apply(el, raw)
            },
        )
        .into_any_element()
    }
}

pub fn hover_track(
    id: impl Into<SharedString>,
    reduce_motion: bool,
    window: &mut Window,
    cx: &mut App,
) -> HoverTrack {
    let key: SharedString = id.into();
    let state = window.use_keyed_state(
        ElementId::Name(format!("hover-track-{key}").into()),
        cx,
        |_, _| HoverState::default(),
    );
    let snap = state.read(cx);
    HoverTrack {
        key,
        from: snap.from,
        to: snap.to,
        current: snap.current.clone(),
        epoch: snap.epoch,
        reduce_motion,
        state,
    }
}

/// Soft, neutral diffused depth shadow for liquid glass controls (never harsh).
/// Only in dark mode: shadows are drawn under the whole shape, and through pale
/// glass they look like dirt.
pub fn glass_shadow(is_dark: bool, rest: f32, t: f32) -> Vec<BoxShadow> {
    let t = t.clamp(0.0, 1.0);
    let strength = rest + (1.0 - rest) * t;
    if strength <= 0.01 || !is_dark {
        return Vec::new();
    }
    let alpha = 0.34 * strength;
    let ambient = 0.16 * strength;
    vec![
        BoxShadow {
            color: with_alpha(gpui::black(), alpha),
            offset: point(px(0.), px(2. + 6. * t)),
            blur_radius: px(10. + 14. * t),
            spread_radius: px(-3. - t),
        },
        BoxShadow {
            color: with_alpha(gpui::black(), ambient),
            offset: point(px(0.), px(1.)),
            blur_radius: px(3. + 2. * t),
            spread_radius: px(0.),
        },
    ]
}

/// Single-line text that truncates with `"…"` to fit its laid-out width.
///
/// Works around a bug in GPUI 0.2.2's `TextLayout::layout`, where
/// `LineWrapper::truncate_line` mutates the captured `Vec<TextRun>` in place
/// across repeated Taffy flexbox measurement passes — causing
/// `MacTextSystem::layout_line` to slice mid-codepoint and panic on multi-byte
/// UTF-8 strings (e.g. accented, fullwidth, or emoji track titles).
pub struct EllipsisText {
    text: SharedString,
}

pub fn ellipsis_text(text: impl Into<SharedString>) -> EllipsisText {
    let raw: SharedString = text.into();
    let text = if raw.contains(['\n', '\r']) {
        SharedString::from(raw.replace(['\r', '\n'], " "))
    } else {
        raw
    };
    EllipsisText { text }
}

fn shape_ellipsis_line(
    text: &SharedString,
    max_width: Option<Pixels>,
    text_style: &TextStyle,
    font_size: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> ShapedLine {
    if text.is_empty() {
        return ShapedLine::default();
    }
    let whole = |window: &mut Window| {
        let run = text_style.to_run(text.len());
        window
            .text_system()
            .shape_line(text.clone(), font_size, &[run], None)
    };
    let display_text = match max_width {
        Some(width) if width <= px(0.) => SharedString::default(),
        Some(width) => {
            // The wrapper adds up single characters. Kerned, the line may well fit.
            let line = whole(window);
            if line.width <= width + px(0.5) {
                return line;
            }
            let mut line_wrapper = cx.text_system().line_wrapper(text_style.font(), font_size);
            // Fresh single run every pass so repeated Taffy measurements never corrupt run lengths.
            let mut scratch_runs = vec![text_style.to_run(text.len())];
            line_wrapper.truncate_line(text.clone(), width, "…", &mut scratch_runs)
        }
        None => return whole(window),
    };
    if display_text.is_empty() {
        return ShapedLine::default();
    }
    let run = text_style.to_run(display_text.len());
    window
        .text_system()
        .shape_line(display_text, font_size, &[run], None)
}

struct EllipsisCache {
    max_width: Option<Pixels>,
    line: ShapedLine,
}

type EllipsisState = Rc<RefCell<Option<EllipsisCache>>>;

pub struct EllipsisTextLayout {
    text_style: TextStyle,
    struck: bool,
    font_size: Pixels,
    line_height: Pixels,
    state: EllipsisState,
}

impl Element for EllipsisText {
    type RequestLayoutState = EllipsisTextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut text_style = window.text_style();
        // GPUI draws these with its underlines, which take things away here (see
        // `glass::clear`).
        let struck = text_style.strikethrough.take().is_some();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = text_style
            .line_height
            .to_pixels(font_size.into(), window.rem_size());
        let state: EllipsisState = Rc::new(RefCell::new(None));

        let layout_id = window.request_measured_layout(Default::default(), {
            let text = self.text.clone();
            let text_style = text_style.clone();
            let state = state.clone();
            move |known_dimensions, available_space, window, cx| {
                let max_width = known_dimensions.width.or(match available_space.width {
                    AvailableSpace::Definite(w) => Some(w),
                    AvailableSpace::MinContent => {
                        return Size {
                            width: px(0.),
                            height: line_height,
                        };
                    }
                    AvailableSpace::MaxContent => None,
                });
                let line = shape_ellipsis_line(&text, max_width, &text_style, font_size, window, cx);
                let width = match max_width {
                    Some(w) => line.width.min(w).ceil(),
                    None => line.width.ceil(),
                };
                *state.borrow_mut() = Some(EllipsisCache { max_width, line });
                Size {
                    width,
                    height: line_height,
                }
            }
        });

        (
            layout_id,
            EllipsisTextLayout {
                text_style,
                struck,
                font_size,
                line_height,
                state,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let needs_reshape = {
            let guard = layout_state.state.borrow();
            match guard.as_ref() {
                Some(EllipsisCache {
                    max_width: Some(w), ..
                }) if (*w - bounds.size.width).abs() < px(0.5) => false,
                Some(EllipsisCache {
                    max_width: None,
                    line,
                }) if line.width <= bounds.size.width + px(0.5) => false,
                _ => true,
            }
        };
        if needs_reshape {
            // 0.5px slack avoids ellipsizing a line whose measured width rounded up to bounds.
            let line = shape_ellipsis_line(
                &self.text,
                Some(bounds.size.width + px(0.5)),
                &layout_state.text_style,
                layout_state.font_size,
                window,
                cx,
            );
            *layout_state.state.borrow_mut() = Some(EllipsisCache {
                max_width: Some(bounds.size.width),
                line,
            });
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(cache) = layout_state.state.borrow().as_ref() {
            let clip = bounds.intersect(&window.content_mask().bounds);
            if clip.size.width > px(0.) && clip.size.height > px(0.) {
                window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                    let (line, tall) = (&cache.line, layout_state.line_height);
                    let _ = line.paint(bounds.origin, tall, window, cx);
                    if layout_state.struck {
                        // Halfway up the small letters.
                        let baseline = (tall + line.ascent - line.descent) / 2.;
                        let y = bounds.top() + baseline - line.ascent * 0.28;
                        let at = point(bounds.left(), y);
                        let through = Bounds::new(at, size(line.width, px(1.)));
                        window.paint_quad(fill(through, layout_state.text_style.color));
                    }
                });
            }
        }
    }
}

impl IntoElement for EllipsisText {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// Single-line text with an ellipsis (`"…"`), safe across multi-pass flexbox
/// layout and multi-byte UTF-8 text.
pub trait StyledExt: Styled + ParentElement + Sized {
    fn ellipsis_child(self, text: impl Into<SharedString>) -> Self {
        self.overflow_hidden().child(ellipsis_text(text))
    }
}

impl<T: Styled + ParentElement> StyledExt for T {}

pub trait SurfaceExt: Styled + ParentElement + Sized {
    /// Makes a card of it. Call it on a `relative` element before adding other
    /// children.
    fn surface(self, key: impl Into<SharedString>, radius: Pixels, theme: &Theme) -> Self {
        self.child(glass::sheet(key, radius, theme))
    }
}

impl<T: Styled + ParentElement> SurfaceExt for T {}

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Moves a client-decorated window when its title area is dragged. The move
/// starts once the pointer travels a few pixels with the button held, not on
/// the press: on Wayland the compositor grabs the pointer for the move, which
/// would swallow clicks on the buttons inside the area. Keep one per view so
/// the press survives re-renders.
#[derive(Clone, Default)]
pub struct WindowDrag(Rc<std::cell::Cell<Option<gpui::Point<Pixels>>>>);

impl WindowDrag {
    const THRESHOLD: Pixels = px(4.);

    pub fn attach<E: InteractiveElement>(&self, area: E) -> E {
        let (press, origin) = (self.0.clone(), self.0.clone());
        area.on_mouse_down(MouseButton::Left, move |event, _, _| {
            press.set(Some(event.position))
        })
        .on_mouse_move(move |event: &MouseMoveEvent, window, _| {
            let Some(start) = origin.get() else { return };
            if event.pressed_button != Some(MouseButton::Left) {
                origin.set(None);
            } else if (event.position.x - start.x).abs() > Self::THRESHOLD
                || (event.position.y - start.y).abs() > Self::THRESHOLD
            {
                origin.set(None);
                window.start_window_move();
            }
        })
    }
}

pub fn icon(icon: Icon) -> Svg {
    svg().path(icon.path()).size(px(16.)).flex_none()
}

pub fn icon_sized(icon: Icon, size: Pixels, color: Hsla) -> Svg {
    svg()
        .path(icon.path())
        .size(size)
        .flex_none()
        .text_color(color)
}

/// A symbol like the ones in the bar of pages: one part of it lights up when it's the
/// current one.
pub fn symbol(glyph: Icon, size: f32, lit: bool, hovered: bool, theme: &Theme) -> Div {
    let rest = if theme.is_dark { 0.66 } else { 0.84 };
    let ink = if lit || hovered { 1. } else { rest };
    let spark = glyph.spark().filter(|_| lit);
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(icon_sized(glyph, px(size), theme.text.opacity(ink)))
        .children(spark.map(|spark| {
            let spark = icon_sized(spark, px(size), theme.lit.mark);
            spark.absolute().top_0().left_0()
        }))
}

/// A symbol to press.
#[derive(Clone, Copy)]
pub struct Symbol {
    pub glyph: Icon,
    pub size: f32,
    /// How big the button around it is.
    pub room: f32,
    /// Its color until the pointer is on it.
    pub ink: Hsla,
}

/// A tile with a symbol. Its glass is only there with the pointer.
pub fn icon_button(
    id: impl Into<SharedString>,
    symbol: Symbol,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let id: SharedString = id.into();
    let track = hover_track(id.clone(), theme.reduce_motion, window, cx);
    let Symbol { glyph, size, room, ink } = symbol;
    let corners = radius::of(room);
    let lit = theme.text;
    let drawn = track.animate(div().relative(), 220, ease_out_cubic, move |d, t| {
        let ink = mix_hsla(ink, lit, t.clamp(0., 1.));
        d.child(icon_sized(glyph, px(size), ink))
    });
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(room))
        .rounded(corners)
        .cursor_pointer()
        .active(|s| s.opacity(0.8))
        .on_hover(track.on_hover())
        .on_click(on_click)
        .child(glass::knob(corners, true, Some(track.lift()), theme))
        .child(drawn)
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Secondary,
    Danger,
    Ghost,
}

/// A tile with a label. Made of glass, except for the ones that can stay in the
/// background until the pointer is on them.
pub fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    let track = hover_track(id.clone(), theme.reduce_motion, window, cx);
    let (ink, lit) = match kind {
        ButtonKind::Secondary => (theme.text, theme.text),
        ButtonKind::Danger => (theme.danger, theme.danger),
        ButtonKind::Ghost => (theme.text_muted, theme.text),
    };
    let words = track.animate(
        div()
            .relative()
            .flex()
            .items_center()
            .h_full()
            .px(px(16.))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM),
        230,
        ease_out_cubic,
        move |d, t| {
            d.text_color(mix_hsla(ink, lit, t.clamp(0., 1.)))
                .child(label.clone())
        },
    );
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .h(px(34.))
        .rounded(radius::TILE)
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_hover(track.on_hover())
        .on_click(on_click)
        .child(glass::knob(
            radius::TILE,
            kind == ButtonKind::Ghost,
            Some(track.lift()),
            theme,
        ))
        .child(words)
        .into_any_element()
}

/// A rounded group of rows, Zeron's settings card.
pub fn card(key: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .min_w_0()
        .rounded(radius::CARD)
        .surface(key, radius::CARD, theme)
        .overflow_hidden()
}

/// One labeled row inside a card. Rows after the first get a hairline on top.
pub fn setting_row(
    theme: &Theme,
    first: bool,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(16.))
        .gap_y(px(10.))
        .px(px(16.))
        .py(px(12.))
        .min_h(px(56.))
        .when(!first, |d| d.border_t_1().border_color(theme.border))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w(px(150.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(title.into()),
                )
                .when_some(description, |d, desc| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(theme.text_muted)
                            .child(desc),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .max_w_full()
                .items_center()
                .gap(px(8.))
                .child(control),
        )
}

pub fn section_label(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .text_color(theme.text_muted)
        .pt(px(8.))
        .pb(px(10.))
        .child(text.into())
}

/// A section's label with something about it on the right.
pub fn section_header(
    theme: &Theme,
    text: impl Into<SharedString>,
    about: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(12.))
        .child(section_label(theme, text))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(about),
        )
}

/// A headline number, with its digits large and its units small: `2 h 16 min`.
pub fn figure(value: &str, size: f32, theme: &Theme) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(size * 0.15))
        .whitespace_nowrap()
        .children(value.split_whitespace().enumerate().map(|(ix, word)| {
            let number = word.starts_with(|c: char| c.is_ascii_digit());
            div()
                .when(number && ix > 0, |d| d.ml(px(size * 0.12)))
                .map(|d| {
                    if number {
                        d.text_size(px(size))
                            .line_height(px(size * 1.15))
                            .font(display_font())
                            .text_color(theme.text)
                    } else {
                        d.text_size(px((size * 0.5).max(12.)))
                            .text_color(theme.text_muted)
                    }
                })
                .child(SharedString::from(word.to_string()))
        }))
}

/// A [`figure`] that counts up from zero when it first shows.
pub fn count_up(
    id: impl Into<SharedString>,
    value: f32,
    size: f32,
    theme: &Theme,
    format: impl Fn(f32) -> String + 'static,
) -> AnyElement {
    if theme.reduce_motion {
        return figure(&format(value), size, theme).into_any_element();
    }
    let theme = theme.clone();
    div()
        .with_animation(
            id.into(),
            Animation::new(Duration::from_millis(900)).with_easing(|t| 1. - (1. - t).powi(4)),
            move |el, t| el.child(figure(&format(value * t), size, &theme)),
        )
        .into_any_element()
}

pub struct SegmentOption {
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub selected: bool,
    pub on_click: ClickHandler,
}

/// A bar of glass with a tile for each option. The one that's lit is the current one,
/// and the light flows to the next one. `floating` ones are right in front of the
/// water, not in a page that scrolls.
pub fn segmented(
    id: impl Into<SharedString>,
    floating: bool,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
    options: Vec<SegmentOption>,
) -> Div {
    const PAD: f32 = 4.;
    const TALL: f32 = 28.;
    let id: SharedString = id.into();
    let highlight = pill(id.clone(), window, cx);
    let around = radius::of(TALL + 2. * PAD);
    let corners = around - px(PAD);
    let mut items = Vec::with_capacity(options.len());
    for (ix, opt) in options.into_iter().enumerate() {
        let seg_id = SharedString::from(format!("{id}-{ix}"));
        let track = hover_track(seg_id.clone(), theme.reduce_motion, window, cx);
        let selected = opt.selected;
        let is_dark = theme.is_dark;
        let hover_bg = with_alpha(gpui::white(), if is_dark { 0.09 } else { 0.45 });
        let rest_bg = with_alpha(gpui::white(), 0.0);
        let text = theme.text;
        let muted = theme.text_muted;
        let glyph = opt.icon;
        let label = opt.label;
        let visual = track.animate(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(6.))
                .h_full()
                .px(px(14.))
                .rounded(corners)
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
            210,
            ease_out_cubic,
            move |d, t| {
                let tc = if selected { 1.0 } else { t.clamp(0.0, 1.0) };
                let fg = mix_hsla(muted, text, tc);
                d.when(!selected, |d| d.bg(mix_hsla(rest_bg, hover_bg, tc)))
                    .text_color(fg)
                    .when_some(glyph, |d, g| d.child(icon(g).size(px(14.)).text_color(fg)))
                    .child(div().relative().child(label.clone()))
            },
        );
        items.push(
            div()
                .id(seg_id)
                .relative()
                .flex_none()
                .h(px(TALL))
                .rounded(corners)
                .cursor_pointer()
                .on_hover(track.on_hover())
                .when(!selected, |d| {
                    d.on_mouse_down(gpui::MouseButton::Left, |_, _, _| {
                        native::haptic(Haptic::Alignment)
                    })
                })
                .on_click(opt.on_click)
                .when(selected, |d| d.child(highlight.mark(ix)))
                .child(visual)
                .into_any_element(),
        );
    }

    div()
        .relative()
        .flex()
        .flex_none()
        .max_w_full()
        .items_center()
        .gap(px(2.))
        .p(px(PAD))
        .rounded(around)
        .child(if floating {
            glass::pane(format!("{id}-glass"), around, Cut::Panel, None, theme)
        } else {
            glass::sheet(format!("{id}-glass"), around, theme)
        })
        .child(highlight.highlight(corners, Highlight::Lit, theme))
        .children(items)
}

pub fn keycap(theme: &Theme, key: impl Into<SharedString>) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(26.))
        .h(px(26.))
        .px(px(7.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(glass::knob(radius::of(26.), false, None, theme))
        .child(div().relative().child(key.into()))
}

pub fn page_title(theme: &Theme, title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(27.))
        .font(display_font())
        .text_color(theme.text)
        .child(title.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsis_text_flattens_newlines_and_preserves_multibyte_unicode() {
        let single = ellipsis_text("Linha 1\nLinha 2\r\nLinha 3");
        assert_eq!(single.text.as_ref(), "Linha 1 Linha 2  Linha 3");

        let morse = "－･･ ･－ －･ －･－･ ･ －－ ･ － －－－ － ････ ･ ･ －･ －･･ －－－ ･･－･ ･－･･ －－－ ･･･－ ･";
        let el = ellipsis_text(morse);
        assert_eq!(el.text.as_ref(), morse);
    }
}
