//! Water drops as progress marks: one per pomodoro, filling up as it goes.

use gpui::{div, prelude::*, px, Div, Hsla};

use crate::{
    assets::Icon,
    theme::{with_alpha, Theme},
    ui::components::icon_sized,
};

/// What's left to fill of a drop.
pub fn empty(theme: &Theme) -> Hsla {
    with_alpha(theme.text, if theme.is_dark { 0.17 } else { 0.15 })
}

/// A drop filled from the bottom, `level` 0..=1.
pub fn drop(size: f32, level: f32, color: Hsla, empty: Hsla) -> Div {
    let level = level.clamp(0., 1.);
    // The shape sits in the middle of its square, so map the level onto it.
    let height = size * (0.06 + 0.86 * level);
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .when(level < 0.995, |d| {
            d.child(icon_sized(Icon::DropFill, px(size), empty))
        })
        .when(level > 0.005, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .w(px(size))
                    .h(px(if level > 0.995 { size } else { height }))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .bottom_0()
                            .child(icon_sized(Icon::DropFill, px(size), color)),
                    ),
            )
        })
}

/// A row of `total` drops with the first `level` of them full; the fraction
/// fills the next one part of the way.
pub fn drops(total: u32, level: f32, size: f32, color: Hsla, theme: &Theme) -> Div {
    let empty = empty(theme);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(size * 0.16))
        .children((0..total).map(|ix| drop(size, level - ix as f32, color, empty)))
}
