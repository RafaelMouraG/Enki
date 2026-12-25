//! What surfaces are made of.
//!
//! - [`pane`] is for what stands right in front of the water: the scene draws it,
//!   so it can bend what's behind (see `scene::glass`).
//! - [`sheet`] is for cards in pages that scroll, where the scene would trail behind.
//!   GPUI draws a tint and a hairline that's lit where the light comes from.
//! - [`paint_over`] is for what comes out in front of other things. It takes them
//!   away from under it, so the scene can show its glass there.
//!
//! Without the scene the first two are macOS's own glass, or drawn.

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::{
    canvas, linear_color_stop, linear_gradient, point, prelude::*, px, quad, size, AnyElement,
    Background, BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Hsla, Pixels, Point,
    SharedString, UnderlineStyle, Window,
};

use crate::{
    native::{self, GlassStyle},
    scene::{
        self, Stage,
        glass::{Cut, Pane, Pour},
        song::SongBox,
    },
    theme::{with_alpha, Theme},
    ui::water,
};

/// How much of the pointer's light something has, 0..=1.
pub type Lift = Rc<Cell<f32>>;

/// A song for glass to hold, as a liquid that shows how far it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filling {
    pub pour: Pour,
    pub song: SongBox,
    /// Its front, what's right behind that and how it starts, for where the scene can't
    /// pour it.
    pub tones: [Hsla; 3],
}

/// Goes first inside a `relative` container with the same corner radius.
pub fn pane(
    key: impl Into<SharedString>,
    radius: Pixels,
    cut: Cut,
    lift: Option<Lift>,
    theme: &Theme,
) -> AnyElement {
    holding(key.into(), radius, cut, lift, None, theme)
}

/// A pane with a song in it.
pub fn vessel(
    key: impl Into<SharedString>,
    radius: Pixels,
    filling: Filling,
    theme: &Theme,
) -> AnyElement {
    holding(key.into(), radius, Cut::Panel, None, Some(filling), theme)
}

fn holding(
    key: SharedString,
    radius: Pixels,
    cut: Cut,
    lift: Option<Lift>,
    filling: Option<Filling>,
    theme: &Theme,
) -> AnyElement {
    let theme = theme.clone();
    fill(move |bounds, window| {
        // The scene doesn't clip anything.
        let visible = bounds.intersect(&window.content_mask().bounds);
        if visible.is_empty() {
            return;
        }
        if theme.bends_glass() {
            if let Some((stage, offset)) = water::behind(window) {
                let lift = lift.as_ref().map_or(0., |lift| lift.get());
                let pane = Pane::new(rect(visible - offset), radius.into(), cut);
                place(pane.lifted(lift), filling, &stage);
                return;
            }
        }
        backing(&key, bounds, radius, cut != Cut::Menu, &theme, window);
        if let Some(filling) = filling {
            paint_song(bounds, radius, &filling, window);
        }
    })
}

fn place(pane: Pane, filling: Option<Filling>, stage: &Stage) {
    stage.place_glass(match filling {
        Some(filling) => {
            stage.place_song(filling.song);
            pane.holding(filling.pour)
        }
        None => pane,
    });
}

/// The backing of a card. Goes first inside a `relative` container with the same
/// corner radius.
pub fn sheet(key: impl Into<SharedString>, radius: Pixels, theme: &Theme) -> AnyElement {
    let (key, theme) = (key.into(), theme.clone());
    fill(move |bounds, window| backing(&key, bounds, radius, false, &theme, window))
}

/// The backing of something to press on a card: lighter glass that lights up with
/// the pointer. A `shy` one isn't there until then.
pub fn knob(radius: Pixels, shy: bool, lift: Option<Lift>, theme: &Theme) -> AnyElement {
    let theme = theme.clone();
    fill(move |bounds, window| {
        let lift = lift.map_or(0., |lift| lift.get().clamp(0., 1.));
        let there = if shy { lift } else { 1. };
        if there < 0.01 {
            return;
        }
        let (rest, lit) = if theme.is_dark { (0.07, 0.15) } else { (0.55, 0.85) };
        let fill = with_alpha(gpui::white(), (rest + (lit - rest) * lift) * there);
        paint_fill(bounds, radius, fill, window);
        paint_rim(bounds, radius, 0.8 * there + 0.4 * lift, &theme, window);
    })
}

/// The backing of something small in front of everything else. Goes first inside a
/// container with the same corner radius.
pub fn tile(radius: Pixels, theme: &Theme) -> AnyElement {
    let theme = theme.clone();
    fill(move |bounds, window| {
        // The scene doesn't clip anything.
        let visible = bounds.intersect(&window.content_mask().bounds);
        if !visible.is_empty() {
            let at = Shape::new(visible, radius);
            paint_over(&at, Cut::Menu, 1., &theme, window);
        }
    })
}

/// Goes on glass that's the chosen one, or on: see [`paint_lit`].
pub fn lit(radius: Pixels, lit: f32, theme: &Theme) -> AnyElement {
    let theme = theme.clone();
    fill(move |bounds, window| paint_lit(bounds, radius, lit, &theme, window))
}

/// A tile that's lit from inside, like the one in the bar of pages. `lit` is how much,
/// 0..=1.
pub fn paint_lit(
    bounds: Bounds<Pixels>,
    radius: Pixels,
    lit: f32,
    theme: &Theme,
    window: &mut Window,
) {
    let lit = lit.clamp(0., 1.);
    if lit < 0.01 || bounds.is_empty() {
        return;
    }
    let with = |color: Hsla| with_alpha(color, color.a * lit);
    paint_fill(bounds, radius, with(theme.lit.edge), window);
    // Nothing GPUI has fades out from the middle except for shadows, so the light is
    // one, small enough to be gone at the corners.
    let least = bounds.size.width.min(bounds.size.height);
    let glow = BoxShadow {
        color: with(theme.lit.core),
        offset: point(px(0.), px(0.)),
        blur_radius: least * 0.225,
        spread_radius: -least * 0.1,
    };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.paint_layer(bounds, |window| {
            window.paint_shadows(bounds, Corners::all(least * 0.36), &[glow])
        })
    });
    paint_rim(bounds, radius, 0.9 * lit, theme, window);
}

/// Goes on glass that's filled with light from the left, up to `level` of its width.
pub fn level(radius: Pixels, level: f32, theme: &Theme) -> AnyElement {
    let lit = theme.lit;
    let start = with_alpha(lit.edge, lit.edge.a * 0.35);
    // Words may lie across it.
    let line = with_alpha(lit.mark, 0.5);
    fill(move |bounds, window| paint_up_to(bounds, radius, level, [start, lit.core], line, window))
}

/// Fills a tile up to `level` of its width, with a line where that is.
fn paint_up_to(
    bounds: Bounds<Pixels>,
    radius: Pixels,
    level: f32,
    [start, end]: [Hsla; 2],
    line: Hsla,
    window: &mut Window,
) {
    let level = level.clamp(0., 1.);
    if level < 0.005 || bounds.is_empty() {
        return;
    }
    let front = bounds.size.width * level;
    let filled = Bounds::new(bounds.origin, size(front, bounds.size.height));
    window.with_content_mask(Some(ContentMask { bounds: filled }), |window| {
        let light = linear_gradient(
            90.,
            linear_color_stop(start, 0.),
            linear_color_stop(end, level),
        );
        paint_fill(bounds, radius, light, window);
    });
    if level < 0.99 {
        let at = bounds.origin + point(front - px(1.5), px(0.));
        let there = Bounds::new(at, size(px(1.5), bounds.size.height));
        paint_fill(there, px(0.75), line, window);
    }
}

/// A song without the scene: its liquid lies still, up to where the song is.
fn paint_song(bounds: Bounds<Pixels>, radius: Pixels, filling: &Filling, window: &mut Window) {
    let SongBox {
        playing,
        playhead,
        held,
    } = filling.song;
    let share = held.or(playhead.map(|playhead| playhead.share(Instant::now())));
    let start = (filling.pour.start / f32::from(bounds.size.width)).min(1.);
    let level = start + (1. - start) * share.unwrap_or(1.);
    let there = if playing { 0.9 } else { 0.6 };
    let [line, near, far] = filling.tones.map(|tone| with_alpha(tone, there));
    paint_up_to(bounds, radius, level, [far, near], line, window);
}

/// Paints across the container it's in.
fn fill(paint: impl FnOnce(Bounds<Pixels>, &mut Window) + 'static) -> AnyElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(bounds, window))
        .absolute()
        .inset_0()
        .into_any_element()
}

fn backing(
    key: &SharedString,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    clear: bool,
    theme: &Theme,
    window: &mut Window,
) {
    if theme.native_glass && !theme.scene {
        // The native view isn't clipped by GPUI.
        let visible = bounds.intersect(&window.content_mask().bounds);
        if visible.size.width > px(1.) && visible.size.height > px(1.) {
            let style = GlassStyle {
                radius,
                tint: theme.glass_tint,
                clear,
                dark: theme.is_dark,
            };
            native::glass_place(window, key.clone(), visible, &style);
        }
        // The same rim as all the other glass has.
        paint_rim(bounds, radius, 0.8, theme, window);
        return;
    }
    if !theme.liquid() {
        paint_fill(bounds, radius, theme.card, window);
        paint_line(bounds, radius, theme.border, window);
        return;
    }
    paint_fill(bounds, radius, theme.glass_fill, window);
    let sheen = theme.glass_sheen;
    let shine = linear_gradient(
        160.,
        linear_color_stop(sheen, 0.),
        linear_color_stop(with_alpha(sheen, 0.), 0.7),
    );
    paint_fill(bounds, radius, shine, window);
    paint_rim(bounds, radius, 1., theme, window);
}

pub fn paint_fill(
    bounds: Bounds<Pixels>,
    radius: Pixels,
    fill: impl Into<Background>,
    window: &mut Window,
) {
    window.paint_quad(quad(
        bounds,
        corners(bounds, radius),
        fill,
        px(0.),
        gpui::transparent_black(),
        BorderStyle::Solid,
    ));
}

fn corners(bounds: Bounds<Pixels>, radius: Pixels) -> Corners<Pixels> {
    Corners::all(radius).clamp_radii_for_quad_size(bounds.size)
}

fn paint_line(bounds: Bounds<Pixels>, radius: Pixels, color: Hsla, window: &mut Window) {
    window.paint_quad(quad(
        bounds,
        corners(bounds, radius),
        // GPUI blends from this to the line at its inner edge, where black would show.
        with_alpha(color, 0.),
        px(1.),
        color,
        BorderStyle::Solid,
    ));
}

/// The hairline around drawn glass: lit at the corner that faces the light and at
/// the one across, like the rim of the panes in the scene. `strength` is 1 for a
/// card. What isn't glass gets a plain line.
pub fn paint_rim(
    bounds: Bounds<Pixels>,
    radius: Pixels,
    strength: f32,
    theme: &Theme,
    window: &mut Window,
) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let r = f32::from(corners(bounds, radius).top_left);
    if width < 2. || height < 2. {
        return;
    }
    if !theme.liquid() {
        let line = with_alpha(theme.border_strong, theme.border_strong.a * strength.min(1.));
        paint_line(bounds, radius, line, window);
        return;
    }
    let (faint, lit) = (theme.glass_rim, theme.glass_highlight);
    let at = |x: f32, y: f32| {
        let toward = (1. - x / width - y / height).clamp(-1., 1.);
        let light = toward.abs().powf(1.3) * if toward > 0. { 1. } else { 0.7 };
        with_alpha(lit, ((faint.a + (lit.a - faint.a) * light) * strength).min(1.))
    };
    if !theme.is_dark {
        // White on white needs an outline, around the white one.
        let outline = with_alpha(gpui::black(), 0.06 * strength);
        paint_line(bounds.dilate(px(1.)), radius + px(1.), outline, window);
    }
    // What a line needs is a gradient, which borders can't have. Along the corners
    // it's made of short pieces, along the sides a gradient does.
    let mut piece = |x: f32, y: f32, w: f32, h: f32, color: Hsla| {
        let mask = Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h)));
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            paint_line(bounds, radius, color, window)
        });
    };
    let steps = (r / 3.).ceil().max(1.);
    let tall = r / steps;
    for step in 0..steps as usize {
        let y = tall * step as f32;
        // Where the arc is at that height.
        let up = 1. - (y + tall / 2.) / r;
        let x = r * (1. - (1. - up * up).max(0.).sqrt());
        let below = height - y - tall;
        for (left, top, dot) in [
            (0., y, at(x, y)),
            (width - r, y, at(width - x, y)),
            (0., below, at(x, height - y)),
            (width - r, below, at(width - x, height - y)),
        ] {
            piece(left, top, r, tall, dot);
        }
    }
    let mut side = |x: f32, y: f32, w: f32, h: f32, angle: f32, from: Hsla, to: Hsla| {
        if w <= 0. || h <= 0. {
            return;
        }
        let line = Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h)));
        let gradient = linear_gradient(
            angle,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        );
        window.paint_quad(gpui::fill(line, gradient));
    };
    let (across, down) = (width - 2. * r, height - 2. * r);
    side(r, 0., across, 1., 90., at(r, 0.), at(width - r, 0.));
    side(r, height - 1., across, 1., 90., at(r, height), at(width - r, height));
    side(0., r, 1., down, 180., at(0., r), at(0., height - r));
    side(width - 1., r, 1., down, 180., at(width, r), at(width, height - r));
}

/// Left, top, width and height.
fn rect(bounds: Bounds<Pixels>) -> [f32; 4] {
    [
        bounds.origin.x,
        bounds.origin.y,
        bounds.size.width,
        bounds.size.height,
    ]
    .map(f32::from)
}

/// Opacity for the glass painted after this call, until the next one: GPUI's own
/// `opacity` only reaches what GPUI paints.
pub fn fade(window: &Window, alpha: f32) {
    native::glass_fade(window, alpha);
    if let Some((stage, _)) = water::behind(window) {
        stage.fade_glass(alpha);
    }
}

/// A shape, or two that flow into each other. It has to match `shape_of` in
/// glass.wgsl.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    pub other: Option<(Bounds<Pixels>, Pixels)>,
    pub join: f32,
    pub filling: Option<Filling>,
}

impl Shape {
    pub fn new(bounds: Bounds<Pixels>, radius: Pixels) -> Self {
        Self {
            bounds,
            radius,
            other: None,
            join: 0.,
            filling: None,
        }
    }

    pub fn holding(self, filling: Filling) -> Self {
        Self {
            filling: Some(filling),
            ..self
        }
    }

    pub fn moved(&self, by: Point<Pixels>) -> Self {
        Self {
            bounds: self.bounds + by,
            other: self.other.map(|(other, radius)| (other + by, radius)),
            ..*self
        }
    }

    fn whole(&self) -> Bounds<Pixels> {
        self.other
            .map_or(self.bounds, |(other, _)| self.bounds.union(&other))
    }

    /// How far a point is from its edge, negative inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let to = |bounds: Bounds<Pixels>, radius: Pixels| {
            let [left, top, width, height] = rect(bounds);
            let (half_w, half_h) = (width / 2., height / 2.);
            let r = f32::from(radius).min(half_w.min(half_h));
            let qx = (x - left - half_w).abs() - half_w + r;
            let qy = (y - top - half_h).abs() - half_h + r;
            qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - r
        };
        let a = to(self.bounds, self.radius);
        let Some((other, radius)) = self.other else {
            return a;
        };
        let b = to(other, radius);
        let k = self.join.max(0.01);
        let h = (k - (a - b).abs()).max(0.) / k;
        a.min(b) - h * h * k * 0.25
    }
}

/// A rectangle of whole device pixels, and how much of it a shape covers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Strip {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    cover: f32,
}

/// Cuts a shape into rows of pixels. The ones that are the same go together.
fn strips(shape: &Shape, scale: f32) -> Vec<Strip> {
    let [left, top, width, height] = rect(shape.whole()).map(|v| v * scale);
    let (first, last) = ((left - 1.).floor(), (left + width + 1.).ceil());
    let mut done: Vec<Strip> = Vec::new();
    // Where the row before starts in there.
    let mut before = 0..0;
    let mut y = (top - 1.).floor();
    while y < (top + height + 1.).ceil() {
        let mut row = Vec::new();
        let mut x = first;
        let at = |x: f32| shape.distance((x + 0.5) / scale, (y + 0.5) / scale) * scale;
        while x < last {
            // Nothing changes nearer than this, so there's no need to look.
            let distance = at(x);
            let free = (distance.abs() - 0.5).floor().max(0.) + 1.;
            if distance >= 0.5 {
                x += free;
                continue;
            }
            let (from, cover) = (x, (0.5 - distance).min(1.));
            if cover >= 1. {
                x += free;
                while x < last {
                    let distance = at(x);
                    if distance > -0.5 {
                        break;
                    }
                    x += (-distance - 0.5).floor().max(0.) + 1.;
                }
                x = x.min(last);
            } else {
                x += 1.;
            }
            row.push(Strip {
                x: from,
                y,
                width: x - from,
                height: 1.,
                cover,
            });
        }
        let same = row.len() == before.len()
            && done[before.clone()].iter().zip(&row).all(|(a, b)| {
                a.x == b.x && a.width == b.width && (a.cover - b.cover).abs() < 1. / 256.
            });
        if same {
            for strip in &mut done[before.clone()] {
                strip.height += 1.;
            }
        } else {
            before = done.len()..done.len() + row.len();
            done.append(&mut row);
        }
        y += 1.;
    }
    done
}

/// Glass in front of other things can show the scene: that's under everything GPUI
/// paints, and [`clear`] takes away what's between them.
pub fn shows_through(theme: &Theme) -> bool {
    theme.bends_glass() && scene::has_own_layer() && native::underlines_erase()
}

/// Takes away what GPUI painted there so far, for glass the scene has there, and puts
/// its shadow around it. Only where glass `shows_through`.
pub fn clear(shape: &Shape, alpha: f32, theme: &Theme, window: &mut Window) {
    paint_shadow(shape, alpha, theme, window);
    let scale = window.scale_factor();
    let strips = strips(shape, scale);
    window.paint_layer(shape.whole().dilate(px(1.)), |window| {
        for strip in strips {
            let at = |v: f32| px(v / scale);
            window.paint_underline(
                point(at(strip.x), at(strip.y)),
                at(strip.width),
                &UnderlineStyle {
                    thickness: at(strip.height),
                    // Should they not erase after all, it's a plain panel.
                    color: Some(with_alpha(theme.popover, strip.cover * alpha)),
                    wavy: false,
                },
            );
        }
    });
}

fn paint_shadow(shape: &Shape, alpha: f32, theme: &Theme, window: &mut Window) {
    let mut shadows = theme.popover_shadow();
    for shadow in &mut shadows {
        shadow.color.a *= alpha;
    }
    // GPUI doesn't count what's blurred as part of a shadow, so without a layer what
    // comes next to it could end up below.
    window.paint_layer(shape.whole().dilate(px(48.)), |window| {
        window.paint_shadows(shape.bounds, corners(shape.bounds, shape.radius), &shadows)
    });
}

/// Glass in front of whatever was painted before it.
pub fn paint_over(
    shape: &Shape,
    cut: Cut,
    alpha: f32,
    theme: &Theme,
    window: &mut Window,
) {
    let scene = water::behind(window).filter(|_| shows_through(theme));
    let Some((stage, offset)) = scene else {
        paint_shadow(shape, alpha, theme, window);
        let fill = with_alpha(theme.popover, theme.popover.a * alpha);
        paint_fill(shape.bounds, shape.radius, fill, window);
        if let Some(filling) = &shape.filling {
            paint_song(shape.bounds, shape.radius, filling, window);
        }
        paint_rim(shape.bounds, shape.radius, alpha, theme, window);
        return;
    };
    clear(shape, alpha, theme, window);
    let mut pane = Pane::new(rect(shape.bounds - offset), shape.radius.into(), cut);
    if let Some((other, radius)) = shape.other {
        pane = pane.joined(rect(other - offset), radius.into(), shape.join);
    }
    place(pane.faded(alpha), shape.filling, &stage);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn area(strips: &[Strip]) -> f32 {
        strips.iter().map(|s| s.width * s.height * s.cover).sum()
    }

    #[test]
    fn strips_cover_a_shape_and_nothing_else() {
        let shape = Shape::new(bounds(10.25, 20., 200., 120.), px(18.));
        for scale in [1., 1.5, 2.] {
            let strips = strips(&shape, scale);
            let missing = (4. - std::f32::consts::PI) * 18. * 18.;
            let wanted = (200. * 120. - missing) * scale * scale;
            let got = area(&strips);
            assert!((got / wanted - 1.).abs() < 0.002, "{scale}: {got} of {wanted}");
            // Rows that are the same went together.
            assert!(strips.len() < 1000, "{scale}: {}", strips.len());
            let tallest = strips.iter().map(|s| s.height).fold(0., f32::max);
            assert!(tallest >= (120. - 2. * 18. - 1.) * scale, "{tallest}");
            for strip in &strips {
                assert_eq!([strip.x, strip.y].map(f32::fract), [0., 0.]);
            }
        }
    }

    #[test]
    fn shapes_that_come_close_flow_together() {
        let (button, menu) = (bounds(100., 0., 100., 34.), bounds(0., 42., 208., 150.));
        let apart = Shape::new(menu, px(18.));
        let joined = Shape {
            other: Some((button, px(17.))),
            join: 24.,
            ..apart
        };
        // Right between them.
        assert!(apart.distance(150., 38.) > 0.);
        assert!(joined.distance(150., 38.) < 0.);
        // Far from the other one nothing changes.
        assert_eq!(joined.distance(20., 180.), apart.distance(20., 180.));
        let covered = area(&strips(&joined, 2.));
        let sum = area(&strips(&apart, 2.)) + area(&strips(&Shape::new(button, px(17.)), 2.));
        assert!(covered > sum, "the neck between them counts too");
    }
}
