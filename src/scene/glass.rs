//! Panes of glass between the scene and the interface: they bend what's behind
//! them and catch the light at their edges. The interface says where they are and
//! puts text and symbols on top.

use bytemuck::{Pod, Zeroable};

/// More than ever show at once.
pub const MAX_PANES: usize = 48;

/// What a pane is for, which decides how it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// Something small to press, with a symbol on it: the clearest there is.
    Control,
    /// Has text on it.
    Panel,
    /// Has a lot of text on it and may be in front of anything.
    Menu,
}

/// A pane, as the shader sees it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Pane {
    /// Left, top, width and height, in logical pixels.
    rect: [f32; 4],
    /// A second shape that's one with the first. Without a width there's none.
    other: [f32; 4],
    /// Both radii, how far the shapes flow into each other, and opacity.
    form: [f32; 4],
    /// Width of the curved edge, how far it shifts, dispersion and unevenness.
    bend: [f32; 4],
    /// Brightest it gets, veil, magnification and frost.
    body: [f32; 4],
    /// Rim, shadow, and how far a thick slab shifts what's behind it.
    light: [f32; 4],
    /// The song in it: see [`Pour`]. Below 0 there's none.
    song: [f32; 4],
}

/// What's in the player's glass, measured from its left side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pour {
    /// Where the liquid is when the song starts.
    pub start: f32,
    /// Middle and radius of the record. Without a radius there's none.
    pub record: (f32, f32),
    /// Where the cover ends that lies on it.
    pub cover: f32,
}

impl Pane {
    /// `rect` is left, top, width and height.
    pub fn new(rect: [f32; 4], radius: f32, cut: Cut) -> Self {
        let least = rect[2].min(rect[3]) / 2.0;
        // The curve and what it does grow with the pane, up to a point.
        let edge = (least * 0.9).min(34.0);
        let (shift, uneven) = (30.0 * (least / 30.0).min(1.6), 26.0);
        let slab = [16.0, -12.0].map(|by: f32| by * (least / 24.0).min(1.0));
        let (brightest, veil, frost) = match cut {
            Cut::Control => (0.18, 0.08, 0.0),
            Cut::Panel => (0.13, 0.12, 0.0),
            Cut::Menu => (0.10, 0.22, 0.75),
        };
        Self {
            rect,
            other: [0.0; 4],
            form: [radius, 0.0, 0.0, 1.0],
            bend: [edge, shift, 0.2, uneven],
            body: [brightest, veil, 1.0, frost],
            light: [1.0, 0.3, slab[0], slab[1]],
            song: [-1.0, 0.0, 0.0, 0.0],
        }
    }

    /// With the song in it.
    pub fn holding(mut self, pour: Pour) -> Self {
        let (middle, radius) = pour.record;
        self.song = [pour.start.max(0.0), middle, radius, pour.cover];
        self
    }

    /// Makes it one with another shape; the two flow into each other over `join`.
    pub fn joined(mut self, other: [f32; 4], radius: f32, join: f32) -> Self {
        self.other = other;
        self.form[1] = radius;
        self.form[2] = join;
        self
    }

    pub fn faded(mut self, opacity: f32) -> Self {
        self.form[3] *= opacity.clamp(0.0, 1.0);
        self
    }

    /// Lit by the pointer, `by` 0..=1: a bit larger and brighter.
    pub fn lifted(mut self, by: f32) -> Self {
        let [left, top, width, height] = self.rect;
        let out = 1.5 * by;
        self.rect = [left - out, top - out, width + 2.0 * out, height + 2.0 * out];
        self.form[0] += out;
        self.body[0] += 0.07 * by;
        self.light[0] += 0.5 * by;
        self
    }

    pub fn shows(&self) -> bool {
        self.form[3] > 0.004 && self.rect[2] > 1.0 && self.rect[3] > 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curved_edge_fits_in_any_pane() {
        for (width, height) in [(20.0, 20.0), (300.0, 60.0), (56.0, 256.0), (700.0, 500.0)] {
            let pane = Pane::new([0.0, 0.0, width, height], 20.0, Cut::Panel);
            let edge = pane.bend[0];
            assert!(edge > 0.0 && edge < f32::min(width, height) / 2.0, "{width}×{height}: {edge}");
        }
    }

    #[test]
    fn faded_away_it_isnt_drawn() {
        let pane = Pane::new([10.0, 10.0, 40.0, 40.0], 20.0, Cut::Control);
        assert!(pane.shows() && pane.faded(0.5).shows());
        assert!(!pane.faded(0.0).shows());
        assert!(!Pane::new([10.0, 10.0, 0.5, 40.0], 20.0, Cut::Control).shows());
        // Swells around its middle under the pointer.
        let lifted = pane.lifted(1.0);
        assert_eq!(lifted.rect[0] + lifted.rect[2] / 2.0, 30.0);
        assert!(lifted.rect[2] > 40.0 && lifted.form[0] > 20.0);
    }
}
