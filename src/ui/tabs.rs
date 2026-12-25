//! A small bar of glass that lies in the title bar, with a symbol for each part of a
//! page. The current one is lit and says its name next to it. The others say theirs in
//! a drop that comes out below, like in the bar of pages.

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui::{
    deferred, div, prelude::*, px, AnyElement, App, ElementId, FontWeight, MouseButton,
    SharedString, Window,
};

use crate::{
    assets::Icon,
    motion::Spring,
    native::{self, Haptic},
    scene::glass::Cut,
    theme::{radius, Theme},
    ui::{
        components::{hover_track, symbol, ClickHandler},
        glass, lerp,
        name::{Name, Side, Words},
        pill::{pill, Highlight},
        shaped,
    },
};

const TILE: f32 = 32.;
const PAD: f32 = 4.;
const GAP: f32 = 4.;
const GLYPH: f32 = 18.;
const TEXT: f32 = 13.;
/// After the name of the current one.
const AFTER: f32 = 13.;

pub struct Tab {
    pub glyph: Icon,
    pub label: SharedString,
    pub current: bool,
    pub on_click: ClickHandler,
}

/// What it remembers between frames.
struct Row {
    /// The symbol under the pointer, and since when.
    over: Option<(usize, Instant)>,
    /// How far open each one is: 1 with its name out.
    open: Vec<Spring>,
    name: Name,
    moving: bool,
    last: Option<Instant>,
}

impl Row {
    fn new() -> Self {
        Self {
            over: None,
            open: Vec::new(),
            name: Name::default(),
            moving: false,
            last: None,
        }
    }

    /// Moves everything along; true while something is still on its way. `labels` is
    /// how wide each name is.
    fn step(&mut self, current: usize, labels: &[f32], instant: bool) -> bool {
        let now = Instant::now();
        let last = self.last.replace(now);
        let dt = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if self.moving { dt.min(1. / 30.) } else { 1. / 120. };
        let new = self.open.len() != labels.len();
        if new {
            self.open = vec![Spring::new(0., 3.4, 0.86); labels.len()];
        }
        let mut moving = false;
        for (ix, open) in self.open.iter_mut().enumerate() {
            open.target = f32::from(u8::from(ix == current));
            if instant || new || open.settled(0.002) {
                open.jump(open.target);
            } else {
                open.step(dt);
                moving = true;
            }
        }
        // The name of the current one is there already.
        let over = self.over.filter(|(item, _)| *item != current);
        let (widths, _) = self.widths(labels);
        let middle = |item: usize| {
            PAD + widths[..item].iter().map(|width| width + GAP).sum::<f32>() + TILE / 2.
        };
        let wide = |item: usize| labels[item] + 28.;
        moving |= self.name.step(over, now, dt, instant, middle, wide);
        self.moving = moving;
        moving
    }

    /// How wide each one is, and all of them with the bar around.
    fn widths(&self, labels: &[f32]) -> (Vec<f32>, f32) {
        let one = |(open, label): (&Spring, &f32)| {
            lerp(TILE, TILE + label + AFTER, open.value.max(0.))
        };
        let widths: Vec<f32> = self.open.iter().zip(labels).map(one).collect();
        let gaps = GAP * labels.len().saturating_sub(1) as f32;
        let whole = widths.iter().sum::<f32>() + gaps + 2. * PAD;
        (widths, whole)
    }
}

pub fn tabs(
    id: &'static str,
    tabs: Vec<Tab>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-row").into()), cx, |_, _| {
        Rc::new(RefCell::new(Row::new()))
    });
    let row = state.read(cx).clone();
    let current = tabs.iter().position(|tab| tab.current).unwrap_or(0);
    let mut font = window.text_style().font();
    font.weight = FontWeight::MEDIUM;
    let labels: Vec<f32> = tabs
        .iter()
        .map(|tab| {
            let line = shaped(tab.label.clone(), TEXT, font.clone(), theme.text, window);
            f32::from(line.width).ceil()
        })
        .collect();
    if row.borrow_mut().step(current, &labels, theme.reduce_motion) {
        window.request_animation_frame();
    }
    let (widths, open, over) = {
        let row = row.borrow();
        let open: Vec<f32> = row.open.iter().map(|open| open.value.clamp(0., 1.)).collect();
        (row.widths(&labels).0, open, row.over.map(|(item, _)| item))
    };

    let around = radius::of(TILE + 2. * PAD);
    let corners = around - px(PAD);
    let highlight = pill(id, window, cx);
    let name = {
        let row = row.borrow();
        row.name.shows().then(|| {
            let label = tabs[row.name.item].label.clone();
            let words = Words::new(label, None, row.name.ink(), theme, window);
            // Over the page, which comes after the title bar.
            deferred(row.name.render(Side::Below, TILE + 2. * PAD, words, theme))
        })
    };
    let mut items = Vec::with_capacity(tabs.len());
    for (ix, tab) in tabs.into_iter().enumerate() {
        let key = SharedString::from(format!("{id}-{ix}"));
        let track = hover_track(key.clone(), theme.reduce_motion, window, cx);
        let (row, state) = (row.clone(), state.clone());
        let hover = track.on_hover();
        let knob = (ix != current).then(|| {
            let lift = track.lift();
            // Runs along with the pointer, for the glass to know how much light it gets.
            let along = track.animate(div().absolute(), 210, |t| t, |d, _| d);
            div()
                .absolute()
                .inset_0()
                .child(along)
                .child(glass::knob(corners, true, Some(lift), theme))
        });
        let symbol = symbol(tab.glyph, GLYPH, ix == current, over == Some(ix), theme);
        let tile = div()
            .relative()
            .w(px(widths[ix]))
            .h(px(TILE))
            .rounded(corners)
            .overflow_hidden()
            .when(ix == current, |d| d.child(highlight.mark(ix)))
            .children(knob)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .size(px(TILE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(symbol),
            )
            .when(open[ix] > 0.01, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(TILE - 1.))
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .text_size(px(TEXT))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .whitespace_nowrap()
                        .opacity(open[ix] * open[ix])
                        .child(tab.label),
                )
            });
        items.push(
            // The gap belongs to them: a name would go back in while the pointer is in it.
            div()
                .id(key)
                .flex_none()
                .px(px(GAP / 2.))
                .cursor_pointer()
                .on_hover(move |entered, window, cx| {
                    hover(entered, window, cx);
                    let mut now = row.borrow_mut();
                    match (*entered, now.over) {
                        (true, _) => now.over = Some((ix, Instant::now())),
                        (false, Some((was, _))) if was == ix => now.over = None,
                        _ => return,
                    }
                    drop(now);
                    state.update(cx, |_, cx| cx.notify());
                })
                .when(ix != current, |d| {
                    d.on_mouse_down(MouseButton::Left, |_, _, _| {
                        native::haptic(Haptic::Alignment)
                    })
                })
                .on_click(tab.on_click)
                .child(tile),
        );
    }
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .px(px(PAD - GAP / 2.))
        .py(px(PAD))
        .rounded(around)
        .child(glass::pane(id, around, Cut::Panel, None, theme))
        .child(highlight.highlight(corners, Highlight::Lit, theme))
        .children(items)
        .children(name)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_one_says_its_name() {
        let labels = [40., 60., 80.];
        let mut row = Row::new();
        assert!(!row.step(0, &labels, false), "appears in place");
        let (widths, whole) = row.widths(&labels);
        assert_eq!(widths, [TILE + 40. + AFTER, TILE, TILE]);
        assert_eq!(whole, widths.iter().sum::<f32>() + 2. * (GAP + PAD));
        // Another one opens while that closes.
        assert!(row.step(2, &labels, false));
        assert!(!row.step(2, &labels, true));
        assert_eq!(row.widths(&labels).0, [TILE, TILE, TILE + 80. + AFTER]);
    }
}
