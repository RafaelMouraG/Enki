//! The pearl that rests at the current page on the scale of the sidebar. GPUI
//! paints it, lit like the float that the water scene draws on the other scale.

use std::sync::Arc;

use gpui::{
    point, px, size, App, Bounds, BoxShadow, Corners, Hsla, Pixels, Point, RenderImage, Window,
};
use image::{Frame, Rgba, RgbaImage};

use crate::{
    color::linear_to_srgb,
    scene::Look,
    theme::{with_alpha, Theme},
};

pub const RADIUS: f32 = 6.5;
/// Clear pixels around the ball, for its edge.
const EDGE: f32 = 1.;

/// What it's made of: its color in linear light, how much it shines and how many
/// device pixels its picture has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Material {
    body: [f32; 3],
    shine: f32,
    pixels: u32,
}

/// Keeps the picture between frames.
#[derive(Default)]
pub struct Pearl {
    picture: Option<(Material, Arc<RenderImage>)>,
}

impl Pearl {
    /// White in the dark, a drop of `accent` in the light.
    pub fn picture(
        &mut self,
        accent: Hsla,
        theme: &Theme,
        window: &mut Window,
        cx: &mut App,
    ) -> Arc<RenderImage> {
        let look = Look::new(accent, theme.is_dark, theme.scrim, 0.);
        let (body, shine) = if theme.is_dark {
            (look.ink, 0.35)
        } else {
            (look.deep.map(|c| c * 1.1), 0.6)
        };
        let across = 2. * (RADIUS + EDGE) * window.scale_factor();
        let material = Material {
            body,
            shine,
            pixels: across.round().max(8.) as u32,
        };
        if let Some((made_of, picture)) = &self.picture {
            if *made_of == material {
                return picture.clone();
            }
        }
        let picture = Arc::new(RenderImage::new(vec![Frame::new(ball(material))]));
        if let Some((_, old)) = self.picture.replace((material, picture.clone())) {
            cx.drop_image(old, Some(window));
        }
        picture
    }
}

/// `stretch` is how much taller it is on the move than at rest.
pub fn paint(picture: Arc<RenderImage>, center: Point<Pixels>, stretch: f32, window: &mut Window) {
    let shape = |radius: f32| {
        let across = px(2. * radius);
        Bounds::centered_at(center, size(across / stretch.sqrt(), across * stretch))
    };
    let shadow = BoxShadow {
        color: with_alpha(gpui::black(), 0.36),
        offset: point(px(1.), px(3.)),
        blur_radius: px(6.),
        spread_radius: px(-1.),
    };
    let ball = shape(RADIUS);
    window.paint_shadows(ball, Corners::all(ball.size.width / 2.), &[shadow]);
    if let Err(err) = window.paint_image(
        shape(RADIUS + EDGE),
        Corners::default(),
        picture,
        0,
        false,
    ) {
        log::warn!("pearl: {err:#}");
    }
}

/// The same light as `with_float` in `water.wgsl`.
fn ball(material: Material) -> RgbaImage {
    let middle = material.pixels as f32 / 2.;
    let radius = middle * RADIUS / (RADIUS + EDGE);
    let unit = |v: [f32; 3]| {
        let length = v.iter().map(|c| c * c).sum::<f32>().sqrt();
        v.map(|c| c / length)
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    let (sun, glint) = (unit([-0.4, -0.8, 0.55]), unit([-0.35, -0.7, 0.8]));
    RgbaImage::from_fn(material.pixels, material.pixels, |x, y| {
        let [x, y] = [x, y].map(|at| (at as f32 + 0.5 - middle) / radius);
        let away = x.hypot(y);
        let up = unit([x, y, (1. - away * away).max(0.).sqrt() + 0.001]);
        let lit = 0.62 + 0.38 * dot(up, sun);
        let shine = dot(up, glint).max(0.).powi(40) * material.shine;
        let [r, g, b] = material
            .body
            .map(|c| (linear_to_srgb((c * lit + shine).clamp(0., 1.)) * 255.).round() as u8);
        let cover = ((1. - away) * radius + 0.5).clamp(0., 1.);
        // GPUI wants blue first.
        Rgba([b, g, r, (cover * 255.).round() as u8])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_ball_lit_from_above() {
        let picture = ball(Material {
            body: [0.9, 0.9, 0.9],
            shine: 0.35,
            pixels: 30,
        });
        let at = |x: u32, y: u32| picture.get_pixel(x, y).0;
        for (x, y) in [(0, 0), (29, 0), (0, 29), (29, 29), (15, 0)] {
            assert_eq!(at(x, y)[3], 0, "clear around it: {x}, {y}");
        }
        assert_eq!(at(15, 15)[3], 255);
        assert!(at(11, 6)[0] > at(15, 15)[0], "light comes from the top left");
        assert!(at(15, 15)[0] > at(19, 25)[0], "and leaves the bottom in shade");
    }
}
