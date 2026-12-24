//! The waterline as a row of coupled springs (the 1D wave equation). Splashes,
//! the pointer and moving the window push it; it settles by itself.

/// Waves travel this fast, in logical pixels per second.
const SPEED: f32 = 430.0;
/// Pulls the surface back to flat.
const TENSION: f32 = 3.2;
/// Smooths out the shortest ripples first, like real water.
const VISCOSITY: f32 = 260.0;

pub struct WaveField {
    height: Vec<f32>,
    velocity: Vec<f32>,
    scratch: Vec<f32>,
    width: f32,
}

impl WaveField {
    pub fn new(columns: usize, width: f32) -> Self {
        Self {
            height: vec![0.0; columns],
            velocity: vec![0.0; columns],
            scratch: vec![0.0; columns],
            width: width.max(1.0),
        }
    }

    pub fn heights(&self) -> &[f32] {
        &self.height
    }

    pub fn velocities(&self) -> &[f32] {
        &self.velocity
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width.max(1.0);
    }

    fn spacing(&self) -> f32 {
        self.width / self.height.len() as f32
    }

    /// Pushes the surface around `x`; positive `strength` (px/s) lifts it.
    pub fn push(&mut self, x: f32, radius: f32, strength: f32) {
        let dx = self.spacing();
        for (ix, v) in self.velocity.iter_mut().enumerate() {
            let d = ((ix as f32 + 0.5) * dx - x) / radius;
            if d.abs() < 3.0 {
                *v += strength * (-d * d).exp();
            }
        }
    }

    /// Something hits the surface: a dent with a raised rim, so the volume of
    /// water stays the same and rings run both ways.
    pub fn splash(&mut self, x: f32, radius: f32, strength: f32) {
        let dx = self.spacing();
        for (ix, v) in self.velocity.iter_mut().enumerate() {
            let d = ((ix as f32 + 0.5) * dx - x) / radius;
            if d.abs() < 4.0 {
                *v -= strength * (1.0 - 2.0 * d * d) * (-d * d).exp();
            }
        }
    }

    /// Water piles up on the far side when the tank is shoved sideways.
    pub fn tilt(&mut self, acceleration: f32) {
        let n = self.velocity.len() as f32;
        for (ix, v) in self.velocity.iter_mut().enumerate() {
            let side = (ix as f32 + 0.5) / n * 2.0 - 1.0;
            *v -= acceleration * side;
        }
    }

    /// `drag` is how quickly motion dies out, per second.
    pub fn step(&mut self, dt: f32, drag: f32) {
        let dx = self.spacing();
        // Keep the explicit integration stable (Courant condition).
        let limit = (0.45 * dx / SPEED).min(0.22 * dx * dx / VISCOSITY);
        let steps = (dt / limit).ceil().clamp(1.0, 64.0);
        let h = (dt / steps).min(limit);
        let n = self.height.len();
        let c2 = (SPEED / dx).powi(2);
        let nu = VISCOSITY / (dx * dx);
        for _ in 0..steps as usize {
            for ix in 0..n {
                let left = ix.saturating_sub(1);
                let right = (ix + 1).min(n - 1);
                let curve = self.height[left] + self.height[right] - 2.0 * self.height[ix];
                let shear = self.velocity[left] + self.velocity[right] - 2.0 * self.velocity[ix];
                self.scratch[ix] = c2 * curve + nu * shear
                    - TENSION * self.height[ix]
                    - drag * self.velocity[ix];
            }
            for ix in 0..n {
                self.velocity[ix] += self.scratch[ix] * h;
                self.height[ix] = (self.height[ix] + self.velocity[ix] * h).clamp(-90.0, 90.0);
            }
        }
    }

    /// Largest movement anywhere, to know when the surface is at rest.
    pub fn energy(&self) -> f32 {
        let still = |v: &f32| v.abs();
        let tallest = self.height.iter().map(still).fold(0.0, f32::max);
        let fastest = self.velocity.iter().map(still).fold(0.0, f32::max);
        tallest.max(fastest * 0.05)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_splash_travels_out_and_settles() {
        let mut water = WaveField::new(512, 1080.0);
        water.splash(540.0, 14.0, 300.0);
        for _ in 0..30 {
            water.step(1.0 / 60.0, 0.9);
        }
        // Half a second later the ring reached ~215 px away on both sides.
        let at = |x: f32| water.heights()[(x / 1080.0 * 512.0) as usize].abs();
        let ring: f32 = (300..360).map(|x| at(x as f32)).fold(0.0, f32::max);
        assert!(ring > 0.05, "ring {ring}");
        assert!(at(60.0) < 0.02, "nothing got that far yet");
        for _ in 0..60 * 20 {
            water.step(1.0 / 60.0, 0.9);
        }
        assert!(water.energy() < 0.05, "still moving: {}", water.energy());
    }

    #[test]
    fn stays_stable_with_long_frames_and_tiny_windows() {
        for width in [300.0, 1080.0, 3400.0] {
            let mut water = WaveField::new(512, width);
            water.splash(width / 3.0, 18.0, 900.0);
            water.tilt(400.0);
            for _ in 0..200 {
                water.step(0.05, 0.6);
                assert!(water.heights().iter().all(|h| h.is_finite()));
            }
            assert!(water.energy() < 90.0);
        }
    }

    #[test]
    fn splashes_do_not_add_water() {
        let mut water = WaveField::new(512, 1080.0);
        water.splash(540.0, 16.0, 400.0);
        water.step(1.0 / 60.0, 0.9);
        let sum: f32 = water.heights().iter().sum::<f32>() / 512.0;
        assert!(sum.abs() < 0.05, "mean level moved by {sum}");
    }
}
