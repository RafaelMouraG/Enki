//! Water in small glass shapes, drawn by GPUI: it pours in, sloshes when
//! poked and comes to rest, after which nothing is redrawn. Used by the charts.

use std::f32::consts::PI;

use gpui::{
    linear_color_stop, linear_gradient, point, px, quad, size, Background, BorderStyle, Bounds,
    Corners, Hsla, PathBuilder, Pixels, Window,
};

use crate::{
    motion::Spring,
    scene::water_tones,
    theme::{radius, with_alpha, Theme},
};

/// Waves that stay when the water rests, so it still looks like water.
const REST: f32 = 0.45;
const ROUGHEST: f32 = 3.0;
/// Points along the surface.
const STEPS: usize = 40;

/// The moving part. The level goes from 0 to 1; everything else is in pixels.
#[derive(Clone, Debug)]
pub struct Fluid {
    level: Spring,
    /// How much the right side is above the middle; the left mirrors it.
    tilt: Spring,
    /// Height of the small waves.
    chop: f32,
    phase: f32,
    /// Seconds left before it starts to pour.
    wait: f32,
}

impl Fluid {
    pub fn empty(wait: f32) -> Self {
        Self {
            level: Spring::new(0., 0.95, 0.74),
            tilt: Spring::new(0., 1.9, 0.12),
            chop: 0.,
            phase: wait * 11.,
            wait,
        }
    }

    pub fn pour(&mut self, level: f32) {
        self.level.target = level;
    }

    /// Fills at once, without moving.
    pub fn fill(&mut self, level: f32) {
        self.level.jump(level);
        self.tilt.jump(0.);
        self.chop = 0.;
        self.wait = 0.;
    }

    /// Knocks on the glass; the sign says from which side.
    pub fn poke(&mut self, push: f32) {
        self.tilt.velocity = (self.tilt.velocity + push).clamp(-70., 70.);
        self.chop = (self.chop + push.abs() * 0.016).min(ROUGHEST);
    }

    /// Returns whether it's still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.wait > 0. {
            self.wait -= dt;
            return true;
        }
        self.level.step(dt);
        self.tilt.step(dt);
        // Rising water keeps itself rough.
        let flow = (self.level.velocity.abs() * 4.).min(ROUGHEST);
        self.chop = (self.chop * (-1.6 * dt).exp()).max(flow);
        self.phase = (self.phase + dt * 6.5) % (200. * PI);
        !(self.level.settled(6e-4) && self.tilt.settled(0.07) && self.chop < 0.12)
    }

    /// How far the surface is below the level at `x`, with `u` going from -1 on
    /// the left to 1 on the right.
    fn surface(&self, u: f32, x: f32, lag: f32, room: f32) -> f32 {
        let wave = (x * 0.23 + self.phase + lag).sin() * 0.62
            + (x * 0.39 - self.phase * 1.3 + lag * 2.1).sin() * 0.38;
        let height = (self.chop + REST).min(room);
        -(self.tilt.value.clamp(-room, room) * u + height * wave)
    }
}

/// Colors of the water in one theme.
#[derive(Clone, Copy, Debug)]
pub struct WaterInk {
    pub top: Hsla,
    pub bottom: Hsla,
    pub line: Hsla,
}

impl WaterInk {
    pub fn new(theme: &Theme) -> Self {
        let [line, top, bottom] = water_tones(theme.accent, theme.is_dark);
        Self { top, bottom, line }
    }

    pub fn faded(self, by: f32) -> Self {
        let fade = |color: Hsla| with_alpha(color, color.a * by);
        Self {
            top: fade(self.top),
            bottom: fade(self.bottom),
            line: fade(self.line),
        }
    }
}

/// A box with one radius for its two top corners and one for the bottom ones.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub bounds: Bounds<Pixels>,
    pub top: f32,
    pub bottom: f32,
}

impl Shape {
    /// Where the outline starts and ends at `x` pixels from the left, measured
    /// from the top.
    fn span(&self, x: f32) -> (f32, f32) {
        let (w, h) = (
            f32::from(self.bounds.size.width),
            f32::from(self.bounds.size.height),
        );
        let inset = |radius: f32| {
            let from_edge = x.min(w - x).max(0.);
            if from_edge >= radius {
                0.
            } else {
                let across = radius - from_edge;
                radius - (radius * radius - across * across).max(0.).sqrt()
            }
        };
        (inset(self.top), h - inset(self.bottom))
    }

    fn corners(&self) -> Corners<Pixels> {
        Corners {
            top_left: px(self.top),
            top_right: px(self.top),
            bottom_left: px(self.bottom),
            bottom_right: px(self.bottom),
        }
    }
}

/// Fills the shape with water up to its level.
pub fn paint_water(shape: Shape, fluid: &Fluid, ink: WaterInk, window: &mut Window) {
    let (w, h) = (
        f32::from(shape.bounds.size.width),
        f32::from(shape.bounds.size.height),
    );
    let depth = fluid.level.value * h;
    if depth < 0.6 || w < 2. {
        return;
    }
    let origin = shape.bounds.origin;
    let at = |x: f32, y: f32| origin + point(px(x), px(y));
    // Closer together near the sides, where the corners are.
    let columns = (0..=STEPS).map(|ix| {
        let u = -(PI * ix as f32 / STEPS as f32).cos();
        (u, w * (u + 1.) / 2.)
    });
    let room = depth * 0.45;
    let profile = |lag: f32, lift: f32| -> Vec<[f32; 3]> {
        columns
            .clone()
            .map(|(u, x)| {
                let (top, bottom) = shape.span(x);
                let y = h - depth - lift + fluid.surface(u, x, lag, room);
                [x, y.clamp(top, bottom), bottom]
            })
            .collect()
    };
    let mut body = |points: &[[f32; 3]], color: Background| {
        let mut path = PathBuilder::fill();
        path.move_to(at(points[0][0], points[0][1]));
        for [x, y, _] in &points[1..] {
            path.line_to(at(*x, *y));
        }
        for [x, _, bottom] in points.iter().rev() {
            path.line_to(at(*x, *bottom));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    // Water seen through the far side of the glass, a little higher.
    let behind = profile(2.3, 1.2 + fluid.chop * 0.35);
    body(&behind, with_alpha(ink.top, ink.top.a * 0.34).into());
    let front = profile(0., 0.);
    body(
        &front,
        linear_gradient(
            180.,
            linear_color_stop(ink.top, 0.),
            linear_color_stop(ink.bottom, 1.),
        ),
    );
    let mut line = PathBuilder::stroke(px(1.2));
    let mut drawing = false;
    for [x, y, bottom] in front {
        if bottom - y < 0.8 {
            drawing = false;
        } else if drawing {
            line.line_to(at(x, y + 0.6));
        } else {
            line.move_to(at(x, y + 0.6));
            drawing = true;
        }
    }
    if let Ok(line) = line.build() {
        window.paint_path(line, ink.line);
    }
}

/// A narrow glass with water in it. `lit` goes to 1 for the one being pointed at.
pub fn paint_tube(
    bounds: Bounds<Pixels>,
    fluid: &Fluid,
    ink: WaterInk,
    lit: f32,
    theme: &Theme,
    window: &mut Window,
) {
    const WALL: f32 = 2.5;
    let w = f32::from(bounds.size.width);
    let foot = f32::from(radius::of(w)).max(WALL + 3.);
    let glass = Shape {
        bounds,
        top: 4.,
        bottom: foot,
    };
    let (body, rim, shine) = if theme.is_dark {
        (
            with_alpha(gpui::black(), 0.20 - 0.06 * lit),
            with_alpha(gpui::white(), 0.15 + 0.17 * lit),
            0.34,
        )
    } else {
        (
            with_alpha(gpui::white(), 0.42 + 0.2 * lit),
            with_alpha(theme.text, 0.13 + 0.12 * lit),
            0.75,
        )
    };
    window.paint_quad(quad(
        bounds,
        glass.corners(),
        body,
        px(1.),
        rim,
        BorderStyle::Solid,
    ));
    let inner = Shape {
        bounds: Bounds::new(
            bounds.origin + point(px(WALL), px(WALL)),
            size(px(w - 2. * WALL), bounds.size.height - px(2. * WALL)),
        ),
        top: 2.,
        bottom: foot - WALL,
    };
    paint_water(inner, fluid, ink, window);
    // Light running down the left of the glass.
    let height = f32::from(bounds.size.height);
    let streak = Bounds::new(
        bounds.origin + point(px(WALL + 3.), px(7.)),
        size(px(1.6), px((height * 0.62 - 7.).max(0.))),
    );
    window.paint_quad(quad(
        streak,
        Corners::all(px(0.8)),
        linear_gradient(
            180.,
            linear_color_stop(with_alpha(gpui::white(), shine), 0.),
            linear_color_stop(with_alpha(gpui::white(), 0.), 1.),
        ),
        px(0.),
        gpui::transparent_black(),
        BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_pours_in_and_then_rests() {
        let mut fluid = Fluid::empty(0.2);
        fluid.pour(0.6);
        assert!(fluid.step(0.1), "waiting counts as moving");
        assert_eq!(fluid.level.value, 0.);
        let mut frames = 0;
        while fluid.step(1. / 60.) {
            frames += 1;
            assert!(frames < 600, "never settles: {fluid:?}");
        }
        assert!((fluid.level.value - 0.6).abs() < 1e-3);
        fluid.poke(60.);
        assert!(fluid.step(1. / 60.));
        while fluid.step(1. / 60.) {
            frames += 1;
            assert!(frames < 1200, "never settles after a knock: {fluid:?}");
        }
    }

    #[test]
    fn the_outline_follows_the_corners() {
        let shape = Shape {
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(40.), px(100.))),
            top: 0.,
            bottom: 20.,
        };
        assert_eq!(shape.span(20.), (0., 100.));
        let (top, bottom) = shape.span(0.);
        assert_eq!((top, bottom), (0., 80.));
        assert_eq!(shape.span(5.).1, shape.span(35.).1);
        assert!(shape.span(5.).1 > 80. && shape.span(5.).1 < 100.);
    }
}
