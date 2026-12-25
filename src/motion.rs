//! Spring physics, solved exactly instead of stepped, so an animation looks the
//! same at 24 and at 120 frames per second and can be redirected mid-flight
//! without losing its speed.

/// `ENKI_DEBUG_SLOW=8` makes everything take eight times as long, to look at it up
/// close.
fn pace() -> f32 {
    if !cfg!(debug_assertions) {
        return 1.0;
    }
    static PACE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *PACE.get_or_init(|| {
        let slow = std::env::var("ENKI_DEBUG_SLOW").ok();
        1.0 / slow.and_then(|times| times.parse().ok()).unwrap_or(1.0_f32).max(1.0)
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    /// Oscillations per second if nothing slowed it down.
    frequency: f32,
    /// 1.0 settles as fast as possible without overshooting; lower bounces.
    damping: f32,
}

impl Spring {
    pub const fn new(value: f32, frequency: f32, damping: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            frequency,
            damping,
        }
    }

    pub fn jump(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn set_frequency(&mut self, frequency: f32) {
        self.frequency = frequency;
    }

    pub fn step(&mut self, dt: f32) -> f32 {
        if dt <= 0.0 {
            return self.value;
        }
        let dt = dt * pace();
        let omega = std::f32::consts::TAU * self.frequency;
        let zeta = self.damping;
        let x0 = self.value - self.target;
        let v0 = self.velocity;
        let (x, v) = if zeta < 0.999 {
            let damped = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega * dt).exp();
            let (sin, cos) = (damped * dt).sin_cos();
            let b = (v0 + zeta * omega * x0) / damped;
            let x = decay * (x0 * cos + b * sin);
            let v = decay * ((b * damped - zeta * omega * x0) * cos
                - (x0 * damped + zeta * omega * b) * sin);
            (x, v)
        } else {
            let decay = (-omega * dt).exp();
            let b = v0 + omega * x0;
            (
                decay * (x0 + b * dt),
                decay * (v0 - omega * b * dt),
            )
        };
        self.value = self.target + x;
        self.velocity = v;
        self.value
    }

    pub fn settled(&self, epsilon: f32) -> bool {
        (self.value - self.target).abs() < epsilon && self.velocity.abs() < epsilon * 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut spring: Spring, target: f32, seconds: f32, fps: f32) -> Spring {
        spring.target = target;
        for _ in 0..(seconds * fps).round() as usize {
            spring.step(1.0 / fps);
        }
        spring
    }

    #[test]
    fn same_path_at_any_frame_rate() {
        for damping in [0.4, 0.8, 1.0] {
            let slow = run(Spring::new(0.0, 2.0, damping), 1.0, 0.25, 24.0);
            let fast = run(Spring::new(0.0, 2.0, damping), 1.0, 0.25, 240.0);
            assert!(
                (slow.value - fast.value).abs() < 1e-3,
                "damping {damping}: {} vs {}",
                slow.value,
                fast.value
            );
        }
    }

    #[test]
    fn critical_damping_never_overshoots_and_settles() {
        let mut spring = Spring::new(0.0, 1.5, 1.0);
        spring.target = 1.0;
        for _ in 0..240 {
            assert!(spring.step(1.0 / 60.0) <= 1.0 + 1e-5);
        }
        assert!(spring.settled(1e-3));
    }

    #[test]
    fn redirecting_keeps_the_speed() {
        let mut spring = run(Spring::new(0.0, 2.0, 0.7), 1.0, 0.08, 120.0);
        let before = spring.velocity;
        assert!(before > 0.0);
        spring.target = -1.0;
        spring.step(1e-4);
        assert!((spring.velocity - before).abs() < before * 0.2);
    }
}
