//! Distance fields for the clock's digits, computed from the font outlines at
//! startup. Each texel holds the distance to the glyph's edge (in ems, negative
//! inside), which is what lets the shader melt one digit into the next.

use half::f16;
use ttf_parser::{Face, OutlineBuilder};

/// Texels per em. The digits are smooth and rounded, so this is plenty even
/// when they are drawn several times larger.
const RESOLUTION: f32 = 150.0;
/// The cell covers this part of the em square: left, bottom, width, height.
pub const CELL: [f32; 4] = [-0.16, -0.18, 0.94, 1.10];
pub const CELL_WIDTH: u32 = (CELL[2] * RESOLUTION) as u32;
pub const CELL_HEIGHT: u32 = (CELL[3] * RESOLUTION) as u32;

pub const COLON: u32 = 10;
pub const GLYPHS: u32 = 11;
/// Light and medium, blended by the shader into any weight in between.
pub const WEIGHTS: u32 = 2;
/// Height of the digits, in ems.
pub const CAP_HEIGHT: f32 = 0.73;
pub const DIGIT_ADVANCE: f32 = 0.62;
/// Narrower than the font's own, whose colon is spaced for running text.
pub const COLON_ADVANCE: f32 = 0.33;

const LIGHT: &[u8] = include_bytes!("../../assets/fonts/MPLUSRounded1c-Light-digits.ttf");
pub const MEDIUM: &[u8] = include_bytes!("../../assets/fonts/MPLUSRounded1c-Medium-latin.ttf");

#[derive(Default)]
struct Outline {
    segments: Vec<[(f32, f32); 2]>,
    start: (f32, f32),
    at: (f32, f32),
    scale: f32,
}

impl Outline {
    fn line(&mut self, to: (f32, f32)) {
        if to != self.at {
            self.segments.push([self.at, to]);
        }
        self.at = to;
    }

    fn scaled(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale, y * self.scale)
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.scaled(x, y);
        self.at = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.scaled(x, y);
        self.line(to);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.at, self.scaled(x1, y1), self.scaled(x, y));
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            let u = 1.0 - t;
            let mix = |a: f32, b: f32, c: f32| u * u * a + 2.0 * u * t * b + t * t * c;
            self.line((mix(a.0, b.0, c.0), mix(a.1, b.1, c.1)));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b) = (self.at, self.scaled(x1, y1));
        let (c, d) = (self.scaled(x2, y2), self.scaled(x, y));
        for step in 1..=14 {
            let t = step as f32 / 14.0;
            let u = 1.0 - t;
            let mix = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            self.line((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)));
        }
    }

    fn close(&mut self) {
        self.line(self.start);
    }
}

impl Outline {
    /// Distance to the nearest edge, negative inside (non-zero winding).
    fn distance(&self, x: f32, y: f32) -> f32 {
        let mut nearest = f32::MAX;
        let mut winding = 0;
        for [(ax, ay), (bx, by)] in &self.segments {
            let (ex, ey) = (bx - ax, by - ay);
            let (px, py) = (x - ax, y - ay);
            let t = ((px * ex + py * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
            let (dx, dy) = (px - ex * t, py - ey * t);
            nearest = nearest.min(dx * dx + dy * dy);
            let side = ex * py - ey * px;
            if *ay <= y && *by > y && side > 0.0 {
                winding += 1;
            } else if *ay > y && *by <= y && side < 0.0 {
                winding -= 1;
            }
        }
        let distance = nearest.sqrt();
        if winding != 0 {
            -distance
        } else {
            distance
        }
    }
}

fn outline(face: &Face, ch: char) -> Outline {
    let mut outline = Outline {
        scale: 1.0 / f32::from(face.units_per_em()),
        ..Outline::default()
    };
    if let Some(id) = face.glyph_index(ch) {
        face.outline_glyph(id, &mut outline);
    }
    outline
}

fn cell(outline: &Outline) -> Vec<f16> {
    let mut texels = Vec::with_capacity((CELL_WIDTH * CELL_HEIGHT) as usize);
    for row in 0..CELL_HEIGHT {
        // Textures start at the top, fonts at the bottom.
        let y = CELL[1] + CELL[3] * (1.0 - (row as f32 + 0.5) / CELL_HEIGHT as f32);
        for column in 0..CELL_WIDTH {
            let x = CELL[0] + CELL[2] * (column as f32 + 0.5) / CELL_WIDTH as f32;
            texels.push(f16::from_f32(outline.distance(x, y)));
        }
    }
    texels
}

/// All cells, one texture layer each: the light weight's `0..=9` and `:`, then
/// the medium weight's.
pub fn distance_fields() -> Vec<f16> {
    let outlines: Vec<Outline> = [LIGHT, MEDIUM]
        .into_iter()
        .flat_map(|font| {
            let face = Face::parse(font, 0).expect("embedded clock font is valid");
            "0123456789:"
                .chars()
                .map(|ch| outline(&face, ch))
                .collect::<Vec<_>>()
        })
        .collect();
    std::thread::scope(|scope| {
        let cells: Vec<_> = outlines
            .iter()
            .map(|outline| scope.spawn(move || cell(outline)))
            .collect();
        cells
            .into_iter()
            .flat_map(|job| job.join().unwrap_or_default())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digit(font: &[u8], ch: char) -> Outline {
        outline(&Face::parse(font, 0).unwrap(), ch)
    }

    #[test]
    fn zero_is_a_ring() {
        let zero = digit(MEDIUM, '0');
        let (cx, cy) = (DIGIT_ADVANCE / 2.0, CAP_HEIGHT / 2.0);
        assert!(zero.distance(cx, cy) > 0.05, "the counter is outside");
        assert!(zero.distance(0.095, cy) < 0.0, "the stem is inside");
        assert!(zero.distance(-0.1, cy) > 0.1);
    }

    #[test]
    fn medium_is_heavier_than_light() {
        for ch in "0123456789".chars() {
            let thickest = |font| {
                let glyph = digit(font, ch);
                let mut deepest = 0.0f32;
                for row in 0..60 {
                    for column in 0..60 {
                        let (x, y) = (column as f32 / 60.0, row as f32 / 60.0);
                        deepest = deepest.min(glyph.distance(x, y));
                    }
                }
                -deepest
            };
            assert!(thickest(MEDIUM) > thickest(LIGHT), "{ch}");
        }
    }

    #[test]
    fn fields_fill_every_layer() {
        let fields = distance_fields();
        let layer = (CELL_WIDTH * CELL_HEIGHT) as usize;
        assert_eq!(fields.len(), layer * (GLYPHS * WEIGHTS) as usize);
        for cell in fields.chunks(layer) {
            assert!(cell.iter().any(|d| d.to_f32() < 0.0), "empty glyph");
            assert!(cell.iter().all(|d| d.is_finite()));
        }
    }
}
