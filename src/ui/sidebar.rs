//! The sidebar: a scale on the left wall of the tank, facing the one that sets the
//! minutes. Every page is a mark on it and a pearl rests at the current one. There's
//! no panel: the names stand right in front of the water, which keeps calm behind
//! them. Closed, only the marks are left, and the names come out while the pointer is
//! near.
//!
//! The marks are like a surface of their own: they swell at the pearl and around the
//! pointer, and push the names along.

use std::time::Instant;

use gpui::{
    canvas, div, fill, point, prelude::*, px, size, AnyElement, App, Bounds, BoxShadow, Context,
    Corners, DispatchPhase, Entity, FontWeight, MouseButton, MouseExitEvent, MouseMoveEvent,
    Pixels, Point, SharedString, Window,
};

use crate::{
    motion::Spring,
    native::{self, Haptic},
    scene::{Look, Lull, SceneEvent, GAUGE_TOP},
    state::{Enki, Page, SettingsSection},
    theme::{display_font, tabular_font, with_alpha, Theme},
    ui::{
        components::{ease_out_cubic, ClickHandler, StyledExt as _},
        lerp, on_model,
        pearl::{self, Pearl},
        player,
        root::RootView,
        Room,
    },
};

/// Where the marks start, in line with the traffic lights.
const WALL: f32 = 18.;
/// From one mark to the next; everything on the scale is on one of them.
const GRAIN: f32 = 9.;
/// The first page is level with the top of the other scale.
const TOP: f32 = GAUGE_TOP;
const PAGE_STEP: f32 = 4. * GRAIN;
const ITEM_STEP: f32 = 3. * GRAIN;
/// From the last page to the first task.
const BREAK: f32 = 5. * GRAIN;
/// How many marks it takes to fade out past both ends.
const FADE: f32 = 4.;
/// Where names start when nothing pushes them.
const NAME_X: f32 = 46.;
const MAX_TASKS: usize = 8;

/// Room the marks take. A closed sidebar keeps as much free on both sides.
pub const MARKS: f32 = 56.;
/// Room for the names of the pages.
pub const NAMES: f32 = 176.;
/// Room for the names of tasks, unless the page begins before that.
const TASKS: f32 = 224.;

/// How much free room the names keep to what's next to them.
const CLEAR: f32 = 8.;

/// How strong a name is that's neither the current one nor under the pointer.
const REST: f32 = 0.78;

/// How high a surface stands this far `away` from the top of a crest.
fn crest(away: f32, wide: f32) -> f32 {
    (-0.5 * (away / wide).powi(2)).exp()
}

/// What goes below the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    /// The sections of the settings.
    Sections,
    /// The open tasks, to pick the one to work on.
    Tasks,
}

/// What the scale remembers between frames.
pub struct Rail {
    /// Where the pointer is, while it's at the scale.
    over: Option<f32>,
    /// The crest around it: where it is and how high, 0..=1.
    crest: Spring,
    swell: Spring,
    pearl: Spring,
    /// 1 with the names out though the sidebar is closed.
    peek: Spring,
    inside: Option<Inside>,
    /// How far that has come out.
    unfold: Spring,
    /// Where the scale ends.
    end: Spring,
    look: Pearl,
    last: Option<Instant>,
}

impl Default for Rail {
    fn default() -> Self {
        Self {
            over: None,
            crest: Spring::new(TOP, 5., 1.),
            swell: Spring::new(0., 2.4, 1.),
            pearl: Spring::new(TOP, 2.3, 0.74),
            peek: Spring::new(0., 1.9, 1.),
            inside: None,
            unfold: Spring::new(0., 1.7, 1.),
            end: Spring::new(TOP, 2.2, 1.),
            look: Pearl::default(),
            last: None,
        }
    }
}

impl Rail {
    /// Moves everything along; true while something is still on its way.
    fn step(
        &mut self,
        pearl: f32,
        end: f32,
        inside: Option<Inside>,
        closed: bool,
        instant: bool,
    ) -> bool {
        let now = Instant::now();
        let last = self.last.replace(now);
        let dt = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());

        if let Some(y) = self.over {
            if self.swell.value < 0.02 {
                self.crest.jump(y);
            }
            self.crest.target = y;
        }
        let near = self.over.is_some();
        self.swell.target = f32::from(u8::from(near && !instant));
        self.peek.target = f32::from(u8::from(near && closed));
        self.pearl.target = pearl;
        self.end.target = end;
        if inside.is_some() && inside != self.inside {
            self.inside = inside;
            self.unfold.jump(0.);
        }
        self.unfold.target = f32::from(u8::from(inside.is_some()));

        let mut moving = false;
        for (spring, close) in [
            (&mut self.crest, 0.2),
            (&mut self.swell, 0.004),
            (&mut self.pearl, 0.05),
            (&mut self.peek, 0.004),
            (&mut self.unfold, 0.004),
            (&mut self.end, 0.2),
        ] {
            if instant || last.is_none() || spring.settled(close) {
                spring.jump(spring.target);
            } else {
                spring.step(dt.min(1. / 30.));
                moving = true;
            }
        }
        if self.unfold.value == 0. {
            self.inside = None;
        }
        moving
    }

    /// How much the pointer raises the surface at `y`.
    fn swell(&self, y: f32) -> f32 {
        self.swell.value * crest(y - self.crest.value, 18.)
    }

    /// How long a mark at `y` is that has this length in still water.
    fn length(&self, still: f32, y: f32) -> f32 {
        still + 14. * crest(y - self.pearl.value, 11.) + 9. * self.swell(y)
    }

    /// Where a name at `y` starts: clear of the pearl.
    fn name_x(&self, y: f32) -> f32 {
        NAME_X + 18. * crest(y - self.pearl.value, 11.) + 8. * self.swell(y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rank {
    Page,
    Item,
}

/// Something to go to or to pick.
struct Mark {
    id: SharedString,
    label: SharedString,
    trailing: Option<SharedString>,
    rank: Rank,
    /// Its middle, from the top of the window.
    y: f32,
    /// The current one, or what that belongs to.
    lit: bool,
    on_click: ClickHandler,
}

impl Mark {
    fn step(&self) -> f32 {
        match self.rank {
            Rank::Page => PAGE_STEP,
            Rank::Item => ITEM_STEP,
        }
    }
}

const PAGES: usize = 5;

fn page_y(ix: usize) -> f32 {
    TOP + ix as f32 * PAGE_STEP
}

fn item_y(inside: Inside, ix: usize) -> f32 {
    let first = match inside {
        // They belong to the last page.
        Inside::Sections => ITEM_STEP,
        Inside::Tasks => BREAK,
    };
    page_y(PAGES - 1) + first + ix as f32 * ITEM_STEP
}

/// What the page and the pointer call for below the pages.
fn wanted(view: &RootView, cx: &App) -> Option<Inside> {
    let enki = view.model.read(cx);
    match enki.page {
        Page::Settings(_) => Some(Inside::Sections),
        // Only on the way to them, or they'd crowd the clock.
        Page::Timer if view.rail.over.is_some() && enki.open_tasks().next().is_some() => {
            Some(Inside::Tasks)
        }
        _ => None,
    }
}

/// How far names reach. Closed, they may come out over a page that begins there.
fn reach(room: &Room, open: bool, inside: Option<Inside>) -> (f32, bool) {
    let covering = !open && room.start < NAMES - CLEAR;
    let reach = match inside {
        Some(Inside::Tasks) if covering => TASKS,
        Some(Inside::Tasks) => TASKS.min(room.start - 4. * CLEAR),
        _ => NAMES,
    };
    (reach, covering)
}

/// Where the water is calm because names stand in front of it.
pub fn lull(view: &RootView, room: &Room, cx: &App) -> Option<Lull> {
    let enki = view.model.read(cx);
    let open = enki.settings.sidebar_open;
    if !open && view.rail.over.is_none() {
        return None;
    }
    let inside = wanted(view, cx);
    let (reach, covering) = reach(room, open, inside);
    let far = reach + 100.;
    let far = if covering { far } else { far.min(room.start - CLEAR) };
    let last = inside.map_or(page_y(PAGES - 1), |inside| {
        let count = match inside {
            Inside::Sections => SettingsSection::ALL.len(),
            Inside::Tasks => enki.open_tasks().count().min(MAX_TASKS),
        };
        item_y(inside, count - 1)
    });
    Some(Lull {
        near: (reach * 0.8).min(far - 60.),
        far,
        bottom: last + ITEM_STEP / 2.,
    })
}

/// `offset` is where the window starts inside its shadow.
pub fn render(
    view: &mut RootView,
    room: &Room,
    offset: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let model = view.model.clone();
    let open = view.parts.sidebar.value.clamp(0., 1.);
    let wanted = wanted(view, cx);
    let (page, is_open, accent, clock, now_playing, over_image) = {
        let theme = Theme::get(cx);
        let enki = model.read(cx);
        let away = enki.page != Page::Timer;
        (
            enki.page,
            enki.settings.sidebar_open,
            match &enki.cover {
                // Like the page.
                Some(cover) if enki.page == Page::Wrapped => theme.around(cover.tint).accent,
                _ => theme.phase_color(enki.timer.phase().is_break()),
            },
            // The timer page shows both itself, larger.
            (away && !enki.timer.is_idle()).then(|| SharedString::from(enki.clock_text())),
            enki.now_playing.clone().filter(|_| away),
            enki.wallpaper.is_some() && !theme.scene,
        )
    };
    let theme = Theme::get(cx).clone();
    let theme = &theme;

    let inside = wanted.or(view.rail.inside);
    let items = inside.map_or(Vec::new(), |inside| match inside {
        Inside::Sections => sections(page, &model),
        Inside::Tasks => tasks(&model, cx),
    });
    let pages = pages(page, clock.clone(), &model, cx);
    let end = match wanted {
        Some(_) => items.last().map_or(page_y(PAGES - 1), |item| item.y),
        None => page_y(PAGES - 1),
    };
    // The most precise place there is.
    let current = match page {
        Page::Settings(_) => items.iter().find(|item| item.lit),
        _ => pages.iter().find(|page| page.lit),
    };
    let pearl_y = current.map_or(TOP, |mark| mark.y);

    let rail = &mut view.rail;
    let before = rail.last.map(|_| rail.pearl.value);
    if rail.step(pearl_y, end, wanted, !is_open, theme.reduce_motion) {
        window.request_animation_frame();
    }
    let (names, unfold) = (open.max(rail.peek.value).clamp(0., 1.), rail.unfold.value);
    let picture = rail.look.picture(accent, theme, window, cx);
    let rail = &view.rail;

    let pearl_x = WALL + rail.length(LONG, rail.pearl.value) + pearl::RADIUS - 1.;
    if let (Some(tide), Some(from)) = (&view.tide, before) {
        let to = rail.pearl.value;
        if from != to {
            // The water notices when it goes through the surface.
            tide.stage.send(SceneEvent::Dip {
                x: pearl_x,
                from,
                to,
            });
        }
    }

    // Names come out one after the other, starting next to the pointer.
    let source = if is_open { TOP } else { rail.crest.value };
    let out = |y: f32| {
        let late = ((y - source).abs() / 260.).min(0.6);
        ease_out_cubic((names * 1.6 - late).clamp(0., 1.))
    };
    let (reach, covering) = reach(room, is_open, inside);
    let top = TOP - PAGE_STEP / 2. - GRAIN;
    let bottom = end + PAGE_STEP / 2. + GRAIN;
    // The scene sees to it that names can be read. An image without one needs some
    // shade there, and a page they come out over goes behind a haze.
    let (haze, strength) = match covering {
        true if theme.scene => {
            let look = Look::new(accent, theme.is_dark, theme.scrim, 0.);
            (look.haze(), 1.)
        }
        true if over_image => (theme.scrim, 1.),
        true => (theme.window_bg, 1.),
        false if !over_image => (theme.scrim, 0.),
        false => (theme.scrim, if theme.is_dark { 0.36 } else { 0.3 }),
    };
    let shade = BoxShadow {
        color: with_alpha(haze, names * strength),
        offset: point(px(0.), px(0.)),
        blur_radius: px(if covering { 34. } else { 46. }),
        spread_radius: px(0.),
    };
    let shaded = Bounds::from_corners(
        point(px(-NAMES), px(TOP - 1.2 * PAGE_STEP)),
        point(px(reach + 30.), px(rail.end.value + ITEM_STEP)),
    );
    let reach = if names > 0.02 || rail.over.is_some() {
        reach
    } else {
        MARKS
    };
    let scale = scale(rail, &items, unfold, theme);
    let pearl = {
        let speed = rail.pearl.velocity.abs();
        (point(px(pearl_x), px(rail.pearl.value)), 1. + (speed / 2600.).min(0.4))
    };
    let needle = with_alpha(theme.text, 0.95);

    let rows: Vec<AnyElement> = pages
        .into_iter()
        .map(|mark| (mark, 1.))
        .chain(items.into_iter().map(|mark| (mark, unfold)))
        .map(|(mark, there)| {
            let shown = out(mark.y) * there;
            row(mark, rail, top, reach, shown, theme)
        })
        .collect();
    // Without its name next to it, the clock moves up to the mark.
    let bare = clock.filter(|_| names < 0.98).map(|clock| {
        div()
            .absolute()
            .left(px(WALL + LONG + 6. + 9. * rail.swell(TOP)))
            .top(px(TOP - 8.))
            .text_size(px(11.5))
            .line_height(px(16.))
            .font(tabular_font())
            .text_color(with_alpha(theme.text, 0.86))
            .opacity(1. - names)
            .child(clock)
    });
    let player = now_playing.filter(|_| open > 0.5).map(|np| {
        player::contents(&np, &model, theme, false, window, cx)
            .absolute()
            .left(px(WALL))
            .bottom(px(18.))
            .w(px(NAMES - WALL))
            .opacity(2. * open - 1.)
    });
    let left = cx.listener(|view, _: &MouseExitEvent, _, cx| {
        if view.rail.over.take().is_some() {
            cx.notify();
        }
    });
    div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    // It's next to the edge of the window, and nothing stops being
                    // hovered when the pointer goes out there.
                    window.on_mouse_event(move |event, phase, window, cx| {
                        if phase == DispatchPhase::Capture {
                            left(event, window, cx);
                        }
                    });
                    let from = bounds.origin;
                    if shade.color.a > 0.004 {
                        window.paint_shadows(shaded + from, Corners::default(), &[shade]);
                    }
                    for tick in &scale {
                        let mark = Bounds::new(
                            from + point(px(WALL), px(tick.y)),
                            size(px(tick.length), px(1.)),
                        );
                        window.paint_quad(fill(mark, tick.color));
                    }
                    let (center, stretch) = pearl;
                    let line = Bounds::new(
                        from + point(px(WALL), center.y - px(0.75)),
                        size(center.x - px(WALL), px(1.5)),
                    );
                    window.paint_quad(fill(line, needle));
                    pearl::paint(picture.clone(), from + center, stretch, window);
                },
            )
            .absolute()
            .inset_0(),
        )
        .children(bare)
        .child(
            div()
                .id("sidebar")
                .absolute()
                .left_0()
                .top(px(top))
                .w(px(reach))
                .h(px(bottom - top))
                .occlude()
                .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                    view.rail.over = Some(f32::from(event.position.y - offset.y));
                    cx.notify();
                }))
                .on_hover(cx.listener(|view, entered: &bool, _, cx| {
                    if !*entered {
                        view.rail.over = None;
                        cx.notify();
                    }
                }))
                .children(rows),
        )
        .children(player)
        .into_any_element()
}

struct Tick {
    y: f32,
    length: f32,
    color: gpui::Hsla,
}

/// Lengths of the marks in still water.
const LONG: f32 = 12.;
const MIDDLE: f32 = 9.;
const SHORT: f32 = 6.;

/// Every mark from a bit before the first page to a bit past the end.
fn scale(rail: &Rail, items: &[Mark], unfold: f32, theme: &Theme) -> Vec<Tick> {
    let end = rail.end.value;
    let last = ((end - TOP) / GRAIN + FADE).ceil() as i32;
    (1 - FADE as i32..last)
        .map(|ix| {
            let y = TOP + ix as f32 * GRAIN;
            let past = (TOP - y).max(y - end).max(0.) / GRAIN;
            let is_page = ix >= 0 && ix % 4 == 0 && ix / 4 < PAGES as i32;
            let is_item = items.iter().any(|item| (item.y - y).abs() < 0.5);
            let (still, strength) = if is_page {
                (LONG, 0.5)
            } else if is_item {
                (lerp(SHORT, MIDDLE, unfold), lerp(0.24, 0.42, unfold))
            } else {
                (SHORT, 0.24)
            };
            let lit = 0.3 * rail.swell(y);
            Tick {
                y,
                length: rail.length(still, y),
                color: with_alpha(theme.text, (strength + lit) * (1. - past / FADE).max(0.)),
            }
        })
        .collect()
}

/// `top` is where the parent starts in the window and `shown` how far the name has
/// come out.
fn row(mark: Mark, rail: &Rail, top: f32, reach: f32, shown: f32, theme: &Theme) -> AnyElement {
    let height = mark.step();
    let away = rail.over.map_or(f32::MAX, |over| (over - mark.y).abs());
    let glow = if theme.reduce_motion {
        f32::from(u8::from(away <= height / 2.))
    } else {
        // Flat where the pointer can't miss it.
        let away = ((mark.y - rail.crest.value).abs() - height * 0.25).max(0.);
        rail.swell.value * crest(away, height * 0.18)
    };
    let ink = |rest: f32| with_alpha(theme.text, lerp(rest, 1., glow));
    let lit = mark.lit;
    let x = rail.name_x(mark.y) - 10. * (1. - shown);
    let Mark {
        id,
        label,
        trailing,
        rank,
        y,
        on_click,
        ..
    } = mark;
    let trailing = trailing.map(|text| {
        div()
            .flex_none()
            .text_size(px(12.))
            .font(tabular_font())
            .text_color(ink(0.56))
            .child(text)
    });
    let name = div()
        .flex()
        .items_center()
        .size_full()
        .gap(px(8.))
        .pl(px(x))
        .pr(px(8.))
        .whitespace_nowrap()
        .opacity(shown)
        .map(|d| match rank {
            Rank::Page => d
                .text_size(px(15.))
                .font(display_font())
                .text_color(ink(if lit { 1. } else { REST }))
                .child(label),
            Rank::Item => d
                .text_size(px(13.5))
                .text_color(ink(if lit { 1. } else { REST }))
                .when(lit, |d| d.font_weight(FontWeight::MEDIUM))
                .child(div().flex_1().min_w_0().ellipsis_child(label)),
        })
        .children(trailing);
    div()
        .id(id)
        .absolute()
        .left_0()
        .top(px(y - height / 2. - top))
        .w(px(reach))
        .h(px(height))
        .cursor_pointer()
        .when(!lit, |d| {
            d.on_mouse_down(MouseButton::Left, |_, _, _| {
                native::haptic(Haptic::Alignment)
            })
        })
        .on_click(on_click)
        .when(shown > 0.01, |d| d.child(name))
        .into_any_element()
}

fn pages(
    page: Page,
    clock: Option<SharedString>,
    model: &Entity<Enki>,
    cx: &App,
) -> Vec<Mark> {
    let open_tasks = model.read(cx).open_tasks().count();
    let count = (open_tasks > 0).then(|| SharedString::from(open_tasks.to_string()));
    let settings = Page::Settings(SettingsSection::General);
    let list: [(Page, &str, &str, Option<SharedString>); PAGES] = [
        (Page::Timer, "nav-timer", "Timer", clock),
        (Page::Tasks, "nav-tasks", "Tarefas", count),
        (Page::Stats, "nav-stats", "Estatísticas", None),
        (Page::Wrapped, "nav-wrapped", "Wrapped", None),
        (settings, "nav-settings", "Configurações", None),
    ];
    list.into_iter()
        .enumerate()
        .map(|(ix, (to, id, label, trailing))| Mark {
            id: SharedString::from(id.to_string()),
            label: SharedString::from(label.to_string()),
            trailing,
            rank: Rank::Page,
            y: page_y(ix),
            lit: std::mem::discriminant(&page) == std::mem::discriminant(&to),
            on_click: Box::new(on_model(model, move |m, cx| m.navigate(to, cx))),
        })
        .collect()
}

fn sections(page: Page, model: &Entity<Enki>) -> Vec<Mark> {
    SettingsSection::ALL
        .into_iter()
        .enumerate()
        .map(|(ix, section)| {
            let to = Page::Settings(section);
            Mark {
                id: format!("settings-{}", section.label()).into(),
                label: section.label().into(),
                trailing: None,
                rank: Rank::Item,
                y: item_y(Inside::Sections, ix),
                lit: page == to,
                on_click: Box::new(on_model(model, move |m, cx| m.navigate(to, cx))),
            }
        })
        .collect()
}

/// The first open tasks. When there are more, the last line leads to them.
fn tasks(model: &Entity<Enki>, cx: &App) -> Vec<Mark> {
    let enki = model.read(cx);
    let count = enki.open_tasks().count();
    let listed = if count > MAX_TASKS { MAX_TASKS - 1 } else { count };
    let mut marks: Vec<Mark> = enki
        .open_tasks()
        .take(listed)
        .enumerate()
        .map(|(ix, task)| {
            let id = task.id.clone();
            Mark {
                id: format!("side-task-{id}").into(),
                label: task.title.clone().into(),
                trailing: None,
                rank: Rank::Item,
                y: item_y(Inside::Tasks, ix),
                lit: enki.current_task.as_ref() == Some(&id),
                on_click: Box::new(on_model(model, move |m, cx| {
                    let next = (m.current_task.as_ref() != Some(&id)).then(|| id.clone());
                    m.set_current_task(next, cx);
                })),
            }
        })
        .collect();
    if count > listed {
        marks.push(Mark {
            id: "side-more-tasks".into(),
            label: format!("mais {}", count - listed).into(),
            trailing: None,
            rank: Rank::Item,
            y: item_y(Inside::Tasks, listed),
            lit: false,
            on_click: Box::new(on_model(model, |m, cx| m.navigate(Page::Tasks, cx))),
        });
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_on_a_mark_and_fits_in_the_smallest_window() {
        let sections = SettingsSection::ALL.len();
        for (inside, count) in [(Inside::Sections, sections), (Inside::Tasks, MAX_TASKS)] {
            let last = item_y(inside, count - 1);
            assert!(last + ITEM_STEP / 2. < 500., "{inside:?} ends at {last}");
            for ix in 0..count {
                assert_eq!((item_y(inside, ix) - TOP) % GRAIN, 0.);
            }
            // Clear of the last page.
            let gap = item_y(inside, 0) - page_y(PAGES - 1);
            assert!(gap >= ITEM_STEP, "{inside:?}: {gap}");
        }
    }
}
