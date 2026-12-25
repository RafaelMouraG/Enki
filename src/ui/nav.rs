//! The way from page to page: a bar of glass at the left with a symbol for each.
//! The scene draws it, with a lens that slides from one to the other (see
//! `scene::nav`); without the scene GPUI draws a plainer one. While the pointer is
//! on a symbol its name comes out of the bar like a drop.
//!
//! Put away, the bar comes back while the pointer is at the edge of the window.

use std::time::Instant;

use gpui::{
    canvas, div, point, prelude::*, px, size, AnyElement, App, Bounds, ContentMask, Context,
    DispatchPhase, FontWeight, MouseButton, MouseExitEvent, Pixels, Point, SharedString, TextRun,
    Window,
};

use crate::{
    assets::Icon,
    motion::Spring,
    native::{self, Haptic},
    scene::{
        glass::Cut,
        nav::{NavBox, HEIGHT, ITEMS, RADIUS, STEP, WIDTH},
    },
    state::{Page, SettingsSection},
    theme::{tabular_font, with_alpha, Theme},
    ui::{
        components::icon_sized,
        glass::{self, Shape},
        lerp, on_model,
        pill::pill,
        root::{Parts, RootView, TITLEBAR_HEIGHT},
    },
};

/// What pages keep free for the bar.
pub const ROOM: f32 = 92.;
/// Its middle, from the edge of the window.
pub const CENTER: f32 = 46.;
/// Where the pointer brings it back. On Linux the first few are for resizing.
const EDGE: f32 = 16.;
/// How long the pointer rests on a symbol before it says its name.
const DELAY: f32 = 0.28;

const PAGES: [(Page, &str, Icon); ITEMS] = [
    (Page::Timer, "Timer", Icon::Clock),
    (Page::Tasks, "Tarefas", Icon::ListChecks),
    (Page::Stats, "Estatísticas", Icon::Chart),
    (Page::Wrapped, "Wrapped", Icon::Music),
    (Page::Settings(SettingsSection::General), "Configurações", Icon::Settings),
];

/// What the bar remembers between frames.
pub struct Bar {
    /// The symbol under the pointer, and since when.
    over: Option<(usize, Instant)>,
    /// The pointer is at the edge of the window, or on the bar.
    near: bool,
    on: bool,
    /// 1 with the bar out though it was put away.
    peek: Spring,
    name: Name,
    moving: bool,
    last: Option<Instant>,
}

/// The drop next to the bar.
struct Name {
    item: usize,
    /// 0 inside of the bar, 1 next to it.
    out: Spring,
    y: Spring,
    width: Spring,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            over: None,
            near: false,
            on: false,
            peek: Spring::new(0., 2., 0.9),
            name: Name {
                item: 0,
                out: Spring::new(0., 2.7, 0.8),
                y: Spring::new(0., 3.6, 0.86),
                width: Spring::new(0., 3.6, 0.9),
            },
            moving: false,
            last: None,
        }
    }
}

impl Bar {
    /// Moves everything along; true while something is still on its way. It's `held`
    /// out by what comes along with it. `middle` is where a symbol is and `wide` how
    /// wide its name.
    fn step(
        &mut self,
        open: bool,
        held: bool,
        instant: bool,
        middle: impl Fn(usize) -> f32,
        wide: impl Fn(usize) -> f32,
    ) -> bool {
        let now = Instant::now();
        let last = self.last.replace(now);
        let dt = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if self.moving { dt.min(1. / 30.) } else { 1. / 120. };
        self.peek.target = f32::from(u8::from((self.near || self.on || held) && !open));

        let name = &mut self.name;
        let mut waiting = false;
        let mut out = false;
        if let Some((item, since)) = self.over {
            // Once one is out the others don't make anyone wait.
            let ready = name.out.value > 0.2 || instant;
            out = ready || now.saturating_duration_since(since).as_secs_f32() > DELAY;
            waiting = !out;
            if out {
                name.item = item;
            }
        }
        if name.out.value < 0.02 {
            name.y.jump(middle(name.item));
            name.width.jump(wide(name.item));
        }
        name.y.target = middle(name.item);
        name.width.target = wide(name.item);
        name.out.target = f32::from(u8::from(out));

        self.moving = waiting;
        for (spring, close) in [
            (&mut self.peek, 0.002),
            (&mut name.out, 0.004),
            (&mut name.y, 0.1),
            (&mut name.width, 0.1),
        ] {
            if instant || last.is_none() || spring.settled(close) {
                spring.jump(spring.target);
            } else {
                spring.step(dt);
                self.moving = true;
            }
        }
        self.moving
    }

    /// How far out it is.
    pub fn shown(&self, parts: &Parts) -> f32 {
        parts.nav.value.max(self.peek.value)
    }

    /// The same in a frame, which is when the scene gets to it.
    fn soon(&self, parts: &Parts) -> f32 {
        soon(parts.nav).max(soon(self.peek))
    }

    fn leave(&mut self) -> bool {
        let there = self.near || self.on || self.over.is_some();
        (self.near, self.on, self.over) = (false, false, None);
        there
    }
}

fn soon(mut spring: Spring) -> f32 {
    spring.step(1. / 60.)
}

fn same(a: Page, b: Page) -> bool {
    std::mem::discriminant(&a) == std::mem::discriminant(&b)
}

/// What a page is called, and something worth knowing about it.
fn label(item: usize, view: &RootView, cx: &App) -> (SharedString, Option<SharedString>) {
    let enki = view.model.read(cx);
    let about = match PAGES[item].0 {
        Page::Timer => {
            // The timer page shows it itself, larger.
            let hidden = enki.page != Page::Timer && !enki.timer.is_idle();
            hidden.then(|| enki.clock_text())
        }
        Page::Tasks => match enki.open_tasks().count() {
            0 => None,
            count => Some(count.to_string()),
        },
        _ => None,
    };
    (PAGES[item].1.into(), about.map(SharedString::from))
}

/// `height` is the window's.
pub fn render(
    view: &mut RootView,
    height: f32,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let theme = Theme::get(cx).clone();
    let model = view.model.clone();
    let (page, open) = {
        let enki = model.read(cx);
        (enki.page, enki.settings.sidebar_open)
    };
    let current = PAGES.iter().position(|(to, ..)| same(*to, page)).unwrap_or(0);
    let top = ((TITLEBAR_HEIGHT + height - HEIGHT) / 2.).max(TITLEBAR_HEIGHT);
    let middle = |item: usize| top + HEIGHT / 2. + (item as f32 - (ITEMS - 1) as f32 / 2.) * STEP;

    let shaped = |text: SharedString, color, font, window: &mut Window| {
        let run = TextRun {
            len: text.len(),
            font,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window.text_system().shape_line(text, px(13.5), &[run], None)
    };
    let words = |item: usize, ink: f32, view: &RootView, window: &mut Window, cx: &App| {
        let (name, about) = label(item, view, cx);
        let mut font = window.text_style().font();
        font.weight = FontWeight::MEDIUM;
        let [text, muted] = [theme.text, theme.text_muted].map(|c| with_alpha(c, c.a * ink));
        let name = shaped(name, text, font, window);
        let about = about.map(|about| shaped(about, muted, tabular_font(), window));
        (name, about)
    };
    let widths: Vec<f32> = (0..ITEMS)
        .map(|item| {
            let (name, about) = words(item, 1., view, window, cx);
            let about = about.map_or(0., |about| f32::from(about.width) + 8.);
            f32::from(name.width) + about + 28.
        })
        .collect();

    let held = view.player.over;
    let bar = &mut view.bar;
    if bar.step(open, held, theme.reduce_motion, middle, |item| widths[item]) {
        window.request_animation_frame();
    }
    let bar = &view.bar;
    let shown = bar.shown(&view.parts);
    let center = lerp(-WIDTH, CENTER, shown);
    let over = bar.over.map(|(item, _)| item);
    let there = shown > 0.01;
    // Pages make room for the bar, but not when it's only there for a moment.
    let in_front = center + WIDTH / 2. > ROOM * view.parts.nav.value + 12.;

    let bends = theme.bends_glass() && (!in_front || glass::shows_through(&theme));
    let drawn = match view.tide.as_ref().filter(|_| bends) {
        Some(tide) => {
            if there {
                tide.stage.place_nav(NavBox {
                    center_x: lerp(-WIDTH, CENTER, bar.soon(&view.parts)),
                    center_y: top + HEIGHT / 2.,
                    current,
                    hovered: over,
                });
            }
            let theme = theme.clone();
            in_front.then(|| {
                let cut = canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let shape = Shape::new(bounds, px(RADIUS));
                        glass::clear(&shape, 1., &theme, window)
                    },
                );
                cut.absolute().inset_0().into_any_element()
            })
        }
        None => there.then(|| plain(current, over, in_front, &theme, window, cx)),
    };

    let name = (bar.name.out.value > 0.02).then(|| {
        let (out, y, width) = (bar.name.out.value, bar.name.y.value, bar.name.width.value);
        let ahead = [bar.name.out, bar.name.y, bar.name.width].map(soon);
        // The words come once there's room for them.
        let ink = ((out - 0.55) / 0.35).clamp(0., 1.);
        let (name, about) = words(bar.name.item, ink, view, window, cx);
        let theme = theme.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let edge = bounds.origin + point(px(center + WIDTH / 2.), px(0.));
                let shape = drop_shape(edge, out, y, width);
                let ahead = drop_shape(edge, ahead[0], ahead[1], ahead[2]);
                let alpha = (out * 4.).clamp(0., 1.);
                glass::paint_over(&shape, &ahead, Cut::Menu, alpha, &theme, window);
                if ink <= 0. {
                    return;
                }
                let line = px(18.);
                let bounds = shape.bounds;
                let at = bounds.origin + point(px(14.), (bounds.size.height - line) / 2.);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let _ = name.paint(at, line, window, cx);
                    if let Some(about) = about {
                        let at = at + point(name.width + px(8.), px(0.));
                        let _ = about.paint(at, line, window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    });

    let left = cx.listener(|view, _: &MouseExitEvent, _, cx| {
        let on_player = std::mem::take(&mut view.player.over);
        if view.bar.leave() || on_player {
            cx.notify();
        }
    });
    let places = PAGES.into_iter().enumerate().map(|(item, (to, ..))| {
        div()
            .id(("nav", item))
            .w_full()
            .h(px(STEP))
            .cursor_pointer()
            .on_hover(cx.listener(move |view, entered: &bool, _, cx| {
                match (*entered, view.bar.over) {
                    (true, _) => view.bar.over = Some((item, Instant::now())),
                    (false, Some((was, _))) if was == item => view.bar.over = None,
                    _ => return,
                }
                cx.notify();
            }))
            .when(item != current, |d| {
                d.on_mouse_down(MouseButton::Left, |_, _, _| native::haptic(Haptic::Alignment))
            })
            .on_click(on_model(&model, move |m, cx| {
                // Another click on the settings doesn't leave their section.
                if !same(m.page, to) {
                    m.navigate(to, cx)
                }
            }))
    });
    let bar = there.then(|| {
        div()
            .id("nav-bar")
            .absolute()
            .left(px(center - WIDTH / 2.))
            .top(px(top))
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .py(px((HEIGHT - STEP * ITEMS as f32) / 2.))
            .flex()
            .flex_col()
            .occlude()
            .on_hover(cx.listener(|view, entered: &bool, _, cx| {
                view.bar.on = *entered;
                cx.notify();
            }))
            .children(drawn)
            .children(places)
    });
    // Reaches as far as the bar while that's out, or it would go right away again, and
    // down to the music.
    let reach = if shown > 0.5 { ROOM } else { EDGE };
    let below = if view.player.shows() { height - top } else { HEIGHT + 24. };
    let edge = (!open).then(|| {
        div()
            .id("nav-edge")
            .absolute()
            .left_0()
            .top(px(top - 24.))
            .w(px(reach))
            .h(px(below + 24.))
            .on_hover(cx.listener(|view, entered: &bool, _, cx| {
                view.bar.near = *entered;
                cx.notify();
            }))
    });
    div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    // The bar is next to the edge of the window, and nothing stops
                    // being hovered when the pointer goes out there.
                    window.on_mouse_event(move |event, phase, window, cx| {
                        if phase == DispatchPhase::Capture {
                            left(event, window, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_0(),
        )
        .children(edge)
        .children(name)
        .children(bar)
        .into_any_element()
}

/// The drop with a name: a bulge of the bar at first, then on its own next to it.
/// `edge` is a point on the bar's right side, at the top of the window.
fn drop_shape(edge: Point<Pixels>, out: f32, y: f32, width: f32) -> Shape {
    const TALL: f32 = 32.;
    let grown = out.max(0.);
    let tall = lerp(18., TALL, grown.min(1.));
    let wide = lerp(18., width, (grown * grown).min(1.05)).max(tall);
    let left = lerp(-22., 10., grown);
    let at = edge + point(px(left), px(y - tall / 2.));
    let root = Bounds::new(edge + point(px(-26.), px(y - 13.)), size(px(24.), px(26.)));
    Shape {
        bounds: Bounds::new(at, size(px(wide), px(tall))),
        radius: px(tall / 2.),
        // It lets go when it's out.
        other: (out < 0.98).then_some((root, px(12.))),
        join: lerp(26., 12., grown.min(1.)),
    }
}

/// The bar without the scene.
fn plain(
    current: usize,
    over: Option<usize>,
    in_front: bool,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let highlight = pill("nav", window, cx);
    // Around the highlight, whose corners run alongside the ones of the bar.
    let inset = 3.;
    let corner = px(RADIUS - (WIDTH - STEP) / 2. - inset);
    let symbols = PAGES.iter().enumerate().map(|(item, (.., glyph))| {
        let lit = item == current;
        let ink = match (lit, over == Some(item)) {
            (true, _) => theme.accent_text,
            (_, true) => theme.text,
            _ => theme.text_muted,
        };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(STEP))
            .when(lit, |d| {
                let place = div().absolute().inset(px(inset));
                d.child(place.child(highlight.mark(item)))
            })
            .child(div().relative().child(icon_sized(*glyph, px(20.), ink)))
    });
    let radius = px(RADIUS);
    let base = if in_front {
        let theme = theme.clone();
        let solid = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let shape = Shape::new(bounds, radius);
                glass::paint_over(&shape, &shape, Cut::Panel, 1., &theme, window)
            },
        );
        solid.absolute().inset_0().into_any_element()
    } else {
        glass::pane("nav", radius, Cut::Panel, None, theme)
    };
    div()
        .absolute()
        .inset_0()
        .rounded(radius)
        .child(base)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(highlight.highlight(corner, theme))
                .children(symbols),
        )
        .into_any_element()
}
