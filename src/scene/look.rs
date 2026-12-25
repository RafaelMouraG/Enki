//! Colors of the scene, derived from one accent. All values are linear light.

use gpui::{Hsla, Rgba};

use crate::color::{as_on_screen, from_linear, Oklch};

type Linear = [f32; 3];
/// Fifteen colors, the theme and the dimming.
const PARTS: usize = 15 * 3 + 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// 1 in light mode; in between while switching.
    pub light: f32,
    /// The wall above the water, top to bottom.
    pub air_top: Linear,
    pub air_low: Linear,
    /// The water, from just under the surface to the bottom.
    pub shallow: Linear,
    pub mid: Linear,
    pub deep: Linear,
    /// Tint of the light that comes through the surface.
    pub glow: Linear,
    /// The digits, dry and under water.
    pub ink: Linear,
    pub ink_wet: Linear,
    /// The symbol of the current page, on glass.
    pub mark: Linear,
    /// What the song in the player is made of.
    pub song: Liquid,
    /// Drawn over a background image, `dim` strong.
    pub scrim: Linear,
    pub dim: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self::new(gpui::rgb(0x5b9cf0).into(), true, gpui::rgb(0x0b0e11).into(), 0.0)
    }
}

impl Look {
    pub fn new(accent: Hsla, dark: bool, scrim: Hsla, dim: f32) -> Self {
        let accent = Oklch::from(accent);
        let chroma = accent.c.min(0.17);
        let (lit, body, shaded) = hue_turns(accent.h);
        let tone = |l: f32, c: f32, turn: f32| {
            Oklch::new(l, chroma * c, accent.h).turn(turn).linear()
        };
        let scrim = Oklch::from(scrim).linear();
        let song = liquid([accent; 2], dark);
        if dark {
            Self {
                light: 0.0,
                air_top: tone(0.150, 0.13, shaded),
                air_low: tone(0.225, 0.24, shaded * 0.6),
                shallow: tone(0.705, 0.82, lit),
                mid: tone(0.465, 0.84, body),
                deep: tone(0.205, 0.52, shaded),
                glow: tone(0.96, 0.30, lit),
                ink: tone(0.975, 0.05, 0.0),
                ink_wet: tone(0.93, 0.26, lit * 0.5),
                mark: tone(0.875, 0.60, lit),
                song,
                scrim,
                dim,
            }
        } else {
            Self {
                light: 1.0,
                air_top: tone(0.965, 0.05, 0.0),
                air_low: tone(0.925, 0.17, lit * 0.5),
                shallow: tone(0.895, 0.48, lit),
                mid: tone(0.80, 0.64, body),
                deep: tone(0.66, 0.74, shaded * 0.4),
                glow: tone(0.995, 0.04, lit),
                ink: tone(0.27, 0.22, shaded * 0.4),
                ink_wet: tone(0.30, 0.42, 0.0),
                mark: tone(0.54, 1.0, body),
                song,
                scrim,
                dim,
            }
        }
    }

    /// With a song that has these colors on its cover.
    pub fn playing(self, cover: Option<[Rgba; 2]>) -> Self {
        let colors = cover.map(|colors| colors.map(Oklch::from));
        let song = colors.map_or(self.song, |colors| liquid(colors, self.light < 0.5));
        Self { song, ..self }
    }

    fn parts(&self) -> [f32; PARTS] {
        let mut out = [0.0; PARTS];
        let Liquid {
            lit,
            shallow,
            mid,
            deep,
            veins,
        } = self.song;
        let colors = [
            self.air_top,
            self.air_low,
            self.shallow,
            self.mid,
            self.deep,
            self.glow,
            self.ink,
            self.ink_wet,
            self.scrim,
            self.mark,
            lit,
            shallow,
            mid,
            deep,
            veins,
        ];
        for (chunk, color) in out.chunks_mut(3).zip(colors) {
            chunk.copy_from_slice(&color);
        }
        out[PARTS - 2] = self.light;
        out[PARTS - 1] = self.dim;
        out
    }

    fn from_parts(p: [f32; PARTS]) -> Self {
        let color = |ix: usize| [p[ix * 3], p[ix * 3 + 1], p[ix * 3 + 2]];
        Self {
            air_top: color(0),
            air_low: color(1),
            shallow: color(2),
            mid: color(3),
            deep: color(4),
            glow: color(5),
            ink: color(6),
            ink_wet: color(7),
            scrim: color(8),
            mark: color(9),
            song: Liquid {
                lit: color(10),
                shallow: color(11),
                mid: color(12),
                deep: color(13),
                veins: color(14),
            },
            light: p[PARTS - 2],
            dim: p[PARTS - 1],
        }
    }

    /// Moves a fraction of the way to `target`.
    pub fn approach(&mut self, target: &Look, amount: f32) {
        let (mut from, to) = (self.parts(), target.parts());
        for (a, b) in from.iter_mut().zip(to) {
            *a += (b - *a) * amount;
        }
        *self = Self::from_parts(from);
    }

    pub fn close_to(&self, other: &Look) -> bool {
        self.parts()
            .iter()
            .zip(other.parts())
            .all(|(a, b)| (a - b).abs() < 0.002)
    }
}

/// A song as something to pour. It's like the water, on its side: light comes in at its
/// front and fades on the way in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Liquid {
    /// The line at its front.
    pub lit: Linear,
    pub shallow: Linear,
    pub mid: Linear,
    pub deep: Linear,
    /// Threads of another color in it.
    pub veins: Linear,
}

/// Made of the two main colors of a cover. There's text on it, so it's never bright in
/// the dark nor dark in the light.
pub fn liquid([main, other]: [Oklch; 2], dark: bool) -> Liquid {
    let tone = |from: Oklch, l: f32, c: f32, turn: f32| {
        // Dull covers get more of what color they have.
        let chroma = 0.17 * (from.c / 0.17).min(1.0).powf(0.7);
        Oklch::new(l, chroma * c, from.h).turn(turn).linear()
    };
    let (lit, body, shaded) = hue_turns(main.h);
    if dark {
        Liquid {
            lit: tone(main, 0.92, 0.55, lit),
            shallow: tone(main, 0.59, 1.0, lit * 0.5),
            mid: tone(main, 0.45, 0.95, body),
            deep: tone(main, 0.27, 0.70, shaded),
            veins: tone(other, 0.72, 1.0, 0.0),
        }
    } else {
        Liquid {
            lit: tone(main, 0.58, 1.0, body),
            shallow: tone(main, 0.81, 0.75, lit * 0.5),
            mid: tone(main, 0.86, 0.55, 0.0),
            deep: tone(main, 0.90, 0.40, 0.0),
            veins: tone(other, 0.94, 0.40, 0.0),
        }
    }
}

/// One of the scene's colors for GPUI, to look the same next to it.
pub fn on_screen(color: [f32; 3]) -> Hsla {
    from_linear(if super::has_own_layer() { as_on_screen(color) } else { color })
}

/// Water for the parts of the interface that GPUI draws: the line at the surface,
/// the top and the bottom. Stronger than the scene's, to stand out against it.
pub fn water_tones(accent: Hsla, dark: bool) -> [Hsla; 3] {
    let accent = Oklch::from(accent);
    let chroma = accent.c.min(0.17);
    let (lit, body, _) = hue_turns(accent.h);
    let tone = |l: f32, c: f32, turn: f32| {
        on_screen(Oklch::new(l, chroma * c, accent.h).turn(turn).linear())
    };
    if dark {
        [tone(0.95, 0.30, lit), tone(0.82, 0.78, lit * 0.7), tone(0.63, 1.0, body)]
    } else {
        [tone(0.93, 0.35, lit), tone(0.71, 0.86, lit * 0.7), tone(0.55, 1.0, body)]
    }
}

/// How far the hue turns for lit, average and deep water, in degrees. Lit
/// water leans to the nearest bright hue (yellow, cyan, pink) and deep water to
/// the nearest dark one, the way painters shade: blue goes from azure to
/// ultramarine, yellow from gold to amber instead of olive.
fn hue_turns(hue: f32) -> (f32, f32, f32) {
    const TURNS: [[f32; 4]; 13] = [
        [0.0, 20.0, -2.0, -18.0],
        [30.0, 24.0, 0.0, -12.0],
        [60.0, 20.0, -4.0, -26.0],
        [90.0, -2.0, -20.0, -40.0],
        [120.0, 8.0, 6.0, 26.0],
        [150.0, 22.0, 8.0, 28.0],
        [200.0, -10.0, 6.0, 34.0],
        [240.0, -26.0, -6.0, 16.0],
        [264.0, -30.0, -9.0, 6.0],
        [290.0, 24.0, 2.0, -16.0],
        [320.0, 22.0, 2.0, -26.0],
        [350.0, 26.0, 0.0, -34.0],
        [360.0, 20.0, -2.0, -18.0],
    ];
    let hue = hue.rem_euclid(360.0);
    let next = TURNS.iter().position(|row| row[0] > hue).unwrap_or(12);
    let (a, b) = (TURNS[next - 1], TURNS[next]);
    let t = (hue - a[0]) / (b[0] - a[0]);
    let at = |ix: usize| a[ix] + (b[ix] - a[ix]) * t;
    (at(1), at(2), at(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::rgb;

    fn luminance([r, g, b]: Linear) -> f32 {
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    #[test]
    fn digits_stay_readable_on_every_accent() {
        let contrast = |a: Linear, b: Linear| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for accent in crate::settings::Accent::ALL {
            for dark in [true, false] {
                let look = Look::new(rgb(accent.rgb()).into(), dark, rgb(0).into(), 0.5);
                assert!(contrast(look.ink, look.air_top) > 9.0, "{accent:?} {dark}");
                assert!(contrast(look.ink, look.air_low) > 9.0, "{accent:?} {dark}");
                assert!(contrast(look.ink_wet, look.mid) > 3.4, "{accent:?} {dark}");
            }
        }
    }

    #[test]
    fn text_stays_readable_on_any_song() {
        for hex in [0xffffff, 0x000000, 0xf2e205, 0x00ff66, 0x1020ff, 0xff2010, 0x808080] {
            let cover = Some([rgb(hex); 2]);
            for dark in [true, false] {
                let look = Look::new(rgb(0x5b9cf0).into(), dark, rgb(0).into(), 0.0);
                let song = look.playing(cover).song;
                let contrast = |behind: Linear| {
                    let (ink, behind) = (luminance(look.ink), luminance(behind));
                    (ink.max(behind) + 0.05) / (ink.min(behind) + 0.05)
                };
                for (behind, least) in [(song.shallow, 3.4), (song.mid, 5.0), (song.deep, 7.0)] {
                    let contrast = contrast(behind);
                    assert!(contrast > least, "{hex:06x} {dark}: {contrast}");
                }
                let stands_out = luminance(song.lit) > luminance(song.shallow);
                assert_eq!(stands_out, dark, "{hex:06x}: the front");
            }
        }
    }

    #[test]
    fn approach_reaches_the_target() {
        let mut look = Look::new(rgb(0x5b9cf0).into(), true, rgb(0).into(), 0.2);
        let target = Look::new(rgb(0xf0954a).into(), false, rgb(0xffffff).into(), 0.6);
        assert!(!look.close_to(&target));
        for _ in 0..200 {
            look.approach(&target, 0.1);
        }
        assert!(look.close_to(&target));
    }
}
