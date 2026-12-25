//! Menu bar (macOS) / system tray (Linux) item showing the remaining time.
//!
//! macOS uses an NSStatusItem through `tray-icon`. Linux uses the
//! StatusNotifierItem D-Bus protocol through `ksni`, which needs no GTK and is
//! shown by Ubuntu's built-in AppIndicator extension.

use crate::timer::Phase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Toggle,
    Skip,
    Reset,
    Show,
    Mini,
    Quit,
}

/// How many levels the drop in the icon can show.
const LEVELS: f32 = 16.;

/// What the item shows.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    label: Option<String>,
    running: bool,
    phase: Phase,
    /// Water left in the drop, out of [`LEVELS`].
    level: u32,
}

impl Shown {
    fn new(label: Option<String>, running: bool, phase: Phase, level: f32) -> Self {
        Self {
            label,
            running,
            phase,
            level: (level.clamp(0., 1.) * LEVELS).round() as u32,
        }
    }

    /// Started and not running.
    fn paused(&self) -> bool {
        !self.running && self.label.is_some()
    }

    fn icon(&self, size: u32, color: [u8; 3]) -> Vec<u8> {
        // Water moves a little whenever its level does.
        let phase = self.level as f32 * 1.9;
        let strength = if self.paused() { 0.6 } else { 1. };
        icon_rgba(size, color, self.level as f32 / LEVELS, phase, strength)
    }
}

/// The right half of the outline of a drop, from the bottom to the tip, in a
/// square of 24 units like the ones of the other icons.
fn half_drop() -> Vec<(f32, f32)> {
    let mut points: Vec<(f32, f32)> = (0..=10)
        .map(|ix| {
            let (sin, cos) = (std::f32::consts::FRAC_PI_2 * ix as f32 / 10.).sin_cos();
            (12. + 7. * sin, 15. + 7. * cos)
        })
        .collect();
    let curves = [
        [(19., 15.), (19., 13.), (18., 11.1), (16., 9.5)],
        [(16., 9.5), (14., 7.9), (12.5, 5.5), (12., 3.)],
    ];
    for [a, b, c, d] in curves {
        points.extend((1..=8).map(|ix| {
            let t = ix as f32 / 8.;
            let u = 1. - t;
            let mix = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d
            };
            (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
        }));
    }
    points
}

/// A drop holding water up to `level`, `size`×`size`, as straight RGBA with the
/// given color.
fn icon_rgba(size: u32, color: [u8; 3], level: f32, phase: f32, strength: f32) -> Vec<u8> {
    const STROKE: f32 = 1.75;
    let outline = half_drop();
    let unit = 24. / size as f32;
    // Calm when nearly full or nearly empty.
    let wave = 0.6 * (level * (1. - level) * 4.).sqrt();
    // The tip only fills up at the end: less than that is a speck.
    let surface = if level > 0.99 {
        0.
    } else {
        24. * (0.92 - 0.66 * level)
    };
    let coverage = |distance: f32| (0.5 - distance / unit).clamp(0., 1.);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = ((x as f32 + 0.5) * unit, (y as f32 + 0.5) * unit);
            // Both halves are the same.
            let folded = (12. + (px - 12.).abs(), py);
            let edge = outline
                .windows(2)
                .map(|ends| segment_distance(folded, ends[0], ends[1]))
                .fold(f32::MAX, f32::min);
            let inside = outline.windows(2).any(|ends| {
                let ((x0, y0), (x1, y1)) = (ends[0], ends[1]);
                let crosses = (y0 > py) != (y1 > py);
                crosses && folded.0 < x0 + (py - y0) * (x1 - x0) / (y1 - y0)
            });
            let distance = if inside { -edge } else { edge };
            let line = coverage(edge - STROKE / 2.);
            let top = surface + wave * ((px - 12.) * 0.62 + phase).sin();
            let water = coverage(distance).min(coverage(top - py));
            let alpha = line.max(water) * strength;
            out.extend_from_slice(&[color[0], color[1], color[2], (alpha * 255.0) as u8]);
        }
    }
    out
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let (apx, apy) = (p.0 - a.0, p.1 - a.1);
    let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
    (apx - abx * t).hypot(apy - aby * t)
}

fn toggle_label(running: bool, phase: Phase) -> String {
    match (running, phase) {
        (true, _) => "Pausar".into(),
        (false, Phase::Focus) => "Iniciar foco".into(),
        (false, _) => "Iniciar pausa".into(),
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use anyhow::Result;
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
        Icon, TrayIcon, TrayIconBuilder,
    };

    pub struct Tray {
        icon: TrayIcon,
        toggle: MenuItem,
        status: MenuItem,
        ids: Vec<(MenuId, TrayAction)>,
        last: Option<Shown>,
    }

    /// 18 points at 2x, black with transparency: a template the menu bar tints.
    const ICON: u32 = 36;

    fn draw(shown: &Shown) -> Result<Icon> {
        Ok(Icon::from_rgba(shown.icon(ICON, [0, 0, 0]), ICON, ICON)?)
    }

    impl Tray {
        pub fn new() -> Result<Self> {
            let toggle = MenuItem::new("Iniciar foco", true, None);
            let status = MenuItem::new("Enki", false, None);
            let skip = MenuItem::new("Pular fase", true, None);
            let reset = MenuItem::new("Reiniciar", true, None);
            let show = MenuItem::new("Abrir Enki", true, None);
            let mini = MenuItem::new("Modo mini", true, None);
            let quit = MenuItem::new("Sair do Enki", true, None);
            let menu = Menu::new();
            menu.append_items(&[
                &status,
                &PredefinedMenuItem::separator(),
                &toggle,
                &skip,
                &reset,
                &PredefinedMenuItem::separator(),
                &show,
                &mini,
                &PredefinedMenuItem::separator(),
                &quit,
            ])?;
            let ids = vec![
                (toggle.id().clone(), TrayAction::Toggle),
                (skip.id().clone(), TrayAction::Skip),
                (reset.id().clone(), TrayAction::Reset),
                (show.id().clone(), TrayAction::Show),
                (mini.id().clone(), TrayAction::Mini),
                (quit.id().clone(), TrayAction::Quit),
            ];
            let icon = TrayIconBuilder::new()
                .with_icon(draw(&Shown::new(None, false, Phase::Focus, 1.))?)
                .with_icon_as_template(true)
                .with_menu(Box::new(menu))
                .with_tooltip("Enki")
                .build()?;
            Ok(Self {
                icon,
                toggle,
                status,
                ids,
                last: None,
            })
        }

        pub fn poll(&self) -> Vec<TrayAction> {
            let mut actions = Vec::new();
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if let Some((_, action)) = self.ids.iter().find(|(id, _)| *id == event.id) {
                    actions.push(*action);
                }
            }
            actions
        }

        pub fn update(&mut self, label: Option<String>, running: bool, phase: Phase, level: f32) {
            let next = Shown::new(label, running, phase, level);
            if self.last.as_ref() == Some(&next) {
                return;
            }
            let look = |shown: &Shown| (shown.level, shown.paused());
            if self.last.as_ref().map(look) != Some(look(&next)) {
                if let Ok(icon) = draw(&next) {
                    self.icon.set_icon_with_as_template(Some(icon), true).ok();
                }
            }
            let Shown {
                label,
                running,
                phase,
                ..
            } = &next;
            // Leading space separates the text from the glyph in the menu bar.
            self.icon.set_title(label.as_ref().map(|l| format!(" {l}")));
            self.toggle.set_text(toggle_label(*running, *phase));
            self.status.set_text(match label {
                Some(l) => format!("{} · {l}", phase.label()),
                None => "Enki".into(),
            });
            self.last = Some(next);
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use anyhow::Result;
    use ksni::{blocking::TrayMethods, menu::StandardItem, MenuItem};
    use std::sync::mpsc;

    struct Sni {
        shown: Shown,
        tx: mpsc::Sender<TrayAction>,
    }

    impl Sni {
        fn item(&self, label: String, action: TrayAction) -> MenuItem<Self> {
            StandardItem {
                label,
                activate: Box::new(move |this: &mut Self| {
                    let _ = this.tx.send(action);
                }),
                ..Default::default()
            }
            .into()
        }
    }

    impl ksni::Tray for Sni {
        fn id(&self) -> String {
            "enki".into()
        }

        fn title(&self) -> String {
            match &self.shown.label {
                Some(l) => format!("Enki · {l}"),
                None => "Enki".into(),
            }
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            // ARGB32, network byte order. White reads well on the default dark panels.
            let size = 32;
            let rgba = self.shown.icon(size, [255, 255, 255]);
            let data = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[r, g, b, a]| [a, r, g, b])
                .collect();
            vec![ksni::Icon {
                width: size as i32,
                height: size as i32,
                data,
            }]
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: self.title(),
                description: self.shown.phase.label().into(),
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayAction::Show);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let Shown {
                label,
                running,
                phase,
                ..
            } = &self.shown;
            let status = match label {
                Some(l) => format!("{} · {l}", phase.label()),
                None => "Enki".into(),
            };
            vec![
                StandardItem {
                    label: status,
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                self.item(toggle_label(*running, *phase), TrayAction::Toggle),
                self.item("Pular fase".into(), TrayAction::Skip),
                self.item("Reiniciar".into(), TrayAction::Reset),
                MenuItem::Separator,
                self.item("Abrir Enki".into(), TrayAction::Show),
                self.item("Modo mini".into(), TrayAction::Mini),
                MenuItem::Separator,
                self.item("Sair do Enki".into(), TrayAction::Quit),
            ]
        }
    }

    pub struct Tray {
        handle: ksni::blocking::Handle<Sni>,
        rx: mpsc::Receiver<TrayAction>,
        last: Option<Shown>,
    }

    impl Tray {
        pub fn new() -> Result<Self> {
            let (tx, rx) = mpsc::channel();
            // Without a StatusNotifierWatcher yet (GNOME before the AppIndicator
            // extension loads), keep the service up and register once it appears.
            let handle = Sni {
                shown: Shown::new(None, false, Phase::Focus, 1.),
                tx,
            }
            .assume_sni_available(true)
            .spawn()?;
            Ok(Self {
                handle,
                rx,
                last: None,
            })
        }

        pub fn poll(&self) -> Vec<TrayAction> {
            self.rx.try_iter().collect()
        }

        pub fn update(&mut self, label: Option<String>, running: bool, phase: Phase, level: f32) {
            let next = Shown::new(label, running, phase, level);
            if self.last.as_ref() == Some(&next) {
                return;
            }
            let shown = next.clone();
            self.handle.update(move |t| t.shown = shown);
            self.last = Some(next);
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            let _ = self.handle.shutdown();
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod platform {
    use super::*;

    pub struct Tray;

    impl Tray {
        pub fn new() -> anyhow::Result<Self> {
            anyhow::bail!("no tray on this platform")
        }
        pub fn poll(&self) -> Vec<TrayAction> {
            Vec::new()
        }
        pub fn update(&mut self, _: Option<String>, _: bool, _: Phase, _: f32) {}
    }
}

pub use platform::Tray;

#[cfg(test)]
mod tests {
    use super::*;

    fn alphas(level: f32) -> Vec<u8> {
        let rgba = icon_rgba(32, [0, 0, 0], level, 0., 1.);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        rgba.chunks(4).map(|p| p[3]).collect()
    }

    #[test]
    fn icon_has_opaque_and_clear_pixels() {
        let alphas = alphas(0.5);
        assert!(alphas.contains(&255));
        assert_eq!(alphas[0], 0);
    }

    #[test]
    fn the_drop_fills_with_the_level() {
        let ink = |level: f32| alphas(level).iter().map(|a| *a as u32).sum::<u32>();
        let levels = [0., 0.25, 0.5, 0.75, 1.];
        assert!(levels.windows(2).all(|w| ink(w[0]) < ink(w[1])));
        // Only an outline when empty: the middle is clear.
        assert_eq!(alphas(0.)[20 * 32 + 16], 0);
        assert_eq!(alphas(1.)[20 * 32 + 16], 255);
    }

    #[test]
    fn the_icon_is_only_redrawn_in_steps() {
        let at = |level: f32| Shown::new(Some("12:00".into()), true, Phase::Focus, level);
        assert_eq!(at(0.500), at(0.505));
        assert_ne!(at(0.5), at(0.6));
        assert!(!at(0.5).paused());
    }
}
