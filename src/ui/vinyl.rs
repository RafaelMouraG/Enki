//! A record half out of its sleeve. It slides further out and spins while
//! pointed at.

use std::{f32::consts::TAU, path::PathBuf, time::Instant};

use gpui::{
    canvas, div, img, linear_color_stop, linear_gradient, point, prelude::*, px, quad, size,
    AnyElement, App, BorderStyle, Bounds, BoxShadow, Corners, Hsla, ImageSource, ObjectFit,
    PathBuilder, Pixels, Point, Window,
};

use crate::{
    assets::Icon,
    motion::Spring,
    theme::{radius, with_alpha, Theme},
    ui::components::icon_sized,
};

/// How far the record's center is from the sleeve's, in sleeves.
const OUT: f32 = 0.45;
const FURTHER: f32 = 1.14;
/// Radius of the record, in sleeves.
const DISC: f32 = 0.465;
/// 33⅓ turns a minute.
const TURNS_PER_SECOND: f32 = 100. / 180.;

struct Motion {
    out: Spring,
    speed: Spring,
    /// In turns.
    angle: f32,
    wait: f32,
    last: Instant,
}

impl Motion {
    fn step(&mut self, now: Instant, instant: bool) -> bool {
        let dt = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        let dt = dt.min(1. / 24.);
        if instant {
            self.out.jump(1.);
            self.speed.jump(0.);
            return false;
        }
        if self.wait > 0. {
            self.wait -= dt;
            return true;
        }
        self.out.step(dt);
        self.speed.step(dt);
        self.angle = (self.angle + self.speed.value * TURNS_PER_SECOND * dt).fract();
        !(self.out.settled(1e-3) && self.speed.settled(2e-3)) || self.speed.target > 0.
    }
}

/// Space taken by [`record`] for a sleeve of this size.
pub fn width(sleeve: f32) -> f32 {
    sleeve * (0.5 + OUT * FURTHER + DISC)
}

pub fn record(
    art: Option<&str>,
    sleeve: f32,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = window.use_keyed_state("record", cx, |_, _| Motion {
        out: Spring::new(0., 1.15, 0.78),
        speed: Spring::new(0., 0.7, 1.),
        angle: 0.08,
        wait: 0.3,
        last: Instant::now(),
    });
    let calm = theme.reduce_motion;
    let (moving, out, angle) = state.update(cx, |motion, _| {
        if motion.out.target == 0. {
            motion.out.target = 1.;
        }
        let moving = motion.step(Instant::now(), calm);
        (moving, motion.out.value, motion.angle)
    });
    if moving {
        window.request_animation_frame();
    }

    let label = theme.accent;
    let disc = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center =
                bounds.origin + point(px(sleeve * (0.5 + OUT * out)), bounds.size.height / 2.);
            paint_disc(center, sleeve * DISC, label, angle, window);
        },
    )
    .absolute()
    .inset_0();

    let corner = radius::LG;
    let art = art.map(PathBuf::from).filter(|path| path.exists());
    let front = div()
        .absolute()
        .left_0()
        .top_0()
        .size(px(sleeve))
        .rounded(corner)
        .bg(theme.popover)
        .shadow(vec![BoxShadow {
            color: with_alpha(gpui::black(), 0.38),
            offset: point(px(3.), px(3.)),
            blur_radius: px(14.),
            spread_radius: px(-1.),
        }])
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match art {
            Some(path) => d.child(
                img(ImageSource::from(path))
                    .size_full()
                    .rounded(corner)
                    .object_fit(ObjectFit::Cover),
            ),
            None => d.child(icon_sized(Icon::Music, px(sleeve * 0.3), theme.text_muted)),
        });

    div()
        .id("record")
        .relative()
        .flex_none()
        .w(px(width(sleeve)))
        .h(px(sleeve))
        .on_hover(move |entered, _, cx| {
            if calm {
                return;
            }
            state.update(cx, |motion, cx| {
                motion.out.target = if *entered { FURTHER } else { 1. };
                motion.speed.target = if *entered { 1. } else { 0. };
                cx.notify();
            });
        })
        .child(disc)
        .child(front)
        .into_any_element()
}

fn paint_disc(center: Point<Pixels>, radius: f32, label: Hsla, angle: f32, window: &mut Window) {
    let clear = gpui::transparent_black();
    let circle = |radius: f32| {
        Bounds::new(
            center - point(px(radius), px(radius)),
            size(px(radius * 2.), px(radius * 2.)),
        )
    };
    let around = |turns: f32, radius: f32| {
        let (sin, cos) = (turns * TAU).sin_cos();
        center + point(px(cos * radius), px(sin * radius))
    };
    window.paint_quad(quad(
        circle(radius),
        Corners::all(px(radius)),
        linear_gradient(
            150.,
            linear_color_stop(gpui::rgb(0x24262b), 0.),
            linear_color_stop(gpui::rgb(0x07080a), 0.8),
        ),
        px(1.),
        with_alpha(gpui::white(), 0.14),
        BorderStyle::Solid,
    ));
    // Grooves, with a wider gap here and there between songs.
    for groove in [0.93, 0.87, 0.81, 0.72, 0.66, 0.60, 0.51, 0.45] {
        let groove = groove * radius;
        window.paint_quad(quad(
            circle(groove),
            Corners::all(px(groove)),
            clear,
            px(1.),
            with_alpha(gpui::white(), 0.055),
            BorderStyle::Solid,
        ));
    }
    // The lamp above it: two streaks that stay put while the record turns.
    for middle in [0.875, 0.375] {
        for (half, light) in [(0.055, 0.05), (0.024, 0.07)] {
            let mut streak = PathBuilder::fill();
            streak.move_to(center);
            for ix in 0..=10 {
                let turns = middle - half + 2. * half * ix as f32 / 10.;
                streak.line_to(around(turns, radius * 0.975));
            }
            streak.close();
            if let Ok(streak) = streak.build() {
                window.paint_path(streak, with_alpha(gpui::white(), light));
            }
        }
    }
    let inner = radius * 0.36;
    window.paint_quad(quad(
        circle(inner),
        Corners::all(px(inner)),
        label,
        px(1.),
        with_alpha(gpui::black(), 0.35),
        BorderStyle::Solid,
    ));
    // Print on the label, to see it turn.
    for (from, to, at) in [(0.02, 0.24, 0.26), (0.52, 0.66, 0.26), (0.56, 0.64, 0.18)] {
        let mut print = PathBuilder::stroke(px((radius * 0.03).max(1.)));
        print.move_to(around(angle + from, radius * at));
        for ix in 1..=8 {
            let turns = from + (to - from) * ix as f32 / 8.;
            print.line_to(around(angle + turns, radius * at));
        }
        if let Ok(print) = print.build() {
            window.paint_path(print, with_alpha(gpui::black(), 0.4));
        }
    }
    let hole = (radius * 0.045).max(1.5);
    window.paint_quad(gpui::fill(circle(hole), gpui::rgb(0x0b0c0e)).corner_radii(px(hole)));
}
