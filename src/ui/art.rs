//! Album covers. GPUI shrinks a picture by picking a few of its pixels, which leaves
//! jagged edges where a cover of hundreds of them goes into a corner of the player.
//! These are brought to the size they're shown at first, with all of it counted in.

use std::{future::Future, path::PathBuf, sync::Arc};

use gpui::{
    img, prelude::*, px, App, Asset, ImageCacheError, Img, ObjectFit, Pixels, RenderImage, Window,
};
use image::{imageops::FilterType, DynamicImage, Frame, RgbaImage};

use crate::wallpaper;

/// The cover in this file, as a square.
pub fn cover(path: PathBuf, side: f32, corners: Pixels) -> Img {
    img(move |window: &mut Window, cx: &mut App| {
        let pixels = (side * window.scale_factor()).ceil() as u32;
        window.use_asset::<Shrunk>(&(path.clone(), pixels), cx)
    })
    .size(px(side))
    .flex_none()
    .rounded(corners)
    .object_fit(ObjectFit::Cover)
}

enum Shrunk {}

impl Asset for Shrunk {
    /// The file, and how many pixels a side is on the screen.
    type Source = (PathBuf, u32);
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    // An `async fn` would hold on to the app.
    #[allow(clippy::manual_async_fn)]
    fn load(
        (path, side): Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let picture = wallpaper::open_image(&path).map_err(|err| {
                eprintln!("enki: cover {}: {err}", path.display());
                ImageCacheError::Image(Arc::new(err))
            })?;
            let mut picture = shrink(&picture, side);
            // GPUI wants BGRA.
            for pixel in picture.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            Ok(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
        }
    }
}

/// The square in the middle of it, `side` pixels wide or as many as there are.
fn shrink(picture: &DynamicImage, side: u32) -> RgbaImage {
    let side = side.min(picture.width()).min(picture.height()).max(1);
    picture
        .resize_to_fill(side, side, FilterType::CatmullRom)
        .into_rgba8()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn every_pixel_of_a_cover_counts() {
        // Stripes thinner than the pixels they end up in.
        let stripes = RgbaImage::from_fn(640, 640, |x, _| {
            if x % 2 == 0 { Rgba([255; 4]) } else { Rgba([0, 0, 0, 255]) }
        });
        let small = shrink(&stripes.into(), 50);
        assert_eq!(small.dimensions(), (50, 50));
        assert!(small.pixels().all(|p| (110..=145).contains(&p.0[0]) && p.0[3] == 255));
    }

    #[test]
    fn covers_are_cut_to_a_square_and_never_enlarged() {
        // Red with blue sides, which are what goes.
        let wide = RgbaImage::from_fn(300, 100, |x, _| {
            if (100..200).contains(&x) { Rgba([200, 0, 0, 255]) } else { Rgba([0, 0, 200, 255]) }
        });
        let square = shrink(&wide.into(), 400);
        assert_eq!(square.dimensions(), (100, 100));
        assert!(square.pixels().all(|p| p.0 == [200, 0, 0, 255]));
    }
}
