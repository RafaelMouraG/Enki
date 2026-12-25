//! The way from page to page: a bar of glass at the left with a symbol for each.
//! The scene draws it, with a lens that slides from one to the other (see
//! `scene::nav`); without the scene GPUI draws a plainer one. While the pointer is
//! on a symbol its name comes out of the bar like a drop.
//!
//! Put away, the bar comes back while the pointer is at the edge of the window.

use std::time::Instant;

use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Context, DispatchPhase, MouseButton,
    MouseExitEvent, SharedString, Window,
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
    theme::Theme,
    ui::{
        components::symbol,
        glass::{self, Shape},
        lerp,
        name::{Name, Side, Words},
        on_model,
        pill::{pill, Highlight},
        root::{Parts, RootView, TITLEBAR_HEIGHT},
    },
};

/// What pages keep free for the bar.
pub const ROOM: f32 = 92.;
/// Its middle, from the edge of the window.
pub const CENTER: f32 = 46.;
/// Where the pointer brings it back. On Linux the first few are for resizing.
const EDGE: f32 = 16.;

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

impl Default for Bar {
    fn default() -> Self {
        Self {
            over: None,
            near: false,
            on: false,
            peek: Spring::new(0., 2., 0.9),
            name: Name::default(),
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

        self.moving = self.name.step(self.over, now, dt, instant, middle, wide);
        let peek = &mut self.peek;
        if instant || last.is_none() || peek.settled(0.002) {
            peek.jump(peek.target);
        } else {
            peek.step(dt);
            self.moving = true;
        }
        self.moving
    }

    /// How far out it is.
    pub fn shown(&self, parts: &Parts) -> f32 {
        parts.nav.value.max(self.peek.value)
    }

    fn leave(&mut self) -> bool {
        let there = self.near || self.on || self.over.is_some();
        (self.near, self.on, self.over) = (false, false, None);
        there
    }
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

    let words = |item: usize, ink: f32, view: &RootView, window: &mut Window, cx: &App| {
        let (name, about) = label(item, view, cx);
        Words::new(name, about, ink, &theme, window)
    };
    let widths: Vec<f32> = (0..ITEMS)
        .map(|item| words(item, 1., view, window, cx).width())
        .collect();

    let held = view.player.drop.over;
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
                    center_x: center,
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

    let name = &bar.name;
    let name = name.shows().then(|| {
        let words = words(name.item, name.ink(), view, window, cx);
        name.render(Side::Right, center + WIDTH / 2., words, &theme)
    });

    let left = cx.listener(|view, _: &MouseExitEvent, _, cx| {
        let on_player = std::mem::take(&mut view.player.drop.over);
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
    let below = if view.player.drop.shows() { height - top } else { HEIGHT + 24. };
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
            .child(symbol(*glyph, 22., lit, over == Some(item), theme))
    });
    let radius = px(RADIUS);
    let base = if in_front {
        let theme = theme.clone();
        let solid = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let shape = Shape::new(bounds, radius);
                glass::paint_over(&shape, Cut::Panel, 1., &theme, window)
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
                .child(highlight.highlight(corner, Highlight::Lit, theme))
                .children(symbols),
        )
        .into_any_element()
}
