//! The highlight behind the selected item of a group. When the selection
//! changes it flows over: the edge in front leads and the one behind catches
//! up, so it stretches on the way like a drop running along the glass.

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui::{
    canvas, linear_color_stop, linear_gradient, point, prelude::*, px, quad, AnyElement, App,
    BorderStyle, Bounds, Corners, Edges, ElementId, Pixels, SharedString, Window,
};

use crate::{
    motion::Spring,
    theme::{with_alpha, Theme},
    ui::components::glass_shadow,
};

const LEADING: f32 = 5.2;
const TRAILING: f32 = 2.9;
const DAMPING: f32 = 0.86;

struct Flow {
    /// Left, top, right and bottom, relative to the group.
    edges: [Spring; 4],
    /// Which item it's behind, once it has been shown.
    at: Option<usize>,
    /// The selected item's place in the window, reported while laying out.
    target: Option<(usize, Bounds<Pixels>)>,
    last: Instant,
}

impl Flow {
    fn new() -> Self {
        Self {
            edges: [Spring::new(0., LEADING, DAMPING); 4],
            at: None,
            target: None,
            last: Instant::now(),
        }
    }

    /// Moves towards `goal` and returns whether it's still on the way.
    fn advance(&mut self, item: usize, goal: [f32; 4], now: Instant, instant: bool) -> bool {
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        let moving = self.edges.iter().any(|edge| !edge.settled(0.1));
        let changed = self.at != Some(item);
        if instant || self.at.is_none() || !(changed || moving) {
            // Nothing to show off: appearing, or the layout moved.
            self.at = Some(item);
            for (edge, goal) in self.edges.iter_mut().zip(goal) {
                edge.jump(goal);
            }
            return false;
        }
        if changed {
            self.at = Some(item);
            for (ix, edge) in self.edges.iter_mut().enumerate() {
                // Right and bottom lead when moving forward, left and top when
                // moving back.
                let forward = goal[ix] > edge.value;
                let leads = forward == (ix >= 2);
                edge.set_frequency(if leads { LEADING } else { TRAILING });
            }
        }
        // A change after a quiet spell starts now, not at the last frame.
        let dt = if changed { 1. / 120. } else { dt.min(1. / 30.) };
        for (edge, goal) in self.edges.iter_mut().zip(goal) {
            edge.target = goal;
            edge.step(dt);
        }
        self.edges.iter().any(|edge| !edge.settled(0.1))
    }
}

/// Keep one per group; see [`Pill::highlight`] and [`Pill::mark`].
#[derive(Clone)]
pub struct Pill(Rc<RefCell<Flow>>);

pub fn pill(id: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Pill {
    let id = ElementId::Name(format!("{}-pill", id.into()).into());
    let state = window.use_keyed_state(id, cx, |_, _| Pill(Rc::new(RefCell::new(Flow::new()))));
    state.read(cx).clone()
}

impl Pill {
    /// Goes inside the selected item, which has to be `relative`.
    pub fn mark(&self, item: usize) -> AnyElement {
        let flow = self.0.clone();
        canvas(
            move |bounds, _, _| flow.borrow_mut().target = Some((item, bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Goes first inside the group, which has to be `relative`, so it's painted
    /// under the items.
    pub fn highlight(&self, radius: Pixels, theme: &Theme) -> AnyElement {
        let flow = self.0.clone();
        let theme = theme.clone();
        canvas(
            |_, _, _| {},
            move |group, _, window, _| {
                let mut flow = flow.borrow_mut();
                let Some((item, bounds)) = flow.target.take() else {
                    flow.at = None;
                    return;
                };
                let relative = bounds - group.origin;
                let goal = [
                    relative.left(),
                    relative.top(),
                    relative.right(),
                    relative.bottom(),
                ]
                .map(f32::from);
                if flow.advance(item, goal, Instant::now(), theme.reduce_motion) {
                    window.request_animation_frame();
                }
                let [left, top, right, bottom] = flow.edges.each_ref().map(|edge| px(edge.value));
                let shape = Bounds::from_corners(
                    group.origin + point(left, top),
                    group.origin + point(right.max(left), bottom.max(top)),
                );
                paint(shape, radius, &theme, window);
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

/// A lit capsule: fill, a hairline around it and a brighter top edge.
fn paint(shape: Bounds<Pixels>, radius: Pixels, theme: &Theme, window: &mut Window) {
    let (ink, fill, line, sheen, rim) = if theme.is_dark {
        (gpui::white(), theme.selected_bg, 0.16, 0.08, 0.16)
    } else {
        (
            gpui::black(),
            with_alpha(gpui::white(), 0.82),
            0.07,
            0.0,
            0.9,
        )
    };
    let corners = Corners::all(radius.min(shape.size.height / 2.));
    if theme.is_dark {
        window.paint_shadows(shape, corners, &glass_shadow(true, 0.2, 0.));
    }
    let clear = gpui::transparent_black();
    window.paint_quad(quad(
        shape,
        corners,
        fill,
        px(1.),
        with_alpha(ink, line),
        BorderStyle::Solid,
    ));
    window.paint_quad(quad(
        shape,
        corners,
        linear_gradient(
            180.,
            linear_color_stop(with_alpha(gpui::white(), sheen), 0.),
            linear_color_stop(with_alpha(gpui::white(), 0.), 0.6),
        ),
        px(0.),
        clear,
        BorderStyle::Solid,
    ));
    let top_only = Edges {
        top: px(1.),
        ..Edges::default()
    };
    window.paint_quad(quad(
        shape,
        corners,
        clear,
        top_only,
        with_alpha(gpui::white(), rim),
        BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn it_stretches_towards_the_next_item_and_lands_on_it() {
        let mut flow = Flow::new();
        let mut now = Instant::now();
        let (first, second) = ([0., 0., 50., 28.], [60., 0., 110., 28.]);
        assert!(!flow.advance(0, first, now, false), "appears in place");
        assert!(flow.advance(1, second, now, false));
        for _ in 0..6 {
            now += Duration::from_millis(16);
            flow.advance(1, second, now, false);
        }
        let width = flow.edges[2].value - flow.edges[0].value;
        assert!(width > 58., "stretched on the way: {width}");
        for _ in 0..120 {
            now += Duration::from_millis(16);
            flow.advance(1, second, now, false);
        }
        let landed = flow.edges.map(|edge| edge.value.round());
        assert_eq!(landed, second);
        // Later layout changes don't animate.
        assert!(!flow.advance(1, [70., 0., 120., 28.], now, false));
        assert_eq!(flow.edges[0].value, 70.);
    }
}
