pub mod components;
mod day;
mod drops;
mod gauge;
pub mod mini;
mod pearl;
mod pill;
mod player;
mod pond;
pub mod ring;
pub mod root;
mod settings_page;
mod sidebar;
mod stats_page;
mod tasks_page;
pub mod text_input;
mod timer_page;
mod tip;
mod vessel;
mod vinyl;
mod water;
mod week;
mod wrapped_page;

use gpui::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Context, Div, Entity, ScrollHandle, Window,
};

use crate::state::Enki;

/// Where a page goes in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// What it keeps free at its sides.
    pub left: f32,
    pub right: f32,
    /// What that leaves for it.
    pub width: f32,
    pub height: f32,
    /// Where its contents begin in the window, and how wide they are.
    pub start: f32,
    pub inner: f32,
}

/// What a page asks for.
#[derive(Clone, Copy, Debug)]
pub struct Wish {
    /// How wide its contents would like to be.
    pub inner: f32,
    /// What it keeps free on the right next to an open sidebar.
    pub right: f32,
}

impl Wish {
    /// `size` is the window's and `slide` how far the sidebar has opened.
    pub fn room(self, size: (f32, f32), slide: f32) -> Room {
        let (closed, opened) = (self.settled(size, false), self.settled(size, true));
        let between = |of: fn(&Room) -> f32| lerp(of(&closed), of(&opened), slide);
        Room {
            left: between(|room| room.left),
            right: between(|room| room.right),
            width: between(|room| room.width),
            height: opened.height,
            start: between(|room| room.start),
            inner: between(|room| room.inner),
        }
    }

    fn settled(self, (window, height): (f32, f32), open: bool) -> Room {
        let (left, right) = if open {
            // In the middle of the window as long as it doesn't run into the names.
            let left = sidebar::NAMES;
            let right = window - left - self.inner - 2. * PAD;
            (left, right.min(left).max(self.right))
        } else {
            (sidebar::MARKS, sidebar::MARKS)
        };
        let width = (window - left - right).max(200.);
        let pad = match width {
            _ if width < 520. => 0.5 * PAD,
            _ if width < 680. => 0.75 * PAD,
            _ => PAD,
        };
        let inner = (width - 2. * pad).min(self.inner);
        Room {
            left,
            right,
            width,
            height: (height - root::TITLEBAR_HEIGHT).max(200.),
            start: left + (width - inner) / 2.,
            inner,
        }
    }
}

/// Between a page's contents and its sides, when there's room for that.
const PAD: f32 = 32.;

/// A page with a column of `contents` that scrolls.
pub fn scrolling(id: &'static str, room: &Room, scroll: &ScrollHandle, contents: Div) -> AnyElement {
    let column = contents
        .flex()
        .flex_col()
        .w(px(room.inner))
        .mx_auto()
        .pt(px(24.))
        .pb(px(48.));
    div()
        .id(id)
        .size_full()
        .pl(px(room.left))
        .pr(px(room.right))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .child(column)
        .into_any_element()
}

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Click handler that runs `f` against the shared model.
pub fn on_model(
    model: &Entity<Enki>,
    f: impl Fn(&mut Enki, &mut Context<Enki>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let model = model.clone();
    move |_, _, cx| model.update(cx, |m, cx| f(m, cx))
}

pub fn format_minutes(seconds: u64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_stay_in_the_middle_until_they_reach_the_names() {
        let page = Wish {
            inner: 756.,
            right: 0.,
        };
        let at = |width: f32, slide: f32| page.room((width, 740.), slide);
        for width in [640., 1100., 1400.] {
            let room = at(width, 0.);
            assert_eq!(room.left, room.right, "closed, it's always in the middle");
        }
        let wide = at(1400., 1.);
        assert_eq!((wide.left, wide.right), (sidebar::NAMES, sidebar::NAMES));
        assert_eq!((wide.inner, wide.start), (756., (1400. - 756.) / 2.));
        let close = at(1100., 1.);
        assert_eq!((close.inner, close.start), (756., sidebar::NAMES + PAD));
        let narrow = at(700., 1.);
        assert_eq!((narrow.right, narrow.width), (0., 700. - sidebar::NAMES));
        assert!(narrow.inner < narrow.width && narrow.start > sidebar::NAMES);

        let halfway = at(700., 0.5);
        assert!(halfway.start > at(700., 0.).start && halfway.start < narrow.start);
        let clock = Wish { right: 84., ..page };
        assert_eq!(clock.room((700., 740.), 1.).right, 84.);
    }

    #[test]
    fn minutes() {
        assert_eq!(super::format_minutes(59), "0 min");
        assert_eq!(super::format_minutes(25 * 60), "25 min");
        assert_eq!(super::format_minutes(120 * 60), "2 h");
        assert_eq!(super::format_minutes(75 * 60 + 30), "1 h 15 min");
    }
}
