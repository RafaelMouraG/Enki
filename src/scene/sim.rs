//! Everything in the scene that moves, computed on the CPU: the water level,
//! the waterline, drops and bubbles, the digits changing. Pure logic: the
//! caller supplies the time, the renderer only reads the results.

use std::time::{Duration, Instant};

use super::{
    beads::MAX_BEADS,
    glass::{Pane, MAX_PANES},
    glyphs::{CAP_HEIGHT, COLON, COLON_ADVANCE, DIGIT_ADVANCE},
    nav::Nav,
    song::Song,
    wave::WaveField,
    ClockState, Look, SceneEvent, SceneInput, Tank,
};
use crate::{motion::Spring, timer::format_clock};

/// Columns of the waterline.
pub const COLUMNS: usize = 512;
pub const SLOTS: usize = 8;
pub const MAX_PARTICLES: usize = 160;
/// Sine waves that make up the surface seen from above.
pub const OCTAVES: usize = 8;

const MORPH: f32 = 0.42;
const GRAVITY: f32 = 1500.0;
/// How fast the level finds a new height.
const LEVEL_HZ: f32 = 0.55;
/// Noise textures repeat after this many cells, so drifting ones can wrap.
pub const NOISE_PERIOD: f64 = 256.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Rises and pops at the surface.
    Bubble = 0,
    /// Falls and makes a ring on the surface.
    Drop = 1,
    /// Thrown up by something hitting the water.
    Spray = 2,
    /// Dust hanging in the water, visible where the light catches it.
    Mote = 3,
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub size: f32,
    pub age: f32,
    pub life: f32,
    pub seed: f32,
}

impl Particle {
    /// Fades in and out over its life.
    pub fn opacity(&self) -> f32 {
        let fade = if self.kind == Kind::Mote { 2.0 } else { 0.12 };
        let left = (self.life - self.age) / fade;
        (self.age / fade).min(left).clamp(0.0, 1.0)
    }
}

/// One character of the clock.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub from: u32,
    pub to: u32,
    /// 0 right after a change, 1 once settled.
    pub morph: f32,
    pub x: Spring,
    pub opacity: Spring,
    /// Lifts away from the baseline while appearing, in ems.
    pub rise: f32,
}

impl Slot {
    fn hidden() -> Self {
        Self {
            from: 0,
            to: 0,
            morph: 1.0,
            x: Spring::new(0.0, 2.6, 0.9),
            opacity: Spring::new(0.0, 2.2, 1.0),
            rise: 0.0,
        }
    }
}

/// One session of the day, on the floor of the tank.
#[derive(Clone, Copy, Debug)]
pub struct Bead {
    /// From the middle of the row, in steps between beads.
    pub place: Spring,
    /// How much of it is filled, 0..=1.
    pub level: Spring,
    pub opacity: Spring,
    /// 1 at rest; it swells when a session ends.
    pub size: Spring,
    /// Seconds until the drop that completes it arrives.
    pub drop_in: Option<f32>,
}

impl Bead {
    fn hidden() -> Self {
        Self {
            place: Spring::new(0.0, 1.8, 0.9),
            level: Spring::new(0.0, 1.5, 1.0),
            opacity: Spring::new(0.0, 1.6, 1.0),
            size: Spring::new(1.0, 2.4, 0.32),
            drop_in: None,
        }
    }

    fn settled(&self) -> bool {
        self.drop_in.is_none()
            && self.place.settled(0.004)
            && self.level.settled(0.01)
            && self.opacity.settled(0.004)
            && self.size.settled(0.004)
    }
}

/// Small deterministic generator; the scene doesn't need better.
#[derive(Clone, Debug)]
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }
}

pub struct Simulation {
    pub input: SceneInput,
    pub glass: Vec<Pane>,
    pub nav: Nav,
    pub song: Song,
    pub look: Look,
    pub level: Spring,
    pub waves: WaveField,
    pub particles: Vec<Particle>,
    pub slots: [Slot; SLOTS],
    pub beads: [Bead; MAX_BEADS],
    /// The row of beads: center x and y, step and radius.
    pub bead_row: [f32; 4],
    /// Sessions done when the beads were last looked at.
    beads_done: Option<u32>,
    /// Position and size of the clock: center x, center y, cap height.
    pub clock: [Spring; 3],
    pub clock_opacity: Spring,
    /// 1 when the water is frozen (paused).
    pub frost: Spring,
    /// 1 on pages where the scene is only a backdrop.
    pub calm: Spring,
    pub gauge_opacity: Spring,
    pub gauge_x: f32,
    /// 1 while the pointer holds or could grab the float.
    pub grab: Spring,
    /// Brightness of the pulse that marks the end of a phase.
    pub flash: f32,
    /// How fast the water moves, 0..=1; ice doesn't.
    flow: Spring,
    swell: Spring,
    /// Phases of the surface waves, wrapped so they never lose precision.
    pub phases: [f32; OCTAVES],
    phase_clock: [f64; OCTAVES],
    drift: f64,
    pub time: f64,
    pointer: Option<(f32, f32)>,
    pointer_speed: (f32, f32),
    pub pointer_presence: Spring,
    /// 0 right after the background changed, 1 once only the new one shows.
    pub wall_fade: Spring,
    /// How hard it rains, 0..=1, and how long it has.
    pub rain: Spring,
    pub rain_time: f32,
    since_drip: f32,
    since_rain: f32,
    since_bubble: f32,
    started: bool,
    dice: Dice,
}

/// Wavelength of the longest surface wave, in logical pixels.
pub const LONGEST_WAVE: f32 = 250.0;
/// Each octave is this much shorter than the one before.
pub const LACUNARITY: f32 = 1.36;

impl Simulation {
    pub fn new(input: SceneInput) -> Self {
        let level = input.tank().y_for(input.clock.minutes_of_water(input.now));
        let mut sim = Self {
            glass: Vec::new(),
            nav: Nav::default(),
            song: Song::default(),
            look: input.look,
            level: Spring::new(level, LEVEL_HZ, 0.82),
            waves: WaveField::new(COLUMNS, input.width),
            particles: Vec::with_capacity(MAX_PARTICLES),
            slots: [Slot::hidden(); SLOTS],
            beads: [Bead::hidden(); MAX_BEADS],
            bead_row: [0.0; 4],
            beads_done: None,
            clock: [0.0; 3].map(|v| Spring::new(v, 1.9, 0.92)),
            clock_opacity: Spring::new(0.0, 1.6, 1.0),
            frost: Spring::new(0.0, 0.42, 1.0),
            calm: Spring::new(input.calm, 1.1, 1.0),
            gauge_opacity: Spring::new(0.0, 1.6, 1.0),
            gauge_x: input.gauge.map_or(0.0, |g| g.x),
            grab: Spring::new(0.0, 3.2, 0.7),
            flash: 0.0,
            flow: Spring::new(1.0, 0.5, 1.0),
            swell: Spring::new(0.4, 0.35, 1.0),
            phases: [0.0; OCTAVES],
            phase_clock: [0.0, 1.7, 3.1, 0.4, 5.2, 2.2, 4.4, 0.9],
            drift: 0.0,
            time: 0.0,
            pointer: None,
            pointer_speed: (0.0, 0.0),
            pointer_presence: Spring::new(0.0, 2.0, 1.0),
            wall_fade: Spring::new(1.0, 0.95, 1.0),
            rain: Spring::new(0.0, 0.4, 1.0),
            rain_time: 0.0,
            since_drip: 0.0,
            since_rain: 0.0,
            since_bubble: 0.0,
            started: false,
            dice: Dice(0x9e37_79b9),
            input,
        };
        for _ in 0..26 {
            sim.spawn_mote(true);
        }
        sim
    }

    pub fn tank(&self) -> Tank {
        self.input.tank()
    }

    /// Offsets for drifting noise, `speed` in cells per second.
    pub fn drift(&self, speed: f64) -> f32 {
        (self.drift * speed).rem_euclid(NOISE_PERIOD) as f32
    }

    pub fn update(&mut self, input: SceneInput) {
        if (input.width - self.input.width).abs() > 0.5 {
            self.waves.set_width(input.width);
        }
        let (old, new) = (self.input.tank(), input.tank());
        if old != new {
            // A resized window holds the water it had, at the same mark.
            let fill = (old.bottom - self.level.value) / (old.bottom - old.top);
            self.level.value = new.bottom - (new.bottom - new.top) * fill;
        }
        self.input = input;
    }

    /// The panes in front of the scene from now on.
    pub fn set_glass(&mut self, panes: &[Pane]) {
        self.glass.clear();
        self.glass.extend(panes.iter().take(MAX_PANES));
    }

    /// Whether the interface has moved something in front of the water.
    pub fn moves_front(&self, input: &SceneInput, panes: &[Pane]) -> bool {
        self.glass != panes[..panes.len().min(MAX_PANES)]
            || self.input.nav != input.nav
            || self.input.song != input.song
    }

    /// Whether it says anything new about the rest.
    pub fn moves_water(&self, input: &SceneInput) -> bool {
        let same = SceneInput {
            now: input.now,
            nav: input.nav,
            song: input.song,
            ..self.input
        };
        same != *input
    }

    pub fn event(&mut self, event: SceneEvent) {
        match event {
            SceneEvent::Pointer { x, y } => {
                if let Some((px, py)) = self.pointer {
                    self.stir((px, py), (x, y));
                    self.pointer_speed = (x - px, y - py);
                }
                self.pointer = Some((x, y));
            }
            SceneEvent::PointerLeft => self.pointer = None,
            SceneEvent::Press { x, y } => {
                if self.still() {
                    return;
                }
                let waterline = self.waterline(x);
                if y < waterline {
                    self.spawn(Kind::Drop, x, y, 0.0, 60.0, 3.4, 4.0);
                } else {
                    let near = (-(y - waterline) / 220.0).exp();
                    self.waves.push(x, 26.0, 150.0 * near);
                    for _ in 0..5 {
                        let (dx, r) = (self.dice.between(-7.0, 7.0), self.dice.between(1.6, 4.2));
                        self.bubble(x + dx, y, r);
                    }
                }
            }
            SceneEvent::Slosh { dx } => {
                if !self.still() {
                    self.waves.tilt((dx * 7.0).clamp(-260.0, 260.0));
                }
            }
            SceneEvent::Finished => {
                self.flash = 1.0;
                if self.still() {
                    return;
                }
                let width = self.input.width;
                for ix in 0..9 {
                    let x = width * (ix as f32 + 0.5) / 9.0 + self.dice.between(-40.0, 40.0);
                    let y = -self.dice.between(10.0, 420.0);
                    self.spawn(Kind::Drop, x, y, 0.0, 200.0, 5.0, 4.0);
                }
            }
        }
    }

    /// The background changed; the new one fades in.
    pub fn wall_changed(&mut self) {
        self.wall_fade.jump(0.0);
        self.wall_fade.target = 1.0;
    }

    /// No waves or drops: motion is off, or the water is ice.
    fn still(&self) -> bool {
        self.input.reduce_motion || self.frost.value > 0.5
    }

    /// Height of the water's edge at `x`, in window coordinates.
    pub fn waterline(&self, x: f32) -> f32 {
        let at = (x / self.input.width.max(1.0) * COLUMNS as f32) as usize;
        self.level.value - self.waves.heights()[at.min(COLUMNS - 1)]
    }

    /// The pointer drags the surface along when it moves through it.
    fn stir(&mut self, from: (f32, f32), to: (f32, f32)) {
        if self.still() {
            return;
        }
        let line = self.waterline(to.0);
        let crossed = (from.1 - line).signum() != (to.1 - line).signum();
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        if crossed && dy.abs() > 1.0 {
            self.waves.splash(to.0, 15.0, (dy * 6.0).clamp(-190.0, 190.0));
        } else if to.1 > line {
            let near = (-(to.1 - line) / 60.0).exp();
            let push = (dx.abs() * 2.2).min(60.0) * near;
            if push > 0.5 {
                self.waves.push(to.0, 22.0, push);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(&mut self, kind: Kind, x: f32, y: f32, vx: f32, vy: f32, size: f32, life: f32) {
        if self.particles.len() < MAX_PARTICLES {
            let seed = self.dice.roll();
            self.particles.push(Particle {
                kind,
                x,
                y,
                vx,
                vy,
                size,
                age: 0.0,
                life,
                seed,
            });
        }
    }

    fn bubble(&mut self, x: f32, y: f32, size: f32) {
        self.spawn(Kind::Bubble, x, y, 0.0, -20.0, size, 14.0);
    }

    fn spawn_mote(&mut self, anywhere: bool) {
        let (w, h) = (self.input.width, self.input.height);
        let x = self.dice.between(0.0, w);
        let y = if anywhere {
            self.dice.between(0.0, h)
        } else {
            self.dice.between(self.level.value.min(h - 1.0), h)
        };
        let (size, life) = (self.dice.between(0.7, 1.9), self.dice.between(8.0, 20.0));
        let vx = self.dice.between(-4.0, 4.0);
        self.spawn(Kind::Mote, x, y, vx, 0.0, size, life);
    }

    /// True while something still has to be drawn moving.
    pub fn animating(&self) -> bool {
        self.changing() || self.digits_turning() || !self.level.settled(0.05)
    }

    /// Digits are melting into others, or making room for them.
    fn digits_turning(&self) -> bool {
        let still = |s: &Slot| s.morph >= 1.0 && s.x.settled(0.001) && s.opacity.settled(0.002);
        self.clock_opacity.value >= 0.01 && !self.slots.iter().all(still)
    }

    /// Anything but the digits and the level is on its way somewhere. What's in front
    /// of the water doesn't count.
    fn changing(&self) -> bool {
        let clock_moving = self.clock.iter().any(|s| !s.settled(0.05));
        !(self.frost.settled(0.002)
            && self.calm.settled(0.002)
            && self.clock_opacity.settled(0.002)
            && self.gauge_opacity.settled(0.002)
            && self.grab.settled(0.002)
            && self.rain.settled(0.002)
            && self.wall_fade.settled(0.002)
            && self.flow.settled(0.002)
            && self.flash < 0.004
            && self.beads.iter().all(Bead::settled)
            && !clock_moving
            && self.look.close_to(&self.input.look))
    }

    /// Something quick is going on. The rest of the time the water only sways and
    /// follows the timer, a hair behind, and a digit turns every second. That looks
    /// the same with fewer frames.
    pub fn lively(&self) -> bool {
        let falling = |p: &Particle| matches!(p.kind, Kind::Drop | Kind::Spray);
        self.changing()
            || self.grab.value > 0.5
            || (self.level.value - self.level.target).abs() > 2.0
            || self.rain.value > 0.02
            || self.waves.energy() > 9.0
            || self.particles.iter().any(falling)
    }

    /// Something in front of the water is on its way.
    pub fn front_moves(&self) -> bool {
        !(self.nav.settled() && self.song.settled())
    }

    /// The water doesn't move on its own: motion is off or it froze over. What's in
    /// front of it still may.
    pub fn resting(&self) -> bool {
        (self.input.reduce_motion || self.flow.value < 0.01) && !self.animating()
    }

    pub fn step(&mut self, dt: f32, now: Instant) {
        let dt = dt.clamp(0.0, 0.1);
        self.input.now = now;
        self.time += f64::from(dt);
        let instant = self.input.reduce_motion;
        let clock = self.input.clock;

        // Paused: the water freezes. Everything that flows follows `flow`.
        let frozen = clock.state == ClockState::Paused;
        self.frost.target = if frozen { 1.0 } else { 0.0 };
        self.flow.target = if frozen || instant { 0.0 } else { 1.0 };
        self.swell.target = match clock.state {
            _ if instant => 0.0,
            ClockState::Running => 1.0,
            ClockState::Idle => 0.62,
            ClockState::Paused => 0.0,
        };
        self.calm.target = self.input.calm;
        let raining = clock.rest && clock.state == ClockState::Running && !instant;
        self.rain.target = if raining { 1.0 } else { 0.0 };

        let tank = self.tank();
        self.level.target = tank.y_for(clock.minutes_of_water(now));
        // Water takes its time, except to follow a hand.
        let held = self.input.gauge.is_some_and(|gauge| gauge.held);
        self.level.set_frequency(if held { 3.4 } else { LEVEL_HZ });
        let first = !std::mem::replace(&mut self.started, true);
        if first || instant {
            for spring in [
                &mut self.level,
                &mut self.frost,
                &mut self.flow,
                &mut self.swell,
                &mut self.calm,
                &mut self.rain,
            ] {
                spring.jump(spring.target);
            }
        }
        if first && !instant {
            // The water pours in when a window opens.
            self.level.value = self.input.height;
        }
        let before = self.level.value;
        self.level.step(dt);
        self.frost.step(dt);
        self.flow.step(dt);
        self.swell.step(dt);
        self.calm.step(dt);
        self.rain.step(dt);
        self.wall_fade.step(dt);
        self.rain_time = (self.rain_time + dt) % 600.0;
        self.pointer_presence.target = if self.pointer.is_some() { 1.0 } else { 0.0 };
        self.pointer_presence.step(dt);
        self.flash *= (-dt * 1.9).exp();
        self.look.approach(&self.input.look, if first || instant { 1.0 } else { 1.0 - (-dt * 3.2).exp() });

        let flow = self.flow.value.clamp(0.0, 1.0);
        self.advance_waves(dt, flow, (self.level.value - before) / dt.max(1e-4));
        if !instant {
            self.emit(dt, flow);
        }
        self.move_particles(dt, flow);
        self.advance_digits(dt, now, first || instant);
        self.advance_beads(dt, now, instant);
        let total = clock.total.as_secs_f32().max(1e-3);
        let left = (clock.remaining(now).as_secs_f32() / total).clamp(0.0, 1.0);
        self.nav.step(self.input.nav, (clock.state, left), dt, instant);
        self.song.step(self.input.song, now, dt, instant);
    }

    fn advance_waves(&mut self, dt: f32, flow: f32, level_speed: f32) {
        // Shorter waves run slower, as in deep water.
        for (ix, clock) in self.phase_clock.iter_mut().enumerate() {
            let k = std::f64::consts::TAU / f64::from(LONGEST_WAVE)
                * f64::from(LACUNARITY).powi(ix as i32);
            let omega = (k * 950.0).sqrt() * 0.42;
            *clock = (*clock + omega * f64::from(dt * flow)).rem_euclid(std::f64::consts::TAU);
            self.phases[ix] = *clock as f32;
        }
        self.drift += f64::from(dt * flow);

        // Filling or draining fast churns the surface.
        if level_speed.abs() > 25.0 && flow > 0.5 {
            let churn = (level_speed.abs() * 0.16).min(70.0);
            let x = self.dice.between(0.0, self.input.width);
            let strength = self.dice.between(-churn, churn);
            self.waves.splash(x, 24.0, strength);
        }
        let drag = 0.55 + 9.0 * (1.0 - flow);
        self.waves.step(dt, drag);
    }

    fn emit(&mut self, dt: f32, flow: f32) {
        let clock = self.input.clock;
        if flow < 0.5 {
            return;
        }
        let (w, h) = (self.input.width, self.input.height);
        let running = clock.state == ClockState::Running;
        // Breaks refill the tank with rain. The renderer draws the streaks;
        // here are the marks they leave on the surface.
        if self.rain.value > 0.05 {
            self.since_rain += dt * self.rain.value;
            while self.since_rain > 0.0 {
                self.since_rain -= self.dice.between(0.008, 0.045);
                let (x, dent) = (self.dice.between(0.0, w), self.dice.between(4.0, 15.0));
                self.waves.push(x, 4.0, -dent);
                if self.dice.roll() < 0.22 && self.particles.len() < MAX_PARTICLES / 2 {
                    let vx = self.dice.between(-34.0, 34.0);
                    let vy = -self.dice.between(70.0, 170.0);
                    let size = self.dice.between(0.6, 1.2);
                    self.spawn(Kind::Spray, x, self.waterline(x) - 2.0, vx, vy, size, 1.0);
                }
            }
        }
        // The slow drip of a water clock.
        if running && !clock.rest {
            self.since_drip += dt;
            if self.since_drip > 7.0 {
                self.since_drip = self.dice.between(0.0, 2.5);
                let x = self.dice.between(0.12, 0.95) * w;
                self.spawn(Kind::Drop, x, -20.0, 0.0, 120.0, 3.1, 4.0);
            }
        }
        self.since_bubble += dt;
        if self.since_bubble > if running { 1.5 } else { 3.4 } {
            self.since_bubble = 0.0;
            if self.level.value < h - 60.0 {
                let (x, size) = (self.dice.between(0.0, w), self.dice.between(1.2, 3.6));
                self.bubble(x, h + 6.0, size);
            }
        }
        let motes = self
            .particles
            .iter()
            .filter(|p| p.kind == Kind::Mote)
            .count();
        if motes < 26 {
            self.spawn_mote(false);
        }
    }

    fn move_particles(&mut self, dt: f32, flow: f32) {
        let time = self.time as f32;
        let (w, h) = (self.input.width, self.input.height);
        let mut particles = std::mem::take(&mut self.particles);
        let mut landed: Vec<Particle> = Vec::new();
        for p in &mut particles {
            p.age += dt;
            match p.kind {
                Kind::Drop | Kind::Spray => {
                    p.vy += GRAVITY * dt;
                    p.x += p.vx * dt;
                    p.y += p.vy * dt;
                    if p.vy > 0.0 && p.y >= self.waterline(p.x) {
                        landed.push(*p);
                        p.age = p.life;
                    }
                }
                Kind::Bubble => {
                    // Bigger bubbles rise faster; all of them wobble.
                    let terminal = -(26.0 + p.size * 15.0);
                    p.vy += (terminal - p.vy) * (dt * 3.0).min(1.0);
                    p.x += (time * (2.0 + p.seed) + p.seed * 40.0).sin() * 9.0 * dt * flow;
                    p.y += p.vy * dt * flow;
                    if p.y - p.size <= self.waterline(p.x) {
                        landed.push(*p);
                        p.age = p.life;
                    }
                }
                Kind::Mote => {
                    let sway = (time * 0.4 + p.seed * 40.0).sin();
                    // Time flows out through the bottom.
                    let down = if self.input.clock.state == ClockState::Running
                        && !self.input.clock.rest
                    {
                        7.0
                    } else {
                        -2.0
                    };
                    p.x += (p.vx + sway * 3.0) * dt * flow;
                    p.y += (down + sway * 1.5) * dt * flow;
                    if p.y > h + 4.0 || p.x < -4.0 || p.x > w + 4.0 {
                        p.age = p.life;
                    }
                }
            }
        }
        particles.retain(|p| p.age < p.life);
        self.particles = particles;
        for hit in landed {
            match hit.kind {
                Kind::Drop => {
                    self.waves
                        .splash(hit.x, 6.0 + hit.size * 1.8, (hit.size * hit.size * 13.0).min(230.0));
                    if hit.size > 2.9 {
                        let count = (hit.size * 1.4) as usize;
                        for _ in 0..count {
                            let vx = self.dice.between(-95.0, 95.0);
                            let vy = -self.dice.between(120.0, 330.0) * (hit.size / 4.0).sqrt();
                            let size = self.dice.between(0.9, 2.0);
                            self.spawn(Kind::Spray, hit.x, self.waterline(hit.x) - 3.0, vx, vy, size, 1.6);
                        }
                        for _ in 0..2 {
                            let dx = self.dice.between(-6.0, 6.0);
                            let size = self.dice.between(1.2, 2.6);
                            let depth = self.dice.between(16.0, 46.0);
                            self.bubble(hit.x + dx, hit.y + depth, size);
                        }
                    }
                }
                Kind::Spray => self.waves.splash(hit.x, 6.0, hit.size * 14.0),
                Kind::Bubble => self.waves.push(hit.x, 6.0 + hit.size, hit.size * 7.0),
                Kind::Mote => {}
            }
        }
    }

    fn advance_digits(&mut self, dt: f32, now: Instant, instant: bool) {
        let visible = self.input.digits.is_some();
        self.clock_opacity.target = if visible { 1.0 } else { 0.0 };
        self.gauge_opacity.target = if self.input.gauge.is_some() { 1.0 } else { 0.0 };
        if let Some(digits) = self.input.digits {
            let to = [digits.center_x, digits.center_y, digits.cap_height];
            // Appearing or resizing: go straight there. Otherwise glide.
            let unseen = self.clock_opacity.value < 0.02;
            let resized = digits.live;
            for (spring, target) in self.clock.iter_mut().zip(to) {
                spring.target = target;
                if unseen || instant || resized {
                    spring.jump(target);
                }
            }
        }
        for spring in &mut self.clock {
            spring.step(dt);
        }
        if let Some(gauge) = self.input.gauge {
            self.gauge_x = gauge.x;
        }
        self.grab.target = match self.input.gauge {
            Some(gauge) if gauge.grabbed => 1.0,
            _ => 0.0,
        };
        self.grab.step(dt);
        if instant {
            self.clock_opacity.jump(self.clock_opacity.target);
            self.gauge_opacity.jump(self.gauge_opacity.target);
        }
        for opacity in [&mut self.clock_opacity, &mut self.gauge_opacity] {
            // Gone before the page that comes in needs the space.
            opacity.set_frequency(if opacity.target > 0.5 { 1.6 } else { 3.4 });
            opacity.step(dt);
        }

        let text = self.input.clock.text(now);
        let glyphs: Vec<u32> = text
            .bytes()
            .map(|b| match b {
                b'0'..=b'9' => u32::from(b - b'0'),
                _ => COLON,
            })
            .collect();
        let advance = |g: u32| {
            if g == COLON {
                COLON_ADVANCE
            } else {
                DIGIT_ADVANCE
            }
        };
        let width: f32 = glyphs.iter().map(|&g| advance(g)).sum();
        // Slots are counted from the right so units keep theirs when an hour
        // digit comes or goes.
        let mut right = width / 2.0;
        let mut used = [false; SLOTS];
        for (ix, &glyph) in glyphs.iter().rev().enumerate().take(SLOTS) {
            right -= advance(glyph);
            used[ix] = true;
            let slot = &mut self.slots[ix];
            slot.x.target = right;
            let appearing = slot.opacity.target < 0.5;
            slot.opacity.target = 1.0;
            if appearing || instant {
                slot.from = glyph;
                slot.to = glyph;
                slot.morph = 1.0;
                slot.x.jump(right);
                if instant {
                    slot.opacity.jump(1.0);
                }
            } else if slot.to != glyph {
                // Mid-change (dragging): carry on from whichever is showing.
                if slot.morph > 0.5 {
                    slot.from = slot.to;
                }
                slot.to = glyph;
                slot.morph = 0.0;
            }
        }
        for (slot, used) in self.slots.iter_mut().zip(used) {
            if !used {
                slot.opacity.target = 0.0;
            }
            slot.morph = (slot.morph + dt / MORPH).min(1.0);
            slot.x.step(dt);
            slot.opacity.step(dt);
            slot.rise = (1.0 - slot.opacity.value.clamp(0.0, 1.0)) * 0.12;
        }
    }

    fn advance_beads(&mut self, dt: f32, now: Instant, instant: bool) {
        let clock = self.input.clock;
        let mut count = 0;
        if let Some(row) = self.input.beads {
            self.bead_row = [row.center_x, row.center_y, row.step, row.radius];
            let places = row.day.places();
            count = places.len();
            let done = row.day.done;
            // The bead after the finished ones follows the timer.
            let filling = if clock.rest || clock.state == ClockState::Idle {
                0.0
            } else {
                let total = clock.total.as_secs_f32().max(1e-3);
                1.0 - (clock.remaining(now).as_secs_f32() / total).clamp(0.0, 1.0)
            };
            let before = self.beads_done.replace(done);
            let still = self.still();
            for (ix, (bead, place)) in self.beads.iter_mut().zip(places).enumerate() {
                let unseen = bead.opacity.value < 0.02;
                bead.place.target = place;
                bead.level.target = match (ix as u32).cmp(&done) {
                    std::cmp::Ordering::Less => 1.0,
                    std::cmp::Ordering::Equal => filling,
                    std::cmp::Ordering::Greater => 0.0,
                };
                if unseen || instant {
                    bead.place.jump(place);
                    bead.level.jump(bead.level.target);
                } else if !still && before.is_some_and(|n| (n..done).contains(&(ix as u32))) {
                    bead.drop_in = Some(0.0);
                }
            }
            self.drop_into_beads();
        }
        for (ix, bead) in self.beads.iter_mut().enumerate() {
            bead.opacity.target = if ix < count { 1.0 } else { 0.0 };
            // Gone before the page that comes in needs the space.
            bead.opacity.set_frequency(if ix < count { 1.6 } else { 3.4 });
            if instant {
                bead.opacity.jump(bead.opacity.target);
                bead.size.jump(1.0);
                bead.drop_in = None;
            }
            if let Some(left) = &mut bead.drop_in {
                // It stays as it was until the drop is there.
                *left -= dt;
                bead.level.target = bead.level.value;
                if *left <= 0.0 {
                    bead.drop_in = None;
                    bead.level.target = 1.0;
                    bead.size.velocity = 7.0;
                }
            }
            bead.place.step(dt);
            bead.level.step(dt);
            bead.opacity.step(dt);
            bead.size.step(dt);
        }
    }

    /// The last drop of a finished session falls all the way down and closes its
    /// bead.
    fn drop_into_beads(&mut self) {
        const FROM: f32 = -20.0;
        const SPEED: f32 = 200.0;
        let [center_x, center_y, step, _] = self.bead_row;
        for ix in 0..MAX_BEADS {
            if self.beads[ix].drop_in != Some(0.0) {
                continue;
            }
            let fall = center_y - FROM;
            let time = ((SPEED * SPEED + 2.0 * GRAVITY * fall).sqrt() - SPEED) / GRAVITY;
            self.beads[ix].drop_in = Some(time.max(0.01));
            let x = center_x + self.beads[ix].place.value * step;
            self.spawn(Kind::Drop, x, FROM, 0.0, SPEED, 5.0, 4.0);
        }
    }

    /// Size of one em, in logical pixels.
    pub fn em(&self) -> f32 {
        self.clock[2].value / CAP_HEIGHT
    }

    /// Small standing waves, so calm water isn't a ruler-straight line.
    pub fn ambient(&self, x: f32) -> f32 {
        let swell = self.swell.value * (1.0 - self.frost.value).clamp(0.0, 1.0);
        let wave = |octave: usize, length: f32, amount: f32| {
            (x * std::f32::consts::TAU / length + self.phases[octave] * [1.0, -1.0][octave % 2])
                .sin()
                * amount
        };
        swell
            * (wave(0, 620.0, 2.6)
                + wave(1, 390.0, 1.7)
                + wave(2, 210.0, 0.8)
                + wave(3, 118.0, 0.35))
    }
}

/// `"24:59"`, or `"1:05:00"` from an hour up.
pub fn clock_text(remaining: Duration) -> String {
    format_clock(remaining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{glass::Cut, nav::NavBox, BeadsBox, Clock, Day, DigitsBox, GaugeBox};

    fn input(state: ClockState, rest: bool) -> SceneInput {
        let now = Instant::now();
        SceneInput {
            width: 1080.0,
            height: 720.0,
            scale: 2.0,
            now,
            clock: Clock {
                rest,
                state,
                remaining: Duration::from_secs(25 * 60),
                ends_at: (state == ClockState::Running)
                    .then(|| now + Duration::from_secs(25 * 60)),
                total: Duration::from_secs(25 * 60),
                focus_total: Duration::from_secs(25 * 60),
            },
            digits: Some(DigitsBox {
                center_x: 670.0,
                center_y: 300.0,
                cap_height: 160.0,
                live: false,
            }),
            ..SceneInput::default()
        }
    }

    fn run(sim: &mut Simulation, seconds: f32) {
        let mut now = sim.input.now;
        for _ in 0..(seconds * 60.0) as usize {
            now += Duration::from_micros(16_667);
            sim.step(1.0 / 60.0, now);
        }
    }

    #[test]
    fn a_new_window_fills_up() {
        let mut sim = Simulation::new(input(ClockState::Idle, false));
        sim.step(1.0 / 60.0, sim.input.now);
        assert!(sim.level.value > 700.0, "starts empty");
        run(&mut sim, 4.0);
        assert!((sim.level.value - sim.level.target).abs() < 1.0);

        let mut sim = Simulation::new(SceneInput {
            reduce_motion: true,
            ..sim.input
        });
        sim.step(1.0 / 60.0, sim.input.now);
        assert_eq!(sim.level.value, sim.level.target);
    }

    #[test]
    fn resizing_keeps_the_mark() {
        let mut sim = Simulation::new(input(ClockState::Idle, false));
        run(&mut sim, 5.0);
        sim.update(SceneInput {
            height: 500.0,
            ..sim.input
        });
        assert!((sim.level.value - sim.tank().y_for(25.0)).abs() < 1.0);
    }

    #[test]
    fn a_running_focus_drains_the_tank() {
        let mut sim = Simulation::new(input(ClockState::Running, false));
        run(&mut sim, 4.0);
        let start = sim.level.value;
        run(&mut sim, 30.0);
        assert!(sim.level.value > start, "level goes down as time passes");
    }

    #[test]
    fn the_level_keeps_up_with_a_hand() {
        let lag_after = |held: bool| {
            let mut sim = Simulation::new(input(ClockState::Idle, false));
            run(&mut sim, 1.0);
            let mut dragged = input(ClockState::Idle, false);
            dragged.clock.remaining = Duration::from_secs(50 * 60);
            dragged.clock.total = dragged.clock.remaining;
            dragged.clock.focus_total = dragged.clock.remaining;
            dragged.gauge = Some(GaugeBox {
                x: 700.0,
                grabbed: true,
                held,
            });
            sim.update(dragged);
            run(&mut sim, 0.25);
            (sim.level.value - sim.level.target).abs()
        };
        assert!(lag_after(true) < 6.0);
        assert!(lag_after(false) > 30.0);
    }

    #[test]
    fn what_is_in_front_moves_without_the_water() {
        let mut paused = input(ClockState::Paused, false);
        let at = |current: usize| {
            Some(NavBox {
                center_x: 44.0,
                center_y: 360.0,
                current,
                hovered: None,
            })
        };
        paused.nav = at(0);
        let mut sim = Simulation::new(paused);
        run(&mut sim, 9.0);
        assert!(sim.resting() && !sim.front_moves());

        let pane = |x: f32| Pane::new([x, 20.0, 80.0, 32.0], 10.0, Cut::Menu);
        assert!(sim.moves_front(&paused, &[pane(10.0)]));
        sim.set_glass(&[pane(10.0)]);
        assert!(!sim.moves_front(&paused, &[pane(10.0)]));
        assert!(sim.moves_front(&paused, &[pane(11.0)]));
        // Not even when there are more than it takes.
        let many = vec![pane(10.0); MAX_PANES + 3];
        sim.set_glass(&many);
        assert!(!sim.moves_front(&paused, &many));

        paused.nav = at(3);
        assert!(sim.moves_front(&paused, &many) && !sim.moves_water(&paused));
        sim.update(paused);
        run(&mut sim, 0.1);
        assert!(sim.front_moves(), "the lens is on its way");
        assert!(sim.resting() && !sim.lively());
        paused.calm = 1.0;
        assert!(sim.moves_water(&paused));
    }

    #[test]
    fn following_the_timer_takes_few_frames() {
        let quick_frames = |sim: &mut Simulation| {
            (0..600)
                .filter(|_| {
                    run(sim, 0.017);
                    sim.lively()
                })
                .count()
        };
        let mut running = input(ClockState::Running, false);
        let mut sim = Simulation::new(running);
        run(&mut sim, 5.0);
        let quick = quick_frames(&mut sim);
        assert!(quick < 300, "only a drip now and then, not {quick} of 600");
        // A hand on the float has to feel attached to it.
        running.gauge = Some(GaugeBox {
            x: 1040.0,
            grabbed: true,
            held: true,
        });
        sim.update(running);
        run(&mut sim, 1.0);
        assert_eq!(quick_frames(&mut sim), 600);
    }

    #[test]
    fn a_break_fills_it() {
        let mut sim = Simulation::new(input(ClockState::Running, true));
        run(&mut sim, 4.0);
        let start = sim.level.value;
        run(&mut sim, 30.0);
        assert!(sim.level.value < start);
        assert!(sim.rain.value > 0.99, "rain");
    }

    #[test]
    fn pausing_freezes_and_goes_quiet() {
        let mut sim = Simulation::new(input(ClockState::Running, false));
        run(&mut sim, 2.0);
        assert!(!sim.resting());
        sim.update(input(ClockState::Paused, false));
        run(&mut sim, 14.0);
        assert!(sim.frost.value > 0.99);
        assert!(sim.resting(), "ice needs no more frames");
        let phases = sim.phases;
        run(&mut sim, 1.0);
        for (before, after) in phases.iter().zip(sim.phases) {
            assert!((before - after).abs() < 1e-3);
        }
    }

    #[test]
    fn digits_change_in_place() {
        let mut sim = Simulation::new(input(ClockState::Idle, false));
        run(&mut sim, 1.0);
        let shown = |sim: &Simulation| {
            let mut glyphs: Vec<_> = sim
                .slots
                .iter()
                .filter(|s| s.opacity.target > 0.5)
                .map(|s| s.to)
                .collect();
            glyphs.reverse();
            glyphs
        };
        assert_eq!(shown(&sim), [2, 5, COLON, 0, 0]);
        let mut next = sim.input;
        next.clock.remaining = Duration::from_secs(65 * 60);
        sim.update(next);
        run(&mut sim, 0.05);
        assert_eq!(shown(&sim), [1, COLON, 0, 5, COLON, 0, 0]);
        assert!(sim.slots[4].morph < 1.0, "2 is melting into 0");
        run(&mut sim, 1.0);
        assert!(sim.slots.iter().all(|s| s.morph >= 1.0));
    }

    fn with_beads(state: ClockState, rest: bool, done: u32) -> SceneInput {
        SceneInput {
            beads: Some(BeadsBox {
                center_x: 670.0,
                center_y: 680.0,
                step: 24.0,
                radius: 6.5,
                day: Day {
                    done,
                    goal: 8,
                    until_rest: 4,
                    set: 4,
                },
            }),
            ..input(state, rest)
        }
    }

    #[test]
    fn beads_follow_the_day() {
        let mut half = with_beads(ClockState::Running, false, 2);
        half.clock.ends_at = Some(half.now + half.clock.total / 2);
        let mut sim = Simulation::new(half);
        run(&mut sim, 0.1);
        let levels = |sim: &Simulation| [0, 1, 2, 3].map(|ix| sim.beads[ix].level.value);
        let [first, second, third, fourth] = levels(&sim);
        assert_eq!((first, second, fourth), (1.0, 1.0, 0.0));
        assert!((third - 0.5).abs() < 0.02, "half way: {third}");
        // Somewhere else in the app they're gone, and nothing falls into them.
        sim.update(input(ClockState::Running, false));
        run(&mut sim, 2.0);
        assert!(sim.beads.iter().all(|bead| bead.opacity.value < 0.01));
        sim.update(with_beads(ClockState::Idle, false, 3));
        run(&mut sim, 0.1);
        assert_eq!(levels(&sim), [1.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn a_drop_closes_the_bead_of_a_finished_session() {
        let mut sim = Simulation::new(with_beads(ClockState::Paused, false, 0));
        run(&mut sim, 1.0);
        let mut done = with_beads(ClockState::Idle, true, 1);
        done.clock.remaining = Duration::from_secs(300);
        sim.frost.jump(0.0);
        sim.update(done);
        run(&mut sim, 0.05);
        assert!(sim.particles.iter().any(|p| p.kind == Kind::Drop));
        assert!(sim.beads[0].level.value < 0.1, "it hasn't landed yet");
        assert!(sim.lively());
        run(&mut sim, 0.9);
        let widest = (0..20)
            .map(|_| {
                run(&mut sim, 0.017);
                sim.beads[0].size.value
            })
            .fold(0.0, f32::max);
        assert!(widest > 1.1, "it swells: {widest}");
        run(&mut sim, 4.0);
        assert!(sim.beads[0].level.value > 0.99);
        assert!((sim.beads[0].size.value - 1.0).abs() < 0.01);

        // Without motion it's simply full.
        let mut still = with_beads(ClockState::Idle, false, 0);
        still.reduce_motion = true;
        let mut sim = Simulation::new(still);
        run(&mut sim, 0.1);
        still.beads = with_beads(ClockState::Idle, false, 1).beads;
        sim.update(still);
        run(&mut sim, 0.02);
        assert_eq!(sim.beads[0].level.value, 1.0);
        assert!(sim.resting());
    }

    #[test]
    fn reduced_motion_jumps_to_the_end() {
        let mut still = input(ClockState::Idle, false);
        still.reduce_motion = true;
        let mut sim = Simulation::new(still);
        sim.step(1.0 / 60.0, still.now);
        assert!(sim.resting());
        let mut next = still;
        next.clock.remaining = Duration::from_secs(5 * 60);
        next.clock.total = next.clock.remaining;
        sim.update(next);
        sim.step(1.0 / 60.0, still.now);
        assert_eq!(sim.level.value, sim.tank().y_for(5.0));
        assert!(sim.slots.iter().all(|s| s.morph >= 1.0));
        sim.event(SceneEvent::Press { x: 500.0, y: 100.0 });
        assert!(sim.particles.iter().all(|p| p.kind == Kind::Mote));
    }
}
