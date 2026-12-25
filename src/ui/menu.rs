//! Dropdowns. The menu comes out of its button like a drop: a bulge at first, then
//! a small capsule next to it that opens up. A neck of glass keeps the two together
//! until it goes back the same way.

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, px, radians, size, AnyElement, App, Bounds,
    Context, ElementId, MouseButton, Pixels, SharedString, TextRun, Transformation, Window,
};

use crate::{
    assets::Icon,
    motion::Spring,
    native::{self, Haptic},
    scene::glass::Cut,
    theme::Theme,
    ui::{
        components::{hover_track, icon_sized},
        glass::{self, Shape},
        lerp,
        pill::pill,
        root::RootView,
    },
};

const BUTTON: f32 = 34.;
const TEXT: f32 = 13.5;
const CHEVRON: f32 = 14.;
/// Between the button and the menu, where the neck is.
const GAP: f32 = 8.;
/// How far the menu sticks out to the right of its button.
const BEYOND: f32 = 8.;
const RADIUS: f32 = 18.;
const PAD: f32 = 6.;
const ROW: f32 = 34.;
const LEAST: f32 = 190.;
/// The capsule that comes out first.
const DROP: (f32, f32) = (52., 24.);
/// How far the menu and the button flow into each other.
const NECK: f32 = 24.;

pub struct Choice {
    label: SharedString,
    selected: bool,
    choose: Rc<dyn Fn(&mut App)>,
}

pub fn choices<T: Copy + PartialEq + 'static>(
    current: T,
    options: &[(T, &'static str)],
    choose: impl Fn(T, &mut App) + 'static,
) -> Vec<Choice> {
    let choose = Rc::new(choose);
    let one = |&(value, label): &(T, &'static str)| {
        let choose = choose.clone();
        Choice {
            label: label.into(),
            selected: value == current,
            choose: Rc::new(move |cx: &mut App| choose(value, cx)),
        }
    };
    options.iter().map(one).collect()
}

/// How far a menu is on its way.
struct Flow {
    /// Where the capsule is: 0 inside of the button, 1 clear of it.
    out: Spring,
    /// How much of the menu that has become.
    open: Spring,
    /// The row under the pointer.
    over: Option<usize>,
    /// Where the button was last painted.
    button: Bounds<Pixels>,
    last: Instant,
}

impl Flow {
    fn new() -> Self {
        Self {
            out: Spring::new(0., 4.6, 0.85),
            open: Spring::new(0., OPENS, 0.76),
            over: None,
            button: Bounds::default(),
            last: Instant::now(),
        }
    }

    /// Moves along; true while it's on its way.
    fn step(&mut self, wanted: bool, instant: bool, now: Instant) -> bool {
        let resting = self.resting();
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        // First one, then the other, and back in the same way.
        self.out.target = f32::from(u8::from(wanted || self.open.value > 0.4));
        self.open.target = f32::from(u8::from(wanted && self.out.value > 0.62));
        self.open.set_frequency(if wanted { OPENS } else { CLOSES });
        if instant {
            for spring in [&mut self.out, &mut self.open] {
                spring.jump(f32::from(u8::from(wanted)));
            }
            return false;
        }
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if resting { 1. / 120. } else { dt.min(1. / 30.) };
        self.out.step(dt);
        self.open.step(dt);
        !self.resting() || self.out.target != f32::from(u8::from(wanted))
    }

    fn resting(&self) -> bool {
        self.out.settled(0.003) && self.open.settled(0.002)
    }

    /// What it will look like in a frame, which is when the scene gets to it.
    fn ahead(&self) -> (f32, f32) {
        let soon = |mut spring: Spring| spring.step(1. / 60.);
        (soon(self.out), soon(self.open))
    }
}

const OPENS: f32 = 2.5;
const CLOSES: f32 = 3.6;

/// The glass on its way from the button to the whole menu, above or below it.
fn shape(button: Bounds<Pixels>, menu: Bounds<Pixels>, (out, open): (f32, f32)) -> Shape {
    let half = point(px(DROP.0 / 2.), px(DROP.1 / 2.));
    let below = menu.top() >= button.bottom();
    let clear = if below { menu.top() + half.y } else { menu.bottom() - half.y };
    let middle = button.center();
    let y = lerp(middle.y.into(), clear.into(), out);
    let drop = [
        middle.x - half.x,
        px(y) - half.y,
        middle.x + half.x,
        px(y) + half.y,
    ];
    let whole = [menu.left(), menu.top(), menu.right(), menu.bottom()];
    let open = open.max(0.);
    let mut edges = [px(0.); 4];
    for (edge, (from, to)) in edges.iter_mut().zip(drop.into_iter().zip(whole)) {
        *edge = px(lerp(from.into(), to.into(), open));
    }
    let [left, top, right, bottom] = edges;
    Shape {
        bounds: Bounds::from_corners(point(left, top), point(right, bottom)),
        radius: px(lerp(DROP.1 / 2., RADIUS, open.min(1.))),
        other: Some((button, px(BUTTON / 2.))),
        // Inside of the button it would only make that swell.
        join: lerp(1., NECK, out.clamp(0., 1.)),
    }
}

/// A button that says which choice it is, and opens a menu with all of them.
pub fn dropdown(
    id: &'static str,
    view: &RootView,
    choices: Vec<Choice>,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let theme = Theme::get(cx).clone();
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-menu").into()), cx, |_, _| {
        Rc::new(RefCell::new(Flow::new()))
    });
    let flow = state.read(cx).clone();
    let wanted = view.open_menu.as_ref().is_some_and(|open| open == id);
    if flow
        .borrow_mut()
        .step(wanted, theme.reduce_motion, Instant::now())
    {
        window.request_animation_frame();
    }
    let (out, open, over, button) = {
        let flow = flow.borrow();
        (flow.out.value, flow.open.value, flow.over, flow.button)
    };

    // Everything about its size is known from the start: it can't jump on its way.
    let font = window.text_style().font();
    let wide = |text: &SharedString| {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: theme.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(text.clone(), px(TEXT), &[run], None);
        f32::from(line.width).ceil()
    };
    let current = choices.iter().find(|choice| choice.selected);
    let label = current.map_or_else(SharedString::default, |choice| choice.label.clone());
    let button_w = wide(&label) + CHEVRON + 34.;
    let widest = choices.iter().map(|choice| wide(&choice.label)).fold(0., f32::max);
    let menu_size = size(
        px((widest + 74.).max(button_w + 2. * BEYOND).max(LEAST)),
        px(ROW * choices.len() as f32 + 2. * PAD),
    );
    // Below, unless there's only room above.
    let bottom = window.viewport_size().height - button.bottom();
    let taken = menu_size.height + px(GAP + 8.);
    let below = bottom >= taken || button.top() < taken;

    let face = {
        let theme = theme.clone();
        move || {
            div()
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .size_full()
                .pl(px(14.))
                .pr(px(10.))
                .text_size(px(TEXT))
                .text_color(theme.text)
                .child(label.clone())
                .child(
                    icon_sized(Icon::ChevronDown, px(CHEVRON), theme.text_muted)
                        .with_transformation(Transformation::rotate(radians(
                            std::f32::consts::PI * open.clamp(0., 1.),
                        ))),
                )
        }
    };
    let track = hover_track(id, theme.reduce_motion, window, cx);
    let place = {
        let flow = flow.clone();
        canvas(move |bounds, _, _| flow.borrow_mut().button = bounds, |_, _, _, _| {})
    };
    let trigger = div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(button_w))
        .h(px(BUTTON))
        .rounded_full()
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_hover(track.on_hover())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open_menu = Some(id.into());
            cx.notify();
        }))
        .child(place.absolute().inset_0())
        // Runs along with the pointer, for the glass to know how much light it gets.
        .child(track.animate(div().absolute(), 230, |t| t, |d, _| d))
        .child(glass::knob(px(BUTTON / 2.), false, Some(track.lift()), &theme))
        .child(face());

    // Nothing else can be used while it's open, and the page under it stays put.
    let catcher = wanted.then(|| {
        let viewport = window.viewport_size();
        let everything = div()
            .id("menu-catcher")
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.open_menu = None;
                cx.notify();
            }));
        let origin = point(px(0.), px(0.));
        deferred(anchored().position(origin).child(everything)).with_priority(1)
    });

    let menu = (out > 0.01).then(|| {
        // From here on the menu starts at 0, 0.
        let all = Bounds::new(point(px(0.), px(0.)), menu_size);
        let button_y = if below { px(-GAP - BUTTON) } else { menu_size.height + px(GAP) };
        let button = Bounds::new(
            point(menu_size.width - px(BEYOND + button_w), button_y),
            size(px(button_w), px(BUTTON)),
        );
        let ahead = shape(button, all, flow.borrow().ahead());
        let shape = shape(button, all, (out, open));
        let glass = {
            let theme = theme.clone();
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let alpha = (out * 6.).clamp(0., 1.);
                    let by = bounds.origin;
                    let (shape, ahead) = (shape.moved(by), ahead.moved(by));
                    glass::paint_over(&shape, &ahead, Cut::Menu, alpha, &theme, window);
                },
            )
        };
        let highlight = pill(format!("{id}-rows"), window, cx);
        let count = choices.len();
        let rows: Vec<_> = choices
            .into_iter()
            .enumerate()
            .map(|(ix, choice)| {
                // The ones next to the button come first.
                let turn = if below { ix } else { count - 1 - ix } as f32 / count as f32;
                let ink = ((open - 0.42 - 0.26 * turn) / 0.26).clamp(0., 1.);
                let choose = choice.choose;
                let flow = flow.clone();
                div()
                    .id(SharedString::from(format!("{id}-{ix}")))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(ROW))
                    .px(px(14.))
                    .cursor_pointer()
                    .when(over == Some(ix), |d| d.child(highlight.mark(ix)))
                    .child(div().relative().opacity(ink).child(choice.label))
                    .when(choice.selected, |d| {
                        let check = icon_sized(Icon::Check, px(14.), theme.accent_text);
                        d.child(div().relative().opacity(ink).child(check))
                    })
                    .on_hover(cx.listener(move |_, entered: &bool, _, cx| {
                        let mut flow = flow.borrow_mut();
                        match (*entered, flow.over) {
                            (true, _) => flow.over = Some(ix),
                            (false, Some(was)) if was == ix => flow.over = None,
                            _ => return,
                        }
                        cx.notify();
                    }))
                    .when(wanted, |d| {
                        d.on_mouse_down(MouseButton::Left, |_, _, _| {
                            native::haptic(Haptic::Alignment)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_menu = None;
                            choose(cx);
                            cx.notify();
                        }))
                    })
            })
            .collect();
        // The rows are as wide as the glass is so far, and only the ones that fit in
        // there can be seen.
        let seen = shape.bounds;
        let list = div()
            .absolute()
            .left(seen.left())
            .top(seen.top())
            .w(seen.size.width)
            .h(seen.size.height)
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .map(|d| if below { d.top_0() } else { d.bottom_0() })
                    .h(menu_size.height)
                    .p(px(PAD))
                    .flex()
                    .flex_col()
                    .text_size(px(TEXT))
                    .text_color(theme.text)
                    .whitespace_nowrap()
                    .child(highlight.highlight(px(RADIUS - PAD), &theme))
                    .children(rows),
            );
        // The button is part of the glass now, so what's on it goes on top again.
        let face = glass::shows_through(&theme).then(|| {
            div()
                .absolute()
                .left(button.left())
                .top(button.top())
                .w(button.size.width)
                .h(button.size.height)
                .child(face())
        });
        let menu = div()
            .id(SharedString::from(format!("{id}-list")))
            .relative()
            .w(menu_size.width)
            .h(menu_size.height)
            .occlude()
            .child(glass.absolute().inset_0())
            .children(face)
            .child(list);
        div()
            .absolute()
            .right(px(-BEYOND))
            .map(|d| {
                let away = px(BUTTON + GAP);
                if below { d.top(away) } else { d.bottom(away) }
            })
            .child(deferred(menu).with_priority(2))
    });

    div()
        .relative()
        .flex_none()
        .child(trigger)
        .children(catcher)
        .children(menu)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn it_comes_out_opens_and_goes_back_in() {
        let mut flow = Flow::new();
        let mut now = Instant::now();
        let mut run = |flow: &mut Flow, wanted: bool, frames: usize| {
            for _ in 0..frames {
                now += Duration::from_millis(16);
                if !flow.step(wanted, false, now) {
                    break;
                }
            }
        };
        run(&mut flow, true, 4);
        assert!(flow.out.value > 0.2 && flow.open.value < 0.1, "a drop comes first");
        run(&mut flow, true, 200);
        assert!(flow.resting());
        assert_eq!((flow.out.target, flow.open.target), (1., 1.));
        run(&mut flow, false, 3);
        assert!(flow.out.value > 0.9 && flow.open.value < 1., "the menu closes first");
        run(&mut flow, false, 200);
        assert!(flow.resting());
        assert_eq!((flow.out.target, flow.open.target), (0., 0.));
        // At once, with less motion.
        assert!(!flow.step(true, true, now));
        assert_eq!((flow.out.value, flow.open.value), (1., 1.));
    }

    #[test]
    fn the_glass_goes_from_the_button_to_the_menu() {
        let button = bounds(300., 100., 90., BUTTON);
        let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 0.01;
        for menu in [bounds(198., 142., 200., 148.), bounds(198., -56., 200., 148.)] {
            let hidden = shape(button, menu, (0., 0.)).bounds;
            assert!(button.contains(&hidden.origin) && button.contains(&hidden.bottom_right()));
            // The drop is where the menu will be, on the side of the button.
            let out = shape(button, menu, (1., 0.)).bounds;
            assert_eq!(out.intersect(&menu), out);
            let below = menu.top() > button.top();
            assert!(if below {
                near(out.top(), menu.top())
            } else {
                near(out.bottom(), menu.bottom())
            });
            let whole = shape(button, menu, (1., 1.));
            assert!(near(whole.bounds.left(), menu.left()));
            assert!(near(whole.bounds.bottom(), menu.bottom()));
            assert_eq!(whole.radius, px(RADIUS));
        }
    }
}
