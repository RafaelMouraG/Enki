//! Keeps a scene on screen. A thread per window steps the simulation, draws and
//! presents at its own pace, so the water never waits for the interface and the
//! interface never waits for the GPU. Only what the interface paints on has to keep
//! up with it: glass that moves gets a frame for each of the interface's, and the
//! water behind it stays as it is in most of them.
//!
//! Each GPUI frame describes what it wants with [`Stage::begin`], fills in where
//! the digits, the scale, the beads and every pane of glass ended up while painting,
//! and hands it over with [`Stage::commit`].

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use gpui::{ImageId, RenderImage};
use image::{Frame, RgbaImage};

use super::{
    glass::Pane,
    gpu::{Backdrop, Gpu, Offscreen, Renderer},
    nav::NavBox,
    sim::Simulation,
    song::SongBox,
    BeadsBox, ClockState, DigitsBox, GaugeBox, Quality, SceneEvent, SceneInput,
};
use crate::native::SceneLayer;

/// Where the frames go.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Output {
    /// Straight to a Metal layer under GPUI's view (macOS).
    Layer(SceneLayer),
    /// As images GPUI paints like any other (everywhere else).
    Images,
}

/// What hangs on the wall behind the water.
#[derive(Clone, Debug, Default)]
pub enum Wall {
    #[default]
    Plain,
    File(PathBuf),
    /// One frame, or several played in a loop.
    Frames(Arc<RenderImage>),
    /// Something under the scene's layer that it can't read: a native video.
    SeeThrough,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum WallKey {
    Plain,
    File(PathBuf),
    Frames(ImageId),
    SeeThrough,
}

impl Wall {
    fn key(&self) -> WallKey {
        match self {
            Wall::Plain => WallKey::Plain,
            Wall::File(path) => WallKey::File(path.clone()),
            Wall::Frames(image) => WallKey::Frames(image.id),
            Wall::SeeThrough => WallKey::SeeThrough,
        }
    }
}

struct Mailbox {
    input: SceneInput,
    glass: Vec<Pane>,
    events: Vec<SceneEvent>,
    wall: Option<Wall>,
    /// Something arrived since the last frame.
    fresh: bool,
    stop: bool,
    failed: bool,
    /// A frame has been shown.
    drew: bool,
    image: Option<Arc<RenderImage>>,
    /// The window has been on screen (only asked of layers).
    seen: bool,
    /// Since when a finished image is waiting to be painted.
    waiting: Option<Instant>,
}

/// How long a window may look hidden before the scene believes it.
const PATIENCE: Duration = Duration::from_secs(1);

impl Mailbox {
    /// Nobody can see the window, as far as the interface knows.
    fn hidden(&self, opened: Instant, now: Instant) -> bool {
        let long_ago = |at: Instant| now.saturating_duration_since(at) > PATIENCE;
        // wgpu notices when a window gets covered, but only once it has been
        // seen: one that opened behind others may stay there for hours.
        let never_seen = !self.seen && long_ago(opened);
        // GPUI doesn't paint windows nobody sees.
        never_seen || self.waiting.is_some_and(long_ago)
    }
}

struct Shared {
    mailbox: Mutex<Mailbox>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Mailbox> {
        self.mailbox.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The interface's end of a scene. Dropping it ends the scene.
pub struct Stage {
    shared: Arc<Shared>,
    /// What the frame being laid out will ask for.
    next: Cell<SceneInput>,
    glass: RefCell<Vec<Pane>>,
    /// How opaque the panes placed from now on are.
    fade: Cell<f32>,
    wall: RefCell<WallKey>,
}

impl Stage {
    pub fn new(output: Output, input: SceneInput) -> Self {
        let shared = Arc::new(Shared {
            mailbox: Mutex::new(Mailbox {
                input,
                glass: Vec::new(),
                events: Vec::new(),
                wall: None,
                fresh: true,
                stop: false,
                failed: false,
                drew: false,
                image: None,
                seen: matches!(output, Output::Images),
                waiting: None,
            }),
            wake: Condvar::new(),
        });
        let on_stage = shared.clone();
        let spawned = thread::Builder::new()
            .name("enki-water".into())
            .spawn(move || {
                smooth_scheduling();
                if let Err(err) = perform(&on_stage, output) {
                    log::warn!("the water scene stopped: {err:#}");
                    on_stage.lock().failed = true;
                }
            });
        if spawned.is_err() {
            shared.lock().failed = true;
        }
        Self {
            shared,
            next: Cell::new(input),
            glass: RefCell::default(),
            fade: Cell::new(1.0),
            wall: RefCell::new(WallKey::Plain),
        }
    }

    /// True once the scene gave up; the caller should fall back to the plain look.
    pub fn failed(&self) -> bool {
        self.shared.lock().failed
    }

    /// False while the first frame is on its way: pipelines take a moment to
    /// build, and much longer without a real GPU.
    pub fn drew(&self) -> bool {
        self.shared.lock().drew
    }

    /// Tells the scene its window made it to the screen.
    pub fn set_seen(&self) {
        let mut mailbox = self.shared.lock();
        mailbox.seen = true;
        mailbox.fresh = true;
        self.shared.wake.notify_one();
    }

    /// Starts describing a frame. Whatever isn't placed in it stays hidden.
    pub fn begin(&self, input: SceneInput) {
        self.next.set(input);
        self.glass.borrow_mut().clear();
        self.fade.set(1.0);
    }

    pub fn place_digits(&self, digits: DigitsBox) {
        let mut next = self.next.get();
        next.digits = Some(digits);
        self.next.set(next);
    }

    pub fn place_gauge(&self, gauge: GaugeBox) {
        let mut next = self.next.get();
        next.gauge = Some(gauge);
        self.next.set(next);
    }

    pub fn place_beads(&self, beads: BeadsBox) {
        let mut next = self.next.get();
        next.beads = Some(beads);
        self.next.set(next);
    }

    pub fn place_nav(&self, nav: NavBox) {
        let mut next = self.next.get();
        next.nav = Some(nav);
        self.next.set(next);
    }

    pub fn place_song(&self, song: SongBox) {
        let mut next = self.next.get();
        next.song = Some(song);
        self.next.set(next);
    }

    /// Later panes go on top of earlier ones.
    pub fn place_glass(&self, pane: Pane) {
        let pane = pane.faded(self.fade.get());
        if pane.shows() {
            self.glass.borrow_mut().push(pane);
        }
    }

    /// How opaque the panes placed after this are, until the next call.
    pub fn fade_glass(&self, alpha: f32) {
        self.fade.set(alpha);
    }

    /// Hands the described frame to the scene.
    pub fn commit(&self) {
        let next = self.next.get();
        let glass = self.glass.borrow();
        let mut mailbox = self.shared.lock();
        // This runs while painting, so images are being seen again.
        let waited = mailbox.waiting.take().map(|since| since.elapsed());
        let back = waited.is_some_and(|waited| waited > PATIENCE);
        // `now` differs on every frame without meaning anything.
        let same = SceneInput {
            now: mailbox.input.now,
            ..next
        } == mailbox.input
            && *glass == mailbox.glass;
        if !same || back {
            mailbox.input = next;
            mailbox.glass.clone_from(&glass);
            mailbox.fresh = true;
            self.shared.wake.notify_one();
        }
    }

    pub fn send(&self, event: SceneEvent) {
        let mut mailbox = self.shared.lock();
        // The pointer moves more often than frames are drawn, and still water
        // doesn't care where it is.
        let moves = matches!(event, SceneEvent::Pointer { .. });
        if moves && mailbox.events.len() > 24 {
            return;
        }
        mailbox.events.push(event);
        if !moves {
            mailbox.fresh = true;
            self.shared.wake.notify_one();
        }
    }

    pub fn set_wall(&self, wall: Wall) {
        let key = wall.key();
        if *self.wall.borrow() == key {
            return;
        }
        *self.wall.borrow_mut() = key;
        let mut mailbox = self.shared.lock();
        mailbox.wall = Some(wall);
        mailbox.fresh = true;
        self.shared.wake.notify_one();
    }

    /// The newest frame of a scene that outputs images.
    pub fn take_image(&self) -> Option<Arc<RenderImage>> {
        self.shared.lock().image.take()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        // Not joined: the thread may be waiting for the display.
        self.shared.wake.notify_one();
    }
}

/// The background image, with its own clock when it's animated.
struct Hanging {
    frames: Option<Arc<RenderImage>>,
    current: usize,
    turns_at: Option<Instant>,
}

impl Hanging {
    fn nothing() -> Self {
        Self {
            frames: None,
            current: 0,
            turns_at: None,
        }
    }

    fn hang(&mut self, wall: Wall, renderer: &mut Renderer, now: Instant) {
        *self = Self::nothing();
        renderer.retire_backdrop();
        match wall {
            Wall::Plain => renderer.set_backdrop(Backdrop::Plain),
            Wall::SeeThrough => renderer.set_backdrop(Backdrop::SeeThrough),
            Wall::File(path) => match crate::wallpaper::open_image(&path) {
                Ok(picture) => {
                    let mut pixels = picture.into_rgba8();
                    for px in pixels.as_chunks_mut::<4>().0 {
                        px.swap(0, 2);
                    }
                    let (width, height) = pixels.dimensions();
                    renderer.set_backdrop(Backdrop::Image {
                        bgra: pixels.as_raw(),
                        width,
                        height,
                    });
                }
                Err(err) => {
                    log::warn!("background {}: {err}", path.display());
                    renderer.set_backdrop(Backdrop::Plain);
                }
            },
            Wall::Frames(image) => {
                self.frames = Some(image);
                self.show(renderer, now);
            }
        }
    }

    fn show(&mut self, renderer: &mut Renderer, now: Instant) {
        let Some(image) = &self.frames else {
            return;
        };
        if let Some(bgra) = image.as_bytes(self.current) {
            let size = image.size(self.current);
            renderer.set_backdrop(Backdrop::Image {
                bgra,
                width: size.width.0 as u32,
                height: size.height.0 as u32,
            });
        }
        self.turns_at = (image.frame_count() > 1).then(|| {
            let delay = Duration::from(image.delay(self.current));
            now + delay.max(Duration::from_millis(20))
        });
    }

    /// Shows the next frame when it's time. True if it was.
    fn turn(&mut self, renderer: &mut Renderer, now: Instant) -> bool {
        let count = self.frames.as_ref().map_or(1, |f| f.frame_count());
        let Some(at) = self.turns_at.filter(|at| now >= *at) else {
            return false;
        };
        self.current = (self.current + 1) % count;
        // Counting from when it was due keeps the picture's own speed.
        let on_time = now - at < Duration::from_millis(100);
        self.show(renderer, if on_time { at } else { now });
        true
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Screen {
    Layer {
        surface: wgpu::Surface<'static>,
        shown: Option<(u32, u32, bool)>,
    },
    Images {
        target: Option<Offscreen>,
    },
}

const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

impl Screen {
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    fn open(gpu: &Gpu, output: Output) -> anyhow::Result<Self> {
        Ok(match output {
            #[cfg(target_os = "macos")]
            Output::Layer(layer) => {
                // The layer outlives this call: the surface retains it.
                let target = wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer.as_ptr());
                let surface = unsafe { gpu.instance.create_surface_unsafe(target)? };
                Screen::Layer {
                    surface,
                    shown: None,
                }
            }
            #[cfg(not(target_os = "macos"))]
            Output::Layer(_) => anyhow::bail!("no layers on this platform"),
            Output::Images => Screen::Images { target: None },
        })
    }

    /// Draws and shows a frame, or just what's in front of the scene since that's
    /// `still`. Returns false when nobody can see it.
    fn present(
        &mut self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        sim: &Simulation,
        still: bool,
        shared: &Shared,
    ) -> bool {
        let input = &sim.input;
        let px = |length: f32| ((length * input.scale).round() as u32).max(1);
        let size = (px(input.width), px(input.height));
        match self {
            Screen::Layer { surface, shown } => {
                let clear = renderer.see_through();
                let wanted = (size.0, size.1, clear);
                if *shown != Some(wanted) {
                    surface.configure(&gpu.device, &layer_config(size, clear));
                    *shown = Some(wanted);
                }
                use wgpu::CurrentSurfaceTexture as Next;
                let texture = match surface.get_current_texture() {
                    Next::Success(texture) => texture,
                    Next::Suboptimal(texture) => {
                        *shown = None;
                        texture
                    }
                    Next::Occluded => return false,
                    Next::Outdated | Next::Lost | Next::Validation => {
                        *shown = None;
                        return true;
                    }
                    Next::Timeout => return true,
                };
                let view = texture.texture.create_view(&Default::default());
                renderer.render(sim, &view, size, still);
                gpu.queue.present(texture);
            }
            Screen::Images { target } => {
                if target.as_ref().map(Offscreen::size) != Some(size) {
                    *target = Some(Offscreen::new(gpu, size.0, size.1));
                }
                let pixels = target
                    .as_ref()
                    .and_then(|target| target.render(renderer, sim, still));
                // GPUI keeps images as BGRA too.
                if let Some(image) = pixels.and_then(|p| RgbaImage::from_raw(size.0, size.1, p)) {
                    let image = Arc::new(RenderImage::new(vec![Frame::new(image)]));
                    let mut mailbox = shared.lock();
                    mailbox.image = Some(image);
                    mailbox.waiting.get_or_insert_with(Instant::now);
                }
            }
        }
        true
    }
}

fn layer_config((width, height): (u32, u32), clear: bool) -> wgpu::SurfaceConfiguration {
    wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: LAYER_FORMAT,
        // GPUI's own layer isn't color managed either, so colors match.
        color_space: wgpu::SurfaceColorSpace::PassThrough,
        width,
        height,
        present_mode: wgpu::PresentMode::Fifo,
        // With frames waiting in line, glass shows up later than what the interface
        // painted on it.
        desired_maximum_frame_latency: 1,
        alpha_mode: if clear {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            wgpu::CompositeAlphaMode::Opaque
        },
        view_formats: Vec::new(),
    }
}

/// Runs a scene until its [`Stage`] is dropped.
fn perform(shared: &Shared, output: Output) -> anyhow::Result<()> {
    let gpu = Gpu::get().ok_or_else(|| anyhow::anyhow!("no usable GPU"))?;
    let format = match output {
        Output::Layer(_) => LAYER_FORMAT,
        Output::Images => Offscreen::FORMAT,
    };
    let images = matches!(output, Output::Images);
    let mut screen = Screen::open(&gpu, output)?;
    let mut renderer = Renderer::new(gpu.clone(), format);
    let mut sim = Simulation::new(shared.lock().input);
    let mut hanging = Hanging::nothing();
    let mut meter = Meter::default();

    let opened = Instant::now();
    let mut stepped = opened;
    // The last frame with new water.
    let mut watered = None;
    // When the next frame is due; `None` while nothing moves.
    let mut due = Some(stepped);
    // Glow and blur show what the frame before left, so the last frame before a
    // rest is drawn twice.
    let mut caught_up = false;
    loop {
        let (input, events, wall) = {
            let mut mailbox = shared.lock();
            loop {
                if mailbox.stop {
                    return Ok(());
                }
                let now = Instant::now();
                if mailbox.fresh {
                    // Something changed: draw soon, but never faster than usual. The
                    // interface shows what it moved in its next frame, and so should
                    // this. Those may come a little early.
                    let input = &mailbox.input;
                    let soon = if sim.moves_front(input, &mailbox.glass) {
                        let early = if images { 1.0 } else { 0.7 };
                        stepped + tick(input, images).mul_f32(early)
                    } else {
                        stepped + interval(input, sim.lively(), images)
                    };
                    due = Some(due.map_or(soon, |at| at.min(soon)));
                }
                match due {
                    Some(at) if at <= now => break,
                    Some(at) => {
                        let waited = shared.wake.wait_timeout(mailbox, at - now);
                        mailbox = waited.unwrap_or_else(PoisonError::into_inner).0;
                    }
                    None => {
                        let woken = shared.wake.wait(mailbox);
                        mailbox = woken.unwrap_or_else(PoisonError::into_inner);
                    }
                }
            }
            let passing = |event: &SceneEvent| {
                matches!(event, SceneEvent::Pointer { .. } | SceneEvent::PointerLeft)
            };
            let same = !sim.moves_water(&mailbox.input)
                && mailbox.wall.is_none()
                && mailbox.events.iter().all(passing);
            caught_up &= !std::mem::take(&mut mailbox.fresh) || same;
            sim.set_glass(&mailbox.glass);
            (
                mailbox.input,
                std::mem::take(&mut mailbox.events),
                mailbox.wall.take(),
            )
        };

        let now = Instant::now();
        let dt = now.saturating_duration_since(stepped).as_secs_f32();
        let was_due = due.unwrap_or(now);
        stepped = now;
        if let Some(wall) = wall {
            hanging.hang(wall, &mut renderer, now);
            sim.wall_changed();
        }
        caught_up &= !hanging.turn(&mut renderer, now);
        sim.update(input);
        for event in events {
            sim.event(event);
        }
        sim.step(dt, now);

        let resting = sim.resting();
        let usual = interval(&input, sim.lively(), images);
        let still = if resting {
            // Things go on in front of frozen water. A clock that runs can't.
            caught_up && input.clock.state != ClockState::Running
        } else {
            let nearly = now + tick(&input, images) / 2;
            watered.is_some_and(|at| nearly < at + usual)
        };
        let pace = pace(&input, &sim, images);
        let hidden = shared.lock().hidden(opened, now);
        if !hidden && screen.present(&gpu, &mut renderer, &sim, still, shared) {
            shared.lock().drew = true;
            meter.count(now);
            // Counting from when this frame was due keeps an even rhythm.
            let on_time = now.saturating_duration_since(was_due) < pace;
            let base = if on_time { was_due } else { now };
            if !still {
                watered = Some(base);
            }
            let next = if resting && !caught_up {
                caught_up = true;
                Some(now)
            } else {
                caught_up &= resting;
                next_frame(&sim, now)
            };
            let water = watered.filter(|_| !resting).map(|at| at + usual);
            let soonest = water.map_or(base + pace, |at| at.min(base + pace));
            due = next.map(|at| at.max(soonest));
            // An animated background changes along with moving water.
            if let Some(at) = hanging.turns_at.filter(|_| resting) {
                due = Some(due.map_or(at, |due| due.min(at)));
            }
        } else {
            due = Some(now + Duration::from_millis(250));
        }
    }
}

/// When something will have changed next.
fn next_frame(sim: &Simulation, now: Instant) -> Option<Instant> {
    if !sim.resting() || sim.front_moves() || sim.song.flows() {
        return Some(now);
    }
    // Only the digits still change, once a second, and how far the song is.
    let clock = sim.input.clock;
    let digits = (clock.state == ClockState::Running).then(|| {
        let left = clock.remaining(now);
        now + Duration::from_nanos(u64::from(left.subsec_nanos()) + 1_000_000)
    });
    let plays = sim.input.song.is_some_and(|song| song.playing && song.playhead.is_some());
    digits.or(plays.then(|| now + Duration::from_secs(1)))
}

/// How far apart frames are.
fn pace(input: &SceneInput, sim: &Simulation, images: bool) -> Duration {
    let usual = interval(input, sim.lively(), images);
    if sim.front_moves() {
        return usual.min(tick(input, images));
    }
    if sim.resting() && !sim.lively() {
        // There's only the song, and that takes its time.
        let calm = SceneInput {
            calm: 1.0,
            ..*input
        };
        return usual.max(interval(&calm, false, images));
    }
    usual
}

/// How far apart those with new water are.
fn interval(input: &SceneInput, lively: bool, images: bool) -> Duration {
    let [quick, steady, quiet]: [f32; 3] = match input.quality {
        Quality::High => [60.0, 30.0, 20.0],
        Quality::Balanced => [40.0, 24.0, 15.0],
        Quality::Saver => [24.0, 15.0, 10.0],
    };
    // Behind other pages it's a blur.
    let on_the_timer = input.calm < 0.5;
    let fps = match (input.active, lively) {
        (true, true) => quick,
        (true, false) if on_the_timer => steady,
        (false, true) => steady,
        _ => quiet,
    };
    Duration::from_secs_f32(1.0 / fps).max(tick(input, images))
}

/// From one frame of the display to the next.
fn tick(input: &SceneInput, images: bool) -> Duration {
    // Copying images back from the GPU is the expensive part of that route.
    let fps = if images { 30.0 } else { input.refresh.clamp(30.0, 240.0) };
    Duration::from_secs_f32(1.0 / fps)
}

/// Asks the system to wake this thread on time instead of batching its timers.
fn smooth_scheduling() {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
        unsafe {
            pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
        }
    }
}

/// Prints the frame rate when `ENKI_DEBUG_FPS` is set.
#[derive(Default)]
struct Meter {
    frames: u32,
    since: Option<Instant>,
}

impl Meter {
    fn count(&mut self, now: Instant) {
        if !cfg!(debug_assertions) || std::env::var_os("ENKI_DEBUG_FPS").is_none() {
            return;
        }
        self.frames += 1;
        let since = *self.since.get_or_insert(now);
        let elapsed = now.saturating_duration_since(since).as_secs_f32();
        if elapsed >= 2.0 {
            let spent = since.elapsed().as_secs_f32();
            eprintln!("enki debug: water at {:.1} fps", self.frames as f32 / spent);
            self.frames = 0;
            self.since = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{media::Playhead, scene::Clock};

    #[test]
    fn frozen_water_needs_no_frames() {
        let mut input = SceneInput::default();
        input.clock.state = ClockState::Paused;
        input.clock.remaining = Duration::from_secs(600);
        input.reduce_motion = true;
        let mut sim = Simulation::new(input);
        sim.step(0.016, input.now);
        assert_eq!(next_frame(&sim, input.now), None);

        // With motion off a running clock still changes every second.
        let ends_at = input.now + Duration::from_millis(600_250);
        sim.update(SceneInput {
            clock: Clock {
                state: ClockState::Running,
                ends_at: Some(ends_at),
                ..input.clock
            },
            ..input
        });
        sim.step(0.016, input.now);
        let wait = next_frame(&sim, input.now).expect("a frame") - input.now;
        assert!(wait > Duration::from_millis(240) && wait < Duration::from_millis(270));
    }

    #[test]
    fn music_goes_on_over_frozen_water() {
        let mut input = SceneInput::default();
        input.clock.state = ClockState::Paused;
        input.clock.remaining = Duration::from_secs(600);
        let play = |playing: bool| {
            Some(SongBox {
                playing,
                playhead: Some(Playhead::new(20.0, 200.0, playing, input.now)),
                held: None,
            })
        };
        let after = |song: Option<SongBox>, reduce_motion: bool| {
            let input = SceneInput {
                song,
                reduce_motion,
                ..input
            };
            let mut sim = Simulation::new(input);
            for _ in 0..1200 {
                sim.step(1.0 / 60.0, input.now);
            }
            assert!(sim.resting());
            let slow = pace(&input, &sim, false) > interval(&input, false, false);
            (next_frame(&sim, input.now).map(|at| at - input.now), slow)
        };
        assert_eq!(after(play(true), false), (Some(Duration::ZERO), true));
        assert_eq!(after(play(false), false).0, None);
        assert_eq!(after(None, false).0, None);
        assert_eq!(after(play(true), true).0, Some(Duration::from_secs(1)));
    }

    #[test]
    fn hidden_windows_get_no_frames() {
        let opened = Instant::now();
        let later = opened + PATIENCE * 2;
        let mut mailbox = Mailbox {
            input: SceneInput::default(),
            glass: Vec::new(),
            events: Vec::new(),
            wall: None,
            fresh: false,
            stop: false,
            failed: false,
            drew: true,
            image: None,
            seen: false,
            waiting: None,
        };
        // Opened behind other windows.
        assert!(!mailbox.hidden(opened, opened));
        assert!(mailbox.hidden(opened, later));
        mailbox.seen = true;
        assert!(!mailbox.hidden(opened, later));
        // Finished images that aren't painted.
        mailbox.waiting = Some(later);
        assert!(!mailbox.hidden(opened, later + PATIENCE / 2));
        assert!(mailbox.hidden(opened, later + PATIENCE * 2));
    }

    #[test]
    fn frames_go_where_they_are_seen() {
        let front = SceneInput {
            active: true,
            calm: 0.0,
            ..Default::default()
        };
        let back = SceneInput {
            active: false,
            ..front
        };
        let behind = SceneInput { calm: 1.0, ..front };
        assert!(interval(&front, true, false) < interval(&front, false, false));
        assert!(interval(&front, false, false) < interval(&back, false, false));
        assert!(interval(&front, false, false) < interval(&behind, false, false));
        assert!(interval(&front, true, false) < interval(&front, true, true));

        // What moves in front of the water goes along with the interface, however few
        // frames that takes.
        let thrifty = SceneInput {
            quality: Quality::Saver,
            refresh: 120.0,
            nav: Some(NavBox {
                center_x: 44.0,
                center_y: 360.0,
                current: 0,
                hovered: None,
            }),
            ..back
        };
        let mut sim = Simulation::new(thrifty);
        sim.step(0.016, thrifty.now);
        assert!(sim.front_moves(), "the bar is coming in");
        assert_eq!(pace(&thrifty, &sim, false), Duration::from_secs_f32(1.0 / 120.0));
        assert_eq!(pace(&thrifty, &sim, true), tick(&thrifty, true));
    }
}
