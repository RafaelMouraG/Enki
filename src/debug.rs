//! Development driver: plays a small script against a window and saves screenshots
//! of it. Debug builds only.
//!
//! `ENKI_DEBUG_SCRIPT="wait 800; page tasks; shot /tmp/tasks.png; quit"` or
//! `ENKI_DEBUG_SCRIPT=@file` with one command per line. Commands:
//!
//! - `wait <ms>`, `quit`
//! - `page timer|tasks|stats|wrapped|settings[:section]`
//! - `move x y`, `down`, `up`, `click x y`, `drag x0 y0 x1 y1 <ms>`, `leave` (macOS)
//! - `scroll <pixels>` (down, where the pointer is; macOS)
//! - `key <keystroke>` (`key cmd-b`), `type <text>`
//! - `size w h`, `mini` (toggles the mini window), `windows` (counts them)
//! - `at mini`, `at main` (which window what comes next is for; the main one at first)
//! - `park` (moves the window almost off the screen; it still renders)
//! - `elapsed <seconds>` (fast-forwards the running timer)
//! - `shot <png>`
//! - `rec <dir> <fps> <ms>` (keeps filming while the next commands run; frames
//!   are numbered by when they were taken, so a missing number is a late one)
//!
//! `ENKI_DEBUG_QUIET=1` keeps the app from taking the keyboard focus. With
//! `ENKI_DEBUG_UNSEEN=1` scripts also work while the window is covered or the
//! screen is locked (macOS).

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, AsyncApp, Keystroke, Modifiers, Pixels,
    Point, Window,
};

use crate::{
    native::{self, Pointer},
    state::{self, Page, SettingsSection},
};

/// `ENKI_DEBUG_SCENE="out.png key=value…"` draws the water scene into a file
/// without opening a window. Keys: `w h scale minutes total state=idle|run|pause
/// rest accent=<hex> light image=<path> dim settle calm pointer nodigits
/// beads=<done> goal until glass nav=<page> hover=<page> navx navy`. With `from=<page>
/// ago=<ms>` the bar is on its way, and `film="0:0,900:1,…"` writes raw frames of it
/// to the standard output, from then on on which page.
pub fn render_scene() -> bool {
    use crate::scene::{
        gpu::{Backdrop, Gpu, Offscreen, Renderer},
        sim::Simulation,
        BeadsBox, Clock, ClockState, Day, DigitsBox, Look, SceneEvent, SceneInput,
    };
    use std::time::Instant;

    let Ok(spec) = std::env::var("ENKI_DEBUG_SCENE") else {
        return false;
    };
    let mut shots = spec.split(';').map(str::trim).filter(|s| !s.is_empty());
    let Some(gpu) = Gpu::get() else {
        eprintln!("enki debug: no GPU");
        return true;
    };
    let mut renderer = Renderer::new(gpu.clone(), Offscreen::FORMAT);
    shots.by_ref().for_each(|shot| {
        let mut words = shot.split_whitespace();
        let out = words.next().unwrap_or("scene.png");
        let options: std::collections::HashMap<&str, &str> = words
            .map(|word| word.split_once('=').unwrap_or((word, "1")))
            .collect();
        let number = |key: &str, default: f32| {
            options
                .get(key)
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        let (w, h, scale) = (number("w", 1080.), number("h", 720.), number("scale", 2.));
        let light = options.contains_key("light");
        let accent = options
            .get("accent")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .unwrap_or(0x5b9cf0);
        let scrim = if light { 0xffffff } else { 0x0b0e11 };
        let minutes = |m: f32| Duration::from_secs_f32(m * 60.);
        let mut now = Instant::now();
        let state = match options.get("state") {
            Some(&"run") => ClockState::Running,
            Some(&"pause") => ClockState::Paused,
            _ => ClockState::Idle,
        };
        let left = minutes(number("minutes", 25.));
        let settle = number("settle", 6.);
        let mut input = SceneInput {
            width: w,
            height: h,
            scale,
            now,
            look: Look::new(
                gpui::rgb(accent).into(),
                !light,
                gpui::rgb(scrim).into(),
                number("dim", 60.) / 100.,
            ),
            clock: Clock {
                rest: options.contains_key("rest"),
                state,
                remaining: left,
                ends_at: (state == ClockState::Running)
                    .then(|| now + left + Duration::from_secs_f32(settle)),
                total: minutes(number("total", 25.)),
                focus_total: minutes(25.),
            },
            digits: (!options.contains_key("nodigits")).then_some(DigitsBox {
                center_x: number("cx", 670.),
                center_y: number("cy", h * 0.40),
                cap_height: number("cap", 158.),
                live: false,
            }),
            gauge: options
                .contains_key("gauge")
                .then_some(crate::scene::GaugeBox {
                    x: w - 68.,
                    grabbed: false,
                    held: false,
                }),
            beads: options.contains_key("beads").then(|| BeadsBox {
                center_x: number("cx", 670.),
                center_y: h - number("floor", 34.),
                step: number("step", 24.),
                radius: number("radius", 6.5),
                day: Day {
                    done: number("beads", 0.) as u32,
                    goal: number("goal", 8.) as u32,
                    until_rest: number("until", 4.) as u32,
                    set: 4,
                },
            }),
            calm: number("calm", 0.),
            ..SceneInput::default()
        };
        input.reduce_motion = options.contains_key("still");
        let mut image = None;
        if let Some(path) = options.get("image") {
            match image::open(path) {
                Ok(picture) => {
                    let mut rgba = picture.into_rgba8();
                    for px in rgba.as_chunks_mut::<4>().0 {
                        px.swap(0, 2);
                    }
                    image = Some(rgba);
                }
                Err(err) => eprintln!("enki debug: {path}: {err}"),
            }
        }
        renderer.set_backdrop(match &image {
            Some(i) => Backdrop::Image {
                bgra: i.as_raw(),
                width: i.width(),
                height: i.height(),
            },
            None => Backdrop::Plain,
        });
        let mut sim = Simulation::new(input);
        if options.contains_key("glass") {
            sim.set_glass(&sample_glass(w));
        }
        let frames = (settle * 60.) as u32;
        // `nav=2 from=0 ago=120`: on its way from one page to another.
        let ago = (number("ago", 9000.) * 0.06) as u32;
        for frame in 0..frames {
            now += Duration::from_micros(16_667);
            if options.contains_key("nav") {
                let item = if frame + ago < frames { "from" } else { "nav" };
                sim.input.nav = Some(crate::scene::nav::NavBox {
                    center_x: number("navx", 46.),
                    center_y: number("navy", (h + 52.) / 2.),
                    current: number(item, 0.) as usize,
                    hovered: options.contains_key("hover").then(|| number("hover", 0.) as usize),
                });
            }
            if frame + 24 == frames && options.contains_key("splash") {
                sim.event(SceneEvent::Press { x: 470., y: 90. });
            }
            sim.step(1. / 60., now);
        }
        let target = Offscreen::new(&gpu, (w * scale) as u32, (h * scale) as u32);
        // 60 frames per second.
        if let Some(cuts) = options.get("film") {
            use std::io::Write as _;
            let cuts: Vec<(f32, usize)> = cuts
                .split(',')
                .filter_map(|cut| cut.split_once(':'))
                .filter_map(|(at, item)| Some((at.parse().ok()?, item.parse().ok()?)))
                .collect();
            let length = cuts.last().map_or(0., |cut| cut.0);
            let mut out = std::io::stdout().lock();
            for frame in 0..(length * 0.06) as u32 {
                let at = frame as f32 / 0.06;
                let item = cuts.iter().rfind(|cut| cut.0 <= at).map_or(0, |cut| cut.1);
                if let Some(nav) = &mut sim.input.nav {
                    nav.current = item;
                }
                now += Duration::from_micros(16_667);
                sim.step(1. / 60., now);
                if let Some(pixels) = target.render(&mut renderer, &sim, false) {
                    out.write_all(&pixels).ok();
                }
            }
            return;
        }
        // Warm up, then time a few frames for the cost of one.
        target.render(&mut renderer, &sim, false);
        let started = Instant::now();
        for _ in 0..5 {
            target.render(&mut renderer, &sim, false);
        }
        let cost = started.elapsed().as_secs_f32() * 200.;
        if let Some(mut pixels) = target.render(&mut renderer, &sim, false) {
            for px in pixels.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let (width, height) = target.size();
            match image::RgbaImage::from_raw(width, height, pixels).map(|i| i.save(out)) {
                Some(Ok(())) => eprintln!("enki debug: {out} ({cost:.1} ms/frame with readback)"),
                other => eprintln!("enki debug: {out}: {other:?}"),
            }
        }
    });
    true
}

/// Panes about where the interface has them.
fn sample_glass(w: f32) -> Vec<crate::scene::glass::Pane> {
    use crate::scene::glass::{Cut, Pane};
    let (cx, y) = (w / 2., 380.);
    let menu = Pane::new([w - 330., 128., 290., 150.], 18., Cut::Menu);
    vec![
        Pane::new([cx - 104., y + 14., 48., 48.], 24., Cut::Control),
        Pane::new([cx - 38., y, 76., 76.], 38., Cut::Control),
        Pane::new([cx + 56., y + 14., 48., 48.], 24., Cut::Control).lifted(1.),
        Pane::new([cx - 143., y + 100., 286., 30.], 15., Cut::Panel),
        Pane::new([cx - 180., y + 140., 360., 60.], 20., Cut::Panel),
        Pane::new([cx - 150., 8., 300., 36.], 18., Cut::Panel),
        menu.joined([w - 160., 86., 110., 34.], 17., 24.),
    ]
}

pub fn quiet() -> bool {
    std::env::var_os("ENKI_DEBUG_QUIET").is_some()
}

fn unseen() -> bool {
    std::env::var_os("ENKI_DEBUG_UNSEEN").is_some()
}

pub fn run_script(cx: &mut App) {
    let Ok(script) = std::env::var("ENKI_DEBUG_SCRIPT") else {
        return;
    };
    let script = match script.strip_prefix('@') {
        Some(file) => std::fs::read_to_string(file).unwrap_or_default(),
        None => script,
    };
    let commands: Vec<String> = script
        .split([';', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect();
    if unseen() {
        native::pretend_seen();
        cx.spawn(async move |cx: &mut AsyncApp| loop {
            pause(cx, 16).await;
            let mut target = None;
            with_window(cx, |window, _| target = native::pointer_target(window));
            if let Some(target) = target {
                native::draw_unseen(target);
            }
        })
        .detach();
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut pointer = point(px(0.), px(0.));
        // Opening the window takes a while on a busy machine.
        for _ in 0..500 {
            if current_window(cx).is_some() {
                break;
            }
            pause(cx, 20).await;
        }
        for command in commands {
            run(&command, &mut pointer, cx).await;
        }
    })
    .detach();
}

async fn pause(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

/// The script is at the mini window.
static AT_MINI: AtomicBool = AtomicBool::new(false);

fn current_window(cx: &AsyncApp) -> Option<AnyWindowHandle> {
    let handle = |cx: &mut App| {
        if AT_MINI.load(Ordering::Relaxed) {
            crate::mini_window_handle(cx)
        } else {
            crate::main_window_handle(cx)
        }
    };
    cx.update(handle).ok().flatten()
}

fn with_window(cx: &mut AsyncApp, f: impl FnOnce(&mut Window, &mut App)) {
    if let Some(handle) = current_window(cx) {
        cx.update_window(handle, |_, window, cx| f(window, cx)).ok();
    }
}

/// Goes through the platform's own event handlers. The window isn't borrowed
/// while the event runs, as with real input.
fn send(cx: &mut AsyncApp, kind: Pointer, at: Point<Pixels>) {
    if let Some(target) = target(cx) {
        native::send_pointer(target, kind, at);
    }
}

fn target(cx: &mut AsyncApp) -> Option<usize> {
    let mut target = None;
    with_window(cx, |window, _| target = native::pointer_target(window));
    target
}

async fn run(command: &str, pointer: &mut Point<Pixels>, cx: &mut AsyncApp) {
    let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
    let rest = rest.trim();
    let numbers: Vec<f32> = rest
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    let number = |ix: usize| numbers.get(ix).copied().unwrap_or(0.);
    let at = |ix: usize| point(px(number(ix)), px(number(ix + 1)));

    match name {
        "wait" => pause(cx, number(0) as u64).await,
        "quit" => {
            cx.update(|cx| cx.quit()).ok();
        }
        "page" => {
            let page = parse_page(rest);
            cx.update(|cx| state::model(cx).update(cx, |m, cx| m.navigate(page, cx)))
                .ok();
        }
        "move" => {
            *pointer = at(0);
            send(cx, Pointer::Move, *pointer);
        }
        "down" => send(cx, Pointer::Down, *pointer),
        "up" => send(cx, Pointer::Up, *pointer),
        "leave" => send(cx, Pointer::Leave, *pointer),
        "click" => {
            *pointer = at(0);
            send(cx, Pointer::Move, *pointer);
            pause(cx, 60).await;
            send(cx, Pointer::Down, *pointer);
            pause(cx, 50).await;
            send(cx, Pointer::Up, *pointer);
        }
        "drag" => {
            let (from, to) = (at(0), at(2));
            let steps = (number(4) / 16.).max(2.) as usize;
            send(cx, Pointer::Move, from);
            send(cx, Pointer::Down, from);
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let p = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
                send(cx, Pointer::Drag, p);
                pause(cx, 16).await;
            }
            send(cx, Pointer::Up, to);
            *pointer = to;
        }
        "scroll" => {
            if let Some(target) = target(cx) {
                native::send_scroll(target, *pointer, number(0));
            }
        }
        "key" => {
            if let Ok(keystroke) = Keystroke::parse(rest) {
                with_window(cx, |window, cx| {
                    window.dispatch_keystroke(keystroke, cx);
                });
            }
        }
        "type" => {
            for ch in rest.chars() {
                let keystroke = Keystroke {
                    modifiers: Modifiers::default(),
                    key: ch.to_lowercase().to_string(),
                    key_char: Some(ch.to_string()),
                };
                with_window(cx, |window, cx| {
                    window.dispatch_keystroke(keystroke, cx);
                });
                pause(cx, 12).await;
            }
        }
        "size" => {
            let to = size(px(number(0)), px(number(1)));
            with_window(cx, |window, _| window.resize(to));
        }
        "windows" => {
            let count = cx.update(|cx| cx.windows().len()).unwrap_or(0);
            eprintln!("enki debug: {count} open");
        }
        "park" => with_window(cx, |window, _| native::park_window(window)),
        "mini" => {
            cx.update(crate::toggle_mini_window).ok();
        }
        "at" => AT_MINI.store(rest == "mini", Ordering::Relaxed),
        "elapsed" => {
            let seconds = number(0) as u64;
            cx.update(|cx| {
                state::model(cx).update(cx, |m, cx| m.debug_fast_forward(seconds, cx));
            })
            .ok();
        }
        "shot" => {
            if unseen() {
                // The last frame of a window nobody sees only reaches the
                // screen when another one follows.
                with_window(cx, |window, _| window.refresh());
                pause(cx, 60).await;
            }
            with_window(cx, |window, _| shoot(window, rest));
        }
        "rec" => {
            let mut words = rest.split_whitespace();
            let dir = words.next().unwrap_or_default().to_string();
            let fps: f32 = words.next().and_then(|w| w.parse().ok()).unwrap_or(20.);
            let ms: f32 = words.next().and_then(|w| w.parse().ok()).unwrap_or(2000.);
            std::fs::create_dir_all(&dir).ok();
            cx.spawn(async move |cx| film(cx, &dir, fps, ms).await)
                .detach();
        }
        other => eprintln!("enki debug: unknown command {other:?}"),
    }
}

async fn film(cx: &mut AsyncApp, dir: &str, fps: f32, ms: f32) {
    let mut window = None;
    with_window(cx, |main, _| window = native::window_number(main));
    let Some(window) = window else {
        eprintln!("enki debug: can't film here");
        return;
    };
    let started = std::time::Instant::now();
    let mut taken = None;
    loop {
        let frame = (started.elapsed().as_secs_f32() * fps) as u32;
        if frame as f32 >= ms / 1000. * fps {
            break;
        }
        if taken.replace(frame) == Some(frame) {
            cx.background_executor().timer(Duration::from_millis(2)).await;
            continue;
        }
        let path = format!("{dir}/{frame:05}.jpg");
        cx.background_executor()
            .spawn(async move {
                let picture = native::capture_window(window, false)?;
                let picture = image::DynamicImage::ImageRgba8(picture).into_rgb8();
                let file = std::fs::File::create(path).ok()?;
                image::codecs::jpeg::JpegEncoder::new_with_quality(file, 93)
                    .encode_image(&picture)
                    .ok()
            })
            .detach();
        let next = Duration::from_secs_f32((frame + 1) as f32 / fps);
        let left = next.saturating_sub(started.elapsed());
        cx.background_executor().timer(left).await;
    }
}

fn shoot(window: &Window, path: &str) {
    match native::window_number(window).and_then(|n| native::capture_window(n, true)) {
        Some(image) => match image.save(Path::new(path)) {
            Ok(()) => eprintln!("enki debug: {}x{} {path}", image.width(), image.height()),
            Err(err) => eprintln!("enki debug: {path}: {err}"),
        },
        None => eprintln!("enki debug: capture unavailable"),
    }
}

pub fn parse_page(page: &str) -> Page {
    let (page, sub) = page.split_once(':').unwrap_or((page, ""));
    let section = SettingsSection::ALL
        .into_iter()
        .find(|s| s.label().eq_ignore_ascii_case(sub))
        .unwrap_or(SettingsSection::General);
    match page {
        "tasks" => Page::Tasks,
        "stats" => Page::Stats,
        "wrapped" => Page::Wrapped,
        "settings" => Page::Settings(section),
        _ => Page::Timer,
    }
}
