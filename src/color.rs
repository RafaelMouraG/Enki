//! OKLCH helpers. The water, the glass tints and the accent ramps are all built
//! in this space: equal lightness steps look equal, and hues keep their
//! brightness when they change.

use gpui::{Hsla, Rgba};

/// Lightness `0..=1`, chroma `0..~0.37`, hue in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A scene color for GPUI.
pub fn from_linear(color: [f32; 3]) -> Hsla {
    let [r, g, b] = color.map(linear_to_srgb);
    Rgba { r, g, b, a: 1.0 }.into()
}

/// The scene's colors reach the screen as they are, and the screens of Macs show more
/// saturated ones than sRGB has. GPUI's are converted, so this is what looks the same
/// there. All linear.
pub fn as_on_screen([r, g, b]: [f32; 3]) -> [f32; 3] {
    // From Display P3 to sRGB. What's left out of it is as close as it gets.
    [
        1.2249 * r - 0.2249 * g,
        1.0421 * g - 0.0421 * r,
        1.0983 * b - 0.0196 * r - 0.0786 * g,
    ]
    .map(|c| c.max(0.))
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn linear_to_oklab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn oklab_to_linear([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

impl Oklch {
    pub const fn new(l: f32, c: f32, h: f32) -> Self {
        Self { l, c, h }
    }

    /// Linear-light sRGB. Colors outside the gamut lose chroma, not hue.
    pub fn linear(self) -> [f32; 3] {
        let rgb_at = |c: f32| {
            let (sin, cos) = self.h.to_radians().sin_cos();
            oklab_to_linear([self.l, c * cos, c * sin])
        };
        let fits = |rgb: [f32; 3]| rgb.iter().all(|v| (-0.0005..=1.0005).contains(v));
        let mut rgb = rgb_at(self.c);
        if !fits(rgb) {
            let (mut low, mut high) = (0.0, self.c);
            for _ in 0..14 {
                let mid = (low + high) / 2.0;
                if fits(rgb_at(mid)) {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            rgb = rgb_at(low);
        }
        rgb.map(|v| v.clamp(0.0, 1.0))
    }

    pub fn turn(self, degrees: f32) -> Self {
        Self {
            h: (self.h + degrees).rem_euclid(360.0),
            ..self
        }
    }
}

impl From<Rgba> for Oklch {
    fn from(color: Rgba) -> Self {
        let [l, a, b] = linear_to_oklab([color.r, color.g, color.b].map(srgb_to_linear));
        Self {
            l,
            c: a.hypot(b),
            h: b.atan2(a).to_degrees().rem_euclid(360.0),
        }
    }
}

impl From<Hsla> for Oklch {
    fn from(color: Hsla) -> Self {
        color.to_rgb().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::rgb;

    #[test]
    fn round_trips_through_oklch() {
        for hex in [0x5b9cf0, 0xf2c14e, 0x6fd38a, 0x14181d, 0xffffff, 0x000000] {
            let from: Rgba = rgb(hex);
            let back = from_linear(Oklch::from(from).linear()).to_rgb();
            for (a, b) in [(from.r, back.r), (from.g, back.g), (from.b, back.b)] {
                assert!((a - b).abs() < 0.004, "{hex:06x}: {from:?} vs {back:?}");
            }
        }
    }

    #[test]
    fn known_values() {
        let red = Oklch::from(rgb(0xff0000));
        assert!((red.l - 0.628).abs() < 0.002, "{red:?}");
        assert!((red.c - 0.2577).abs() < 0.002, "{red:?}");
        assert!((red.h - 29.23).abs() < 0.2, "{red:?}");
    }

    #[test]
    fn out_of_gamut_colors_keep_lightness_and_hue() {
        let vivid = Oklch::new(0.7, 0.37, 150.0);
        let shown = Oklch::from(from_linear(vivid.linear()));
        assert!((shown.l - 0.7).abs() < 0.01, "{shown:?}");
        assert!((shown.h - 150.0).abs() < 1.5, "{shown:?}");
        assert!(shown.c < vivid.c);
    }
}
