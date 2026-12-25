//! Design tokens. Every color in the UI comes from here so light/dark, accent
//! and wallpaper tinting stay consistent.

use gpui::{px, rgb, App, BoxShadow, Font, FontFeatures, FontWeight, Global, Hsla, Rgba};
use std::sync::Arc;

use crate::{
    scene::{on_screen, Look},
    settings::{ColorScheme, Glass, Settings},
};

/// What's current or on is lit from inside, like the tile in the bar of pages. The
/// light has the color of the water, so it changes with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lit {
    /// In the middle of a tile, and what's left of it at the edges.
    pub core: Hsla,
    pub edge: Hsla,
    /// The part of a symbol that lights up.
    pub mark: Hsla,
}

impl Lit {
    fn new(accent: Hsla, is_dark: bool) -> Self {
        let look = Look::new(accent, is_dark, gpui::black(), 0.);
        let water: [f32; 3] = std::array::from_fn(|ix| (look.mid[ix] + look.shallow[ix]) / 2.);
        // The same as in glass.wgsl: light in the dark, a tint under dark symbols.
        let most = water.iter().copied().fold(1e-3, f32::max);
        let at = |fill: f32| {
            on_screen(if is_dark {
                water.map(|c| c * fill)
            } else {
                water.map(|c| 1. + (c / most - 1.) * fill * 1.3)
            })
        };
        Self {
            core: at(0.52),
            edge: with_alpha(at(0.26), if is_dark { 0.9 } else { 0.8 }),
            mark: on_screen(look.mark),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub is_dark: bool,
    pub reduce_motion: bool,
    /// The water scene is behind everything and draws the clock.
    pub scene: bool,
    /// Where the scene doesn't draw glass, it's real macOS Liquid Glass views under
    /// GPUI's content.
    pub native_glass: bool,
    /// Native macOS view draws the backdrop (Liquid Glass or native video player).
    pub native_backdrop: bool,
    /// Glass surfaces are drawn: translucent fill plus a lit rim.
    pub drawn_glass: bool,

    pub window_bg: Hsla,
    /// Cards that aren't glass.
    pub card: Hsla,
    pub surface_hover: Hsla,
    pub control: Hsla,
    /// Menus: always opaque, whatever is behind them.
    pub popover: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,

    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,

    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub lit: Lit,
    /// It's a break: the water, and what's lit like it, are of another color.
    pub resting: bool,
    /// Breaks use a calmer color than focus.
    pub rest: Hsla,
    pub danger: Hsla,

    /// Primary round button (white in dark mode, near-black in light mode).
    pub primary_button: Hsla,
    /// Its lower edge, away from the light.
    pub primary_button_foot: Hsla,
    pub primary_button_fg: Hsla,

    pub ring_track: Hsla,
    pub scrim: Hsla,

    /// Drawn glass: what it's filled with, the shine across it and its rim, away
    /// from the light and where that catches it.
    pub glass_fill: Hsla,
    pub glass_sheen: Hsla,
    pub glass_rim: Hsla,
    pub glass_highlight: Hsla,
    /// Darkens native glass in dark mode so text on it stays readable.
    pub glass_tint: Option<Hsla>,
}

impl Global for Theme {}

pub const UI_FONT: &str = ".SystemUIFont";
/// The clock's own typeface, for headings and large numbers.
pub const DISPLAY_FONT: &str = "Rounded Mplus 1c";

/// Everything made of glass is as square as the bar of pages: corners take about a
/// third of what they're on. Nested ones run alongside each other. Round is for
/// what's made of water.
pub mod radius {
    use gpui::{px, Pixels};
    /// Buttons and other things about 34 pixels tall.
    pub const TILE: Pixels = px(11.);
    pub const CARD: Pixels = px(18.);

    /// For something this tall.
    pub fn of(side: f32) -> Pixels {
        px((side * 0.32).round())
    }
}

impl Theme {
    pub fn get(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    pub fn build(
        settings: &Settings,
        system_dark: bool,
        wallpaper_tint: Option<Rgba>,
        has_native_video: bool,
        scene: bool,
        resting: bool,
    ) -> Self {
        let is_dark = match settings.color_scheme {
            ColorScheme::System => system_dark,
            ColorScheme::Light => false,
            ColorScheme::Dark => true,
        };
        let native_glass = settings.glass == Glass::Liquid && crate::native::glass_supported();
        let native_backdrop =
            native_glass || has_native_video || (scene && crate::scene::has_own_layer());
        let drawn_glass = settings.glass == Glass::Liquid && !native_glass;
        // Drawn glass only reads as glass over an image; on a flat color it's just a panel.
        let translucent = native_glass
            || (settings.glass != Glass::Solid && (wallpaper_tint.is_some() || scene));
        // Over water or an image, secondary text and lines are see-through too, so
        // they keep the same contrast wherever they land.
        let over_image = translucent || scene;
        let ink = |alpha: f32| with_alpha(rgb(if is_dark { 0xffffff } else { 0x0b1016 }).into(), alpha);

        let accent_rgb = match (settings.match_wallpaper, wallpaper_tint) {
            (true, Some(tint)) => accent_from_wallpaper(tint, is_dark),
            _ => rgb(settings.accent.rgb()),
        };
        // Surfaces pick up a whisper of the wallpaper, like Zeron's "subtle surface tints".
        let tint = (settings.match_wallpaper)
            .then_some(wallpaper_tint)
            .flatten()
            .unwrap_or(accent_rgb);
        let tint_amount = if settings.match_wallpaper && wallpaper_tint.is_some() {
            if is_dark {
                0.06
            } else {
                0.035
            }
        } else if is_dark {
            0.025
        } else {
            0.0
        };
        let t = |hex: u32| -> Hsla { mix(rgb(hex), tint, tint_amount).into() };
        let panel = |hex: u32, alpha: f32| if translucent { ink(alpha) } else { t(hex) };
        let quiet = |hex: u32, alpha: f32| {
            if over_image {
                ink(alpha)
            } else {
                rgb(hex).into()
            }
        };

        let accent: Hsla = accent_rgb.into();
        let rest: Hsla = rgb(if is_dark { 0x6fd3a0 } else { 0x2fa86c }).into();
        let lit = Lit::new(if resting { rest } else { accent }, is_dark);

        if is_dark {
            Theme {
                is_dark,
                reduce_motion: settings.reduce_motion,
                scene,
                native_glass,
                native_backdrop,
                drawn_glass,
                window_bg: t(0x14181d),
                card: with_alpha(t(0x1c2126), if translucent { 0.62 } else { 1.0 }),
                surface_hover: panel(0x23282e, 0.07),
                control: panel(0x242a30, 0.09),
                popover: t(0x242a30),
                border: panel(0x272c32, 0.09),
                border_strong: panel(0x353b42, 0.22),
                text: rgb(if over_image { 0xf4f6f8 } else { 0xe9ecef }).into(),
                text_muted: quiet(0xa0a7af, 0.76),
                text_faint: quiet(0x6c737b, 0.58),
                accent,
                accent_soft: with_alpha(accent, 0.16),
                lit,
                resting,
                rest,
                danger: rgb(0xf0625d).into(),
                primary_button: rgb(0xfafbfc).into(),
                primary_button_foot: rgb(0xd3dce6).into(),
                primary_button_fg: rgb(0x14181d).into(),
                ring_track: with_alpha(rgb(0xffffff).into(), 0.08),
                scrim: rgb(0x0b0e11).into(),
                glass_fill: if translucent {
                    with_alpha(rgb(0x050a12).into(), 0.34)
                } else {
                    t(0x1c2126)
                },
                glass_sheen: with_alpha(rgb(0xffffff).into(), 0.05),
                glass_rim: with_alpha(rgb(0xffffff).into(), 0.07),
                glass_highlight: with_alpha(rgb(0xffffff).into(), 0.55),
                glass_tint: Some(with_alpha(rgb(0x0b0e11).into(), 0.3)),
            }
        } else {
            Theme {
                is_dark,
                reduce_motion: settings.reduce_motion,
                scene,
                native_glass,
                native_backdrop,
                drawn_glass,
                window_bg: t(0xffffff),
                card: if translucent {
                    with_alpha(rgb(0xffffff).into(), 0.5)
                } else {
                    t(0xf6f7f9)
                },
                surface_hover: panel(0xeef0f3, 0.05),
                control: if translucent {
                    with_alpha(rgb(0xffffff).into(), 0.6)
                } else {
                    t(0xffffff)
                },
                popover: t(0xffffff),
                border: panel(0xe3e6ea, 0.09),
                border_strong: panel(0xd2d7dd, 0.2),
                text: rgb(0x15181c).into(),
                text_muted: quiet(0x5f6670, 0.7),
                text_faint: quiet(0x99a0a8, 0.55),
                accent,
                accent_soft: with_alpha(accent, 0.14),
                lit,
                resting,
                rest,
                danger: rgb(0xd9443f).into(),
                primary_button: rgb(0x272c33).into(),
                primary_button_foot: rgb(0x0f1215).into(),
                primary_button_fg: rgb(0xffffff).into(),
                ring_track: with_alpha(rgb(0x000000).into(), 0.07),
                scrim: rgb(0xffffff).into(),
                glass_fill: with_alpha(t(0xffffff), if translucent { 0.5 } else { 1.0 }),
                glass_sheen: with_alpha(rgb(0xffffff).into(), 0.35),
                glass_rim: with_alpha(rgb(0xffffff).into(), 0.4),
                glass_highlight: with_alpha(rgb(0xffffff).into(), 1.0),
                glass_tint: None,
            }
        }
    }

    /// The same theme around a color taken from an image.
    pub fn around(&self, tint: Rgba) -> Self {
        let accent: Hsla = accent_from_wallpaper(tint, self.is_dark).into();
        Self {
            accent,
            accent_soft: with_alpha(accent, self.accent_soft.a),
            lit: Lit::new(accent, self.is_dark),
            ..self.clone()
        }
    }

    /// Liquid style: cards and controls made of glass.
    pub fn liquid(&self) -> bool {
        self.native_glass || self.drawn_glass
    }

    /// Panes of glass are part of the scene, which bends what's behind them.
    pub fn bends_glass(&self) -> bool {
        self.scene && self.liquid()
    }

    /// Quieter than the rest of the text, but still easy to read with the light in
    /// the water passing right behind it.
    pub fn text_wet(&self) -> Hsla {
        with_alpha(self.text, 0.86)
    }

    pub fn popover_shadow(&self) -> Vec<BoxShadow> {
        let alpha = if self.is_dark { 0.5 } else { 0.14 };
        vec![
            BoxShadow {
                color: with_alpha(rgb(0x000000).into(), alpha),
                offset: gpui::point(px(0.), px(12.)),
                blur_radius: px(32.),
                spread_radius: px(-4.),
            },
            BoxShadow {
                color: with_alpha(rgb(0x000000).into(), alpha * 0.4),
                offset: gpui::point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
            },
        ]
    }

    /// The color the timer ring uses for a phase.
    pub fn phase_color(&self, is_break: bool) -> Hsla {
        if is_break {
            self.rest
        } else {
            self.accent
        }
    }
}

/// Large timer digits: light weight with tabular figures so they don't jitter.
pub fn clock_font(weight: FontWeight) -> Font {
    Font {
        family: UI_FONT.into(),
        features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
        fallbacks: None,
        weight,
        style: Default::default(),
    }
}

pub fn tabular_font() -> Font {
    clock_font(FontWeight::MEDIUM)
}

/// Headings and big numbers.
pub fn display_font() -> Font {
    Font {
        family: DISPLAY_FONT.into(),
        ..clock_font(FontWeight::MEDIUM)
    }
}

pub fn with_alpha(mut color: Hsla, alpha: f32) -> Hsla {
    color.a = alpha;
    color
}

pub fn mix(a: Rgba, b: Rgba, amount: f32) -> Rgba {
    let t = amount.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Blends two `Hsla` colors in RGBA space so transitions never sweep through unrelated hues.
pub fn mix_hsla(a: Hsla, b: Hsla, amount: f32) -> Hsla {
    let t = amount.clamp(0.0, 1.0);
    let mut ra = a.to_rgb();
    let mut rb = b.to_rgb();
    ra.a = a.a;
    rb.a = b.a;
    let mixed = mix(ra, rb, t);
    let mut out: Hsla = mixed.into();
    out.a = mixed.a;
    out
}

/// Wallpaper colors are often muddy; push them into a usable accent range.
fn accent_from_wallpaper(tint: Rgba, is_dark: bool) -> Rgba {
    let mut c: Hsla = tint.into();
    if c.s < 0.12 {
        // Practically gray: fall back to a neutral blue-gray accent.
        c.h = 0.58;
        c.s = 0.25;
    } else {
        c.s = c.s.clamp(0.45, 0.8);
    }
    c.l = if is_dark {
        c.l.clamp(0.58, 0.68)
    } else {
        c.l.clamp(0.45, 0.55)
    };
    c.a = 1.0;
    c.to_rgb()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{color::srgb_to_linear, settings::Accent};

    /// WCAG contrast ratio.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |c: Hsla| {
            let c = c.to_rgb();
            let [r, g, b] = [c.r, c.g, c.b].map(srgb_to_linear);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `over` on top of `under`, which is opaque.
    fn laid(over: Hsla, under: Hsla) -> Hsla {
        mix(under.to_rgb(), with_alpha(over, 1.).to_rgb(), over.a).into()
    }

    #[test]
    fn what_is_lit_reads_on_its_tile() {
        for accent in Accent::ALL {
            for (is_dark, page, ink) in [(true, 0x14181d, 0xe9ecef), (false, 0xf6f7f9, 0x15181c)] {
                let lit = Lit::new(rgb(accent.rgb()).into(), is_dark);
                let page: Hsla = rgb(page).into();
                for tile in [laid(lit.core, page), laid(lit.edge, page)] {
                    let mark = contrast(lit.mark, tile);
                    assert!(mark >= 3.0, "{accent:?}, dark {is_dark}: mark {mark:.1}");
                    let text = contrast(rgb(ink).into(), tile);
                    assert!(text >= 4.5, "{accent:?}, dark {is_dark}: text {text:.1}");
                }
            }
        }
    }
}
