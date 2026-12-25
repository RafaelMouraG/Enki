//! Ties a window to its water scene: tells the scene what the timer is doing
//! and where the interface left room for the digits, and passes on the pointer.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    canvas, div, point, prelude::*, px, Animation, AnimationExt as _, AnyElement, Context,
    DispatchPhase, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, Pixels, Point,
    RenderImage, Task, Window, WindowId,
};

use crate::{
    native::{self, SceneLayer},
    scene::{self, BeadsBox, Day, DigitsBox, Look, Output, SceneEvent, SceneInput, Stage, Wall},
    state::{self, Enki},
    theme::{display_font, Theme},
};

/// A window, its scene, and where that starts in there.
type Behind = (WindowId, Weak<Stage>, Point<Pixels>);

thread_local! {
    /// The scene of the window whose frame it is, for everything made of glass to
    /// find while it's painted.
    static BEHIND: RefCell<Option<Behind>> = const { RefCell::new(None) };
}

/// The scene behind a window that's being painted, and where it starts in there.
pub fn behind(window: &Window) -> Option<(Rc<Stage>, Point<Pixels>)> {
    BEHIND.with_borrow(|behind| {
        let (id, stage, offset) = behind.as_ref()?;
        (*id == window.window_handle().window_id()).then_some((stage.upgrade()?, *offset))
    })
}

/// Painting frames through GPUI copies them, so those are kept a bit smaller.
const IMAGE_SCALE: f32 = 1.5;

/// A window's side of the scene. Keep one per view.
#[derive(Default)]
pub struct Water {
    stage: Option<Rc<Stage>>,
    layer: Option<SceneLayer>,
    /// The latest frame, where GPUI paints them.
    image: Option<Arc<RenderImage>>,
    size: (f32, f32),
    resized_at: Option<Instant>,
    window_x: Option<Pixels>,
    finished: Option<u32>,
    _pump: Option<Task<()>>,
}

/// What a frame needs to place things in the scene.
#[derive(Clone)]
pub struct Tide {
    pub stage: Rc<Stage>,
    /// Where the scene starts inside the window (the shadow around it on Linux).
    pub offset: Point<Pixels>,
    /// The window is being resized.
    pub live: bool,
    /// The scene hasn't shown anything yet.
    pub dry: bool,
}

impl Water {
    /// Starts a frame, creating the scene if needed. Call it after
    /// `native::glass_begin`, which provides the layer to draw into.
    #[allow(clippy::too_many_arguments)]
    pub fn begin<V: 'static>(
        &mut self,
        access: fn(&mut V) -> &mut Water,
        mut input: SceneInput,
        wall: Wall,
        finished: u32,
        offset: Point<Pixels>,
        window: &Window,
        cx: &mut Context<V>,
    ) -> Tide {
        let layer = native::scene_layer(window);
        if layer.is_none() {
            input.scale = input.scale.min(IMAGE_SCALE);
        }
        let now = Instant::now();
        if self.size != (input.width, input.height) {
            self.size = (input.width, input.height);
            self.resized_at = Some(now);
        }
        let live = self
            .resized_at
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(120));

        let current = self.stage.clone().filter(|_| self.layer == layer);
        let stage = current.unwrap_or_else(|| {
            let output = match layer {
                Some(layer) => Output::Layer(layer),
                None => Output::Images,
            };
            let stage = Rc::new(Stage::new(output, input));
            self.stage = Some(stage.clone());
            self.layer = layer;
            self.watch(access, layer, cx);
            stage
        });
        stage.begin(input);
        let here = (window.window_handle().window_id(), Rc::downgrade(&stage), offset);
        BEHIND.set(Some(here));
        stage.set_wall(wall);
        if self.finished.replace(finished).is_some_and(|n| n != finished) {
            stage.send(SceneEvent::Finished);
        }
        Tide {
            dry: !stage.drew(),
            stage,
            offset,
            live,
        }
    }

    /// Ends the scene (it was turned off).
    pub fn drain<V: 'static>(&mut self, cx: &mut Context<V>) {
        if let Some(image) = self.image.take() {
            cx.drop_image(image, None);
        }
        *self = Self::default();
    }

    pub fn image(&self) -> Option<&Arc<RenderImage>> {
        self.image.as_ref()
    }

    /// Call when the window moved; the water keeps going for a moment.
    pub fn window_moved(&mut self, window: &Window) {
        let x = window.bounds().origin.x;
        if let (Some(before), Some(stage)) = (self.window_x.replace(x), &self.stage) {
            let dx = f32::from(before - x);
            if dx != 0. {
                stage.send(SceneEvent::Slosh { dx });
            }
        }
    }

    /// Collects finished frames, and notices when the scene gives up.
    fn watch<V: 'static>(
        &mut self,
        access: fn(&mut V) -> &mut Water,
        layer: Option<SceneLayer>,
        cx: &mut Context<V>,
    ) {
        let mut dry = true;
        let mut unseen = layer;
        self._pump = Some(cx.spawn(async move |view, cx| loop {
            let pause = Duration::from_millis(match unseen {
                _ if layer.is_none() || dry => 12,
                Some(_) => 150,
                None => 700,
            });
            cx.background_executor().timer(pause).await;
            let going = view.update(cx, |view, cx| {
                let water = access(view);
                let Some(stage) = water.stage.clone() else {
                    return false;
                };
                if stage.failed() {
                    scene::give_up();
                    water.drain(cx);
                    // Not now: the model may be the one updating this view.
                    cx.defer(|cx| state::model(cx).update(cx, |m, cx| m.apply_theme(cx)));
                    return false;
                }
                if dry && stage.drew() {
                    dry = false;
                    cx.notify();
                }
                if unseen.is_some_and(native::layer_visible) {
                    unseen = None;
                    stage.set_seen();
                }
                if let Some(image) = stage.take_image() {
                    if let Some(old) = water.image.replace(image) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                }
                true
            });
            if !going.unwrap_or(false) {
                break;
            }
        }));
    }
}

impl Tide {
    /// Reserves room for the clock; the scene draws the digits there. Should its
    /// first frame take long, plain ones stand in.
    pub fn digits(&self, text: &str, cap_height: f32, theme: &Theme) -> AnyElement {
        let tide = self.clone();
        let place = canvas(
            |_, _, _| {},
            move |bounds, _, _, _| {
                let center = bounds.center() - tide.offset;
                tide.stage.place_digits(DigitsBox {
                    center_x: center.x.into(),
                    center_y: center.y.into(),
                    cap_height,
                    live: tide.live,
                });
            },
        )
        .size_full();
        if !self.dry {
            return place.into_any_element();
        }
        let size = px(cap_height / scene::CAP_HEIGHT);
        let stand_in = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .font(display_font())
            .text_size(size)
            .line_height(size)
            .text_color(theme.text)
            .children(text.chars().map(|ch| {
                let advance = scene::advance(ch);
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size * advance)
                    .child(ch.to_string())
            }))
            .with_animation(
                "dry-clock",
                Animation::new(Duration::from_millis(900)),
                // Usually the water is there before this shows.
                |el, t| el.opacity((t * 3. - 2.).max(0.)),
            );
        div()
            .relative()
            .size_full()
            .child(place)
            .child(stand_in)
            .into_any_element()
    }

    /// Reserves room for the day's beads; the scene lays them there.
    pub fn beads(&self, day: Day, step: f32, radius: f32) -> AnyElement {
        let tide = self.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, _, _| {
                let center = bounds.center() - tide.offset;
                tide.stage.place_beads(BeadsBox {
                    center_x: center.x.into(),
                    center_y: center.y.into(),
                    step,
                    radius,
                    day,
                });
            },
        )
        .size_full()
        .into_any_element()
    }

    /// Lets the water feel the pointer inside this element's parent.
    pub fn pointer(&self) -> AnyElement {
        let tide = self.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let at = {
                    let offset = tide.offset;
                    move |p: Point<Pixels>| {
                        let p = p - offset;
                        (f32::from(p.x), f32::from(p.y))
                    }
                };
                let stage = tide.stage.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, _| {
                    if phase == DispatchPhase::Capture {
                        let (x, y) = at(e.position);
                        stage.send(SceneEvent::Pointer { x, y });
                    }
                });
                let stage = tide.stage.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, _| {
                    if phase == DispatchPhase::Capture {
                        stage.send(SceneEvent::PointerLeft);
                    }
                });
                let stage = tide.stage.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, _| {
                    if phase == DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && bounds.contains(&e.position)
                    {
                        let (x, y) = at(e.position);
                        stage.send(SceneEvent::Press { x, y });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Paint this last: it hands the described frame to the scene.
    pub fn commit(&self) -> AnyElement {
        let stage = self.stage.clone();
        canvas(|_, _, _| {}, move |_, _, _, _| stage.commit())
            .absolute()
            .size(px(0.))
            .into_any_element()
    }
}

/// The scene for a window showing `enki`, before anything is placed in it.
pub fn describe(enki: &Enki, theme: &Theme, size: (f32, f32), window: &Window) -> SceneInput {
    let now = Instant::now();
    let accent = theme.phase_color(enki.timer.phase().is_break());
    let dim = f32::from(enki.settings.background_dim) / 100.0;
    SceneInput {
        width: size.0,
        height: size.1,
        scale: window.scale_factor(),
        now,
        look: Look::new(accent, theme.is_dark, theme.scrim, dim).playing(enki.song_colors),
        clock: enki.scene_clock(now),
        reduce_motion: theme.reduce_motion,
        active: window.is_window_active(),
        refresh: native::refresh_rate(window).unwrap_or(60.),
        quality: enki.settings.water_quality,
        ..SceneInput::default()
    }
}

/// The scene fills the whole window.
pub fn no_offset() -> Point<Pixels> {
    point(px(0.), px(0.))
}
