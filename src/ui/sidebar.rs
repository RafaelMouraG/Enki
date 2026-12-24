//! The sidebar: navigation, the open tasks and what's playing. Open, it's a panel
//! along the left edge. Closed, it shrinks into a capsule that keeps the icons.
//! Both are the same piece of glass changing shape, so every item slides from
//! its place in one to its place in the other.

use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, px, Animation, AnimationExt as _, AnyElement, App, Context, Decorations,
    Entity, FontWeight, Pixels, SharedString, Window,
};

use crate::{
    assets::Icon,
    motion::Spring,
    state::{Enki, Page, SettingsSection},
    theme::{mix_hsla, radius, sidebar_width, tabular_font, with_alpha, Theme},
    ui::{
        components::{
            ease_out_cubic, glass, hover_track, icon, icon_button_sized, ClickHandler,
            StyledExt as _,
        },
        on_model,
        pill::pill,
        player,
        root::{RootView, TITLEBAR_HEIGHT},
        tip::Tip,
    },
};

/// The liquid panel floats inset from the window edges.
const FLOAT_INSET: f32 = 8.;
const FLOAT_RADIUS: f32 = 18.;

const PANEL_ITEM: f32 = 34.;
const PANEL_GAP: f32 = 2.;
const PANEL_PAD: f32 = 10.;

const RAIL_X: f32 = 10.;
const RAIL_ITEM: f32 = 40.;
const RAIL_GAP: f32 = 4.;
const RAIL_PAD: f32 = 6.;
const RAIL_WIDTH: f32 = RAIL_ITEM + 2. * RAIL_PAD;
/// What the line between two groups adds to the gap there.
const RAIL_RULE: f32 = 13.;
/// Kept free on both sides of a page while the sidebar is closed, so that the
/// page stays in the middle of the window.
pub const RAIL_SPACE: f32 = RAIL_X + RAIL_WIDTH + 4.;

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// What the closed sidebar remembers between frames.
pub struct Rail {
    /// The item the pointer is on.
    over: Option<SharedString>,
    /// Its name, next to it.
    tip: Tip,
    /// Pages and settings have a different number of items.
    height: Spring,
    last: Instant,
}

impl Default for Rail {
    fn default() -> Self {
        Self {
            over: None,
            tip: Tip::default(),
            height: Spring::new(0., 2.2, 0.8),
            last: Instant::now(),
        }
    }
}

impl Rail {
    /// Follows `nav` and returns whether something is still moving.
    fn step(&mut self, nav: &Nav, open: f32, instant: bool) -> bool {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;

        self.height.target = nav.rail_height();
        // Nobody sees it change while it's a panel.
        if instant || open > 0.99 || self.height.value == 0. {
            self.height.jump(self.height.target);
        }
        let resizing = !self.height.settled(0.05);
        self.height.step(dt.min(1. / 30.));

        if open > 0.05 {
            // Its name is right there.
            self.over = None;
        }
        let over = self.over.as_ref();
        match over.and_then(|id| nav.items.iter().position(|item| item.id == *id)) {
            Some(ix) => {
                let item = &nav.items[ix];
                let at = (RAIL_WIDTH + 8., nav.rail_top(ix) + RAIL_ITEM / 2.);
                let detail = item.trailing.clone().unwrap_or_default();
                self.tip.show_from((-8., 0.), at, item.label.clone(), detail);
            }
            None => self.tip.hide(),
        }
        self.tip.step(dt.min(1. / 24.), instant) || resizing
    }
}

/// Where something goes inside its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Place {
    fn towards(self, to: Self, t: f32) -> Self {
        Self {
            x: lerp(self.x, to.x, t),
            y: lerp(self.y, to.y, t),
            w: lerp(self.w, to.w, t).max(0.),
            h: lerp(self.h, to.h, t).max(0.),
        }
    }

    fn put<E: Styled>(self, el: E) -> E {
        el.absolute()
            .left(px(self.x))
            .top(px(self.y))
            .w(px(self.w))
            .h(px(self.h))
    }
}

struct NavItem {
    id: SharedString,
    glyph: Icon,
    label: SharedString,
    trailing: Option<SharedString>,
    /// `trailing` stays under the icon when the label is gone.
    always: bool,
    selected: bool,
    on_click: ClickHandler,
}

/// Two groups of items with a line between them in the capsule.
struct Nav {
    key: &'static str,
    items: Vec<NavItem>,
    /// How many are in the first group.
    first: usize,
    /// The second group goes at the foot of the panel.
    foot: bool,
}

impl Nav {
    /// Top of an item in the capsule.
    fn rail_top(&self, ix: usize) -> f32 {
        let rule = if ix >= self.first { RAIL_RULE } else { 0. };
        RAIL_PAD + ix as f32 * (RAIL_ITEM + RAIL_GAP) + rule
    }

    fn rail_height(&self) -> f32 {
        self.rail_top(self.items.len() - 1) + RAIL_ITEM + RAIL_PAD
    }

    /// Top of an item in a panel this tall whose items start at `top`.
    fn panel_top(&self, ix: usize, top: f32, height: f32) -> f32 {
        let step = PANEL_ITEM + PANEL_GAP;
        if ix < self.first {
            top + ix as f32 * step
        } else if self.foot {
            height - PANEL_PAD - PANEL_ITEM - (self.items.len() - 1 - ix) as f32 * step
        } else {
            top + ix as f32 * step + 12.
        }
    }
}

/// `height` is the window's and `left_corners` how round the window is there.
pub fn render(
    view: &mut RootView,
    height: f32,
    left_corners: [Pixels; 2],
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let model = view.model.clone();
    let theme = Theme::get(cx).clone();
    let theme = &theme;
    let slide = view.parts.sidebar.value;
    let open = slide.clamp(0., 1.);
    let page = model.read(cx).page;
    let nav = match page {
        Page::Settings(section) => settings_nav(section, &model),
        page => main_nav(page, &model, cx),
    };

    // One shape on its way between the panel and the capsule.
    let liquid = theme.liquid();
    let inset = if liquid { FLOAT_INSET } else { 0. };
    let panel = Place {
        x: inset,
        y: inset,
        w: f32::from(sidebar_width()) - 2. * inset,
        h: height - 2. * inset,
    };
    if view.rail.step(&nav, open, theme.reduce_motion) {
        window.request_animation_frame();
    }
    let rail = Place {
        x: RAIL_X,
        y: (height - view.rail.height.value) / 2.,
        w: RAIL_WIDTH,
        h: view.rail.height.value,
    };
    let shape = rail.towards(panel, slide);
    let round = |panel: f32| px(lerp(RAIL_WIDTH / 2., panel, slide).max(0.));

    let header = TITLEBAR_HEIGHT - 2. * inset;
    let names = ((slide - 0.35) / 0.6).clamp(0., 1.);
    let highlight = pill(nav.key, window, cx);
    // The line between the groups is only in the capsule.
    let rule = div()
        .absolute()
        .left(px(RAIL_PAD + 10.))
        .top(px(nav.rail_top(nav.first) - (RAIL_GAP + RAIL_RULE + 1.) / 2.))
        .w(px(RAIL_ITEM - 20.))
        .h(px(1.))
        .bg(theme.border_strong)
        .opacity((1. - 3. * open).max(0.));
    let places: Vec<Place> = (0..nav.items.len())
        .map(|ix| {
            let closed = Place {
                x: RAIL_PAD,
                y: nav.rail_top(ix),
                w: RAIL_ITEM,
                h: RAIL_ITEM,
            };
            let opened = Place {
                x: PANEL_PAD,
                y: nav.panel_top(ix, header, panel.h),
                w: panel.w - 2. * PANEL_PAD,
                h: PANEL_ITEM,
            };
            closed.towards(opened, slide)
        })
        .collect();
    // What's between the pages and the settings, squeezed along with the shape.
    let in_settings = matches!(page, Page::Settings(_));
    let body = (!in_settings && open > 0.5).then(|| {
        let top = places[nav.first - 1].y + places[nav.first - 1].h;
        let middle = Place {
            x: 0.,
            y: top,
            w: shape.w,
            h: (places[nav.first].y - PANEL_PAD - top).max(0.),
        };
        let faded = between(&model, theme, window, cx).opacity(2. * open - 1.);
        middle.put(faded)
    });
    let items: Vec<AnyElement> = nav
        .items
        .into_iter()
        .zip(places)
        .enumerate()
        .map(|(ix, (item, place))| {
            let mark = item.selected.then(|| highlight.mark(ix));
            nav_item(item, place, mark, slide, names, theme, window, cx)
        })
        .collect();

    let client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });
    let grip = (open > 0.5).then(|| {
        div()
            .id("sidebar-header")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(header))
            .window_control_area(gpui::WindowControlArea::Drag)
            .when(client_decorated, |d| view.drag.attach(d))
    });
    let tip = view.rail.tip.render_beside(theme);
    // The pages give way to the sections of the settings, and back.
    let contents = div()
        .absolute()
        .inset_0()
        .child(highlight.highlight(px(RAIL_ITEM / 2.), theme))
        .child(rule)
        .children(items)
        .children(body);
    let contents = if theme.reduce_motion {
        contents.into_any_element()
    } else {
        let fade = Animation::new(Duration::from_millis(260)).with_easing(ease_out_cubic);
        contents
            .with_animation(nav.key, fade, |el, t| el.opacity(0.35 + 0.65 * t))
            .into_any_element()
    };

    let [tl, bl] = left_corners.map(f32::from);
    shape
        .put(div().id("sidebar"))
        .overflow_hidden()
        .occlude()
        .map(|d| {
            if liquid {
                // Native glass lets more light through the smaller it is, too much
                // for the icons of the capsule.
                let veil = if theme.native_glass && theme.is_dark { 0.22 } else { 0. };
                d.child(glass("sidebar", round(FLOAT_RADIUS), theme)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(round(FLOAT_RADIUS))
                        .bg(with_alpha(theme.scrim, veil * (1. - open))),
                )
            } else {
                // Flush with the window while it's open: only the line next to the
                // page is left of the capsule's outline.
                let edge = px(1. - open);
                d.bg(theme.sidebar_bg)
                    .border_color(theme.border)
                    .border_r_1()
                    .border_t(edge)
                    .border_b(edge)
                    .border_l(edge)
                    .rounded_tl(round(tl))
                    .rounded_bl(round(bl))
                    .rounded_tr(round(0.))
                    .rounded_br(round(0.))
            }
        })
        .children(grip)
        .child(contents)
        .children(tip)
        .into_any_element()
}

/// One item of navigation. The highlight behind the selected one is the group's
/// [`Pill`](crate::ui::pill::Pill), which finds it through `mark`.
#[allow(clippy::too_many_arguments)]
fn nav_item(
    item: NavItem,
    place: Place,
    mark: Option<AnyElement>,
    slide: f32,
    names: f32,
    theme: &Theme,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let NavItem {
        id,
        glyph,
        label,
        trailing,
        always,
        selected,
        on_click,
    } = item;
    let track = hover_track(id.clone(), theme.reduce_motion, window, cx);
    let (text, muted, faint) = (theme.text, theme.text_muted, theme.text_faint);
    let hover_bg = with_alpha(gpui::white(), if theme.is_dark { 0.08 } else { 0.42 });
    let rest_bg = with_alpha(gpui::white(), 0.0);

    let closed = 1. - slide.clamp(0., 1.);
    let size = lerp(18., 16., slide);
    let under = trailing.clone().filter(|_| always && closed > 0.);
    let raised = if under.is_some() { 6. * closed } else { 0. };
    let visual = track.animate(
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .size_full()
            .pl(px(lerp((RAIL_ITEM - 18.) / 2., 13., slide)))
            .pr(px(13. * names))
            .rounded_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(14.))
            .text_color(text)
            .when(selected, |d| d.font_weight(FontWeight::MEDIUM)),
        220,
        ease_out_cubic,
        move |d, t| {
            let tc = if selected { 1.0 } else { t.clamp(0.0, 1.0) };
            // Without a name next to it the icon has to stand out more.
            let ink = mix_hsla(muted, text, tc.max(0.6 * closed));
            let glyph = icon(glyph).size(px(size)).text_color(ink);
            d.when(!selected, |d| d.bg(mix_hsla(rest_bg, hover_bg, tc)))
                .child(div().flex_none().relative().top(px(-raised)).child(glyph))
                .when(names > 0., |d| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .opacity(names)
                            .child(label.clone()),
                    )
                })
                .when_some(trailing.clone().filter(|_| names > 0.), |d, trailing| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(mix_hsla(faint, muted, tc))
                            .font(tabular_font())
                            .opacity(names)
                            .child(trailing),
                    )
                })
                .when_some(under.clone(), |d, under| {
                    d.child(
                        div()
                            .absolute()
                            .left_0()
                            .w(px(RAIL_ITEM))
                            .bottom(px(5.))
                            .flex()
                            .justify_center()
                            .text_size(px(10.))
                            .line_height(px(12.))
                            .font(tabular_font())
                            .text_color(ink)
                            .opacity((1. - 3. * (1. - closed)).max(0.))
                            .child(under),
                    )
                })
        },
    );

    let hovered = {
        let id = id.clone();
        cx.listener(move |view: &mut RootView, entered: &bool, _, cx| {
            // The next item may hear about the pointer before this one does.
            if *entered {
                view.rail.over = Some(id.clone());
            } else if view.rail.over.as_ref() == Some(&id) {
                view.rail.over = None;
            }
            cx.notify();
        })
    };
    let lit = track.on_hover();
    place
        .put(div().id(id))
        .rounded_full()
        .cursor_pointer()
        .on_hover(move |entered, window, cx| {
            lit(entered, window, cx);
            hovered(entered, window, cx);
        })
        .on_click(on_click)
        .children(mark)
        .child(visual)
        .into_any_element()
}

fn main_nav(page: Page, model: &Entity<Enki>, cx: &App) -> Nav {
    let enki = model.read(cx);
    // The timer page shows it in large type.
    let clock = (page != Page::Timer && !enki.timer.is_idle())
        .then(|| SharedString::from(enki.clock_text()));
    let open_tasks = enki.open_tasks().count();
    let count = (open_tasks > 0).then(|| SharedString::from(open_tasks.to_string()));
    let item = |to: Page, id: &'static str, glyph, label: &'static str, trailing| NavItem {
        id: id.into(),
        glyph,
        label: label.into(),
        trailing,
        always: to == Page::Timer,
        selected: page == to,
        on_click: Box::new(on_model(model, move |m, cx| m.navigate(to, cx))),
    };
    let settings = Page::Settings(SettingsSection::General);
    Nav {
        key: "nav",
        items: vec![
            item(Page::Timer, "nav-timer", Icon::Timer, "Timer", clock),
            item(Page::Tasks, "nav-tasks", Icon::ListChecks, "Tarefas", count),
            item(Page::Stats, "nav-stats", Icon::Chart, "Estatísticas", None),
            item(Page::Wrapped, "nav-wrapped", Icon::Music, "Wrapped", None),
            item(settings, "nav-settings", Icon::Settings, "Configurações", None),
        ],
        first: 4,
        foot: true,
    }
}

fn settings_nav(current: SettingsSection, model: &Entity<Enki>) -> Nav {
    let glyph = |s: SettingsSection| match s {
        SettingsSection::General => Icon::Settings,
        SettingsSection::Appearance => Icon::Sliders,
        SettingsSection::Timer => Icon::Timer,
        SettingsSection::Notifications => Icon::Bell,
        SettingsSection::Shortcuts => Icon::Keyboard,
    };
    let back = NavItem {
        id: "settings-back".into(),
        glyph: Icon::ArrowLeft,
        label: "Voltar".into(),
        trailing: None,
        always: false,
        selected: false,
        on_click: Box::new(on_model(model, |m, cx| m.navigate(Page::Timer, cx))),
    };
    let sections = SettingsSection::ALL.into_iter().map(|section| NavItem {
        id: format!("settings-{}", section.label()).into(),
        glyph: glyph(section),
        label: section.label().into(),
        trailing: None,
        always: false,
        selected: section == current,
        on_click: Box::new(on_model(model, move |m, cx| {
            m.navigate(Page::Settings(section), cx)
        })),
    });
    Nav {
        key: "settings-nav",
        items: std::iter::once(back).chain(sections).collect(),
        first: 1,
        foot: false,
    }
}

/// The open tasks, when there are any, and the player.
fn between(
    model: &Entity<Enki>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> gpui::Div {
    let (tasks, current, now_playing) = {
        let enki = model.read(cx);
        (
            enki.open_tasks().take(8).cloned().collect::<Vec<_>>(),
            enki.current_task.clone(),
            // The timer page shows it itself, larger.
            enki.now_playing.clone().filter(|_| enki.page != Page::Timer),
        )
    };

    let add_task_btn = {
        let model = model.clone();
        icon_button_sized(
            "sidebar-add-task",
            Icon::Plus,
            px(22.),
            theme,
            window,
            cx,
            move |_, window, cx| {
                model.update(cx, |m, cx| m.navigate(Page::Tasks, cx));
                window.dispatch_action(Box::new(crate::actions::NewTask), cx);
            },
        )
    };

    let task_rows: Vec<AnyElement> = tasks
        .into_iter()
        .map(|task| {
            let selected = current.as_deref() == Some(task.id.as_str());
            let id = task.id.clone();
            let row_id = SharedString::from(format!("side-task-{}", task.id));
            let track = hover_track(row_id.clone(), theme.reduce_motion, window, cx);
            let hover_bg = mix_hsla(theme.surface_hover, theme.accent_soft, 0.3);
            let rest_bg = with_alpha(hover_bg, 0.0);
            let accent = theme.accent_text;
            let text = theme.text;
            let muted = theme.text_muted;
            let faint = theme.text_faint;
            let title = task.title.clone();
            let count = format!("{}/{}", task.pomodoros, task.estimate);

            if selected {
                div()
                    .id(row_id)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_size(px(13.5))
                    .bg(theme.selected_bg)
                    .on_click(on_model(model, move |m, cx| {
                        let next =
                            (m.current_task.as_deref() != Some(id.as_str())).then(|| id.clone());
                        m.set_current_task(next, cx);
                    }))
                    .child(div().size(px(6.)).rounded_full().flex_none().bg(accent))
                    .child(div().flex_1().min_w_0().text_color(text).ellipsis_child(title))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font(crate::theme::tabular_font())
                            .text_color(faint)
                            .child(count),
                    )
                    .into_any_element()
            } else {
                let visual = track.animate(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .size_full()
                        .px(px(10.))
                        .rounded(radius::MD)
                        .text_size(px(13.5)),
                    180,
                    ease_out_cubic,
                    move |d, t| {
                        let tc = t.clamp(0.0, 1.0);
                        d.bg(mix_hsla(rest_bg, hover_bg, tc))
                            .child(
                                div()
                                    .size(px(6.))
                                    .rounded_full()
                                    .flex_none()
                                    .bg(mix_hsla(faint, accent, tc)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(mix_hsla(muted, text, tc))
                                    .ellipsis_child(title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font(crate::theme::tabular_font())
                                    .text_color(mix_hsla(faint, muted, tc))
                                    .child(count.clone()),
                            )
                    },
                );
                div()
                    .id(row_id)
                    .h(px(32.))
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .on_hover(track.on_hover())
                    .on_click(on_model(model, move |m, cx| {
                        let next =
                            (m.current_task.as_deref() != Some(id.as_str())).then(|| id.clone());
                        m.set_current_task(next, cx);
                    }))
                    .child(visual)
                    .into_any_element()
            }
        })
        .collect();

    let task_section = (!task_rows.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(10.))
            .pt(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.))
                    .px(px(10.))
                    .text_size(px(13.))
                    .text_color(theme.text_faint)
                    .child("Tarefas abertas")
                    .child(add_task_btn),
            )
            .children(task_rows)
    });

    let player = now_playing.map(|np| {
        player::contents(&np, model, theme, false, window, cx)
            .mx(px(10.))
            .p(px(8.))
            .rounded(radius::LG)
            // Already on the sidebar's glass; glass on glass looks muddy.
            .map(|d| {
                if theme.liquid() {
                    d.bg(with_alpha(
                        gpui::white(),
                        if theme.is_dark { 0.07 } else { 0.5 },
                    ))
                } else {
                    d.bg(theme.surface).border_1().border_color(theme.border)
                }
            })
    });

    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .id("sidebar-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(task_section),
        )
        .children(player)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav(items: usize, first: usize, foot: bool) -> Nav {
        let item = |ix: usize| NavItem {
            id: ix.to_string().into(),
            glyph: Icon::Timer,
            label: "Timer".into(),
            trailing: None,
            always: false,
            selected: ix == 0,
            on_click: Box::new(|_, _, _| {}),
        };
        Nav {
            key: "test",
            items: (0..items).map(item).collect(),
            first,
            foot,
        }
    }

    #[test]
    fn the_capsule_is_the_same_at_both_ends() {
        for nav in [nav(5, 4, true), nav(6, 1, false)] {
            let last = nav.rail_top(nav.items.len() - 1) + RAIL_ITEM;
            assert_eq!(nav.rail_top(0), nav.rail_height() - last);
            // It has to fit in the smallest window, under the title bar.
            assert!(nav.rail_height() < 500. - 2. * TITLEBAR_HEIGHT);
        }
    }

    #[test]
    fn items_never_run_over_each_other() {
        for nav in [nav(5, 4, true), nav(6, 1, false)] {
            for slide in [0., 0.25, 0.5, 0.75, 1.] {
                let place = |ix: usize| {
                    let top = lerp(nav.rail_top(ix), nav.panel_top(ix, 36., 484.), slide);
                    (top, top + lerp(RAIL_ITEM, PANEL_ITEM, slide))
                };
                for ix in 1..nav.items.len() {
                    assert!(place(ix - 1).1 < place(ix).0, "{ix} at {slide}");
                }
            }
        }
    }
}
