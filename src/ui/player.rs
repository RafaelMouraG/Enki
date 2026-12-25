//! The music. The glass it's on is a vessel for the song: a liquid the color of the
//! cover fills it as the song goes on, and dragging that goes to any place in it.
//!
//! On the timer page it's a card under the controls, with a record that looks out from
//! behind the cover while it plays. On the others it's a drop of glass below the bar,
//! with the cover in it. The rest comes out while the pointer is on it.

use std::time::Instant;

use gpui::{
    canvas, div, img, point, prelude::*, px, size, AnyElement, App, Bounds, Context, CursorStyle,
    DispatchPhase, Div, Entity, Font, FontWeight, HitboxBehavior, Hsla, ImageSource, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Rgba, Window,
};

use crate::{
    assets::Icon,
    color::Oklch,
    media::{MediaCommand, Playing},
    motion::Spring,
    native::{self, Haptic},
    scene::{
        self,
        glass::{Cut, Pour},
        song::SongBox,
    },
    state::{Enki, Page},
    theme::{tabular_font, with_alpha, Theme},
    ui::{
        components::{icon_button, icon_sized, StyledExt as _, Symbol},
        glass::{self, Filling, Shape},
        lerp,
        nav::CENTER,
        on_model,
        root::RootView,
        shaped,
    },
};

/// How tall the card is.
pub const CARD: f32 = 64.;
const CARD_WIDTH: f32 = 470.;
const CARD_RADIUS: f32 = 20.;
const CARD_INSET: f32 = 7.;
const CARD_COVER: f32 = CARD - 2. * CARD_INSET;
/// How much of the record shows, and its radius.
const PEEK: f32 = 14.;
const RECORD: f32 = 22.;

/// How tall the drop is, its corners, and what's left around the cover in it.
const TALL: f32 = 48.;
const RADIUS: f32 = 16.;
const INSET: f32 = 6.;
const COVER: f32 = TALL - 2. * INSET;
/// Its middle, from the bottom of the window.
const BOTTOM: f32 = 46.;
/// Between the cover, the words and the buttons.
const GAP: f32 = 12.;
/// The words are as wide as they are, within reason.
const WORDS: (f32, f32) = (92., 236.);
const TITLE: f32 = 13.5;
const ARTIST: f32 = 12.;
const BUTTON: f32 = 30.;
/// From one button to the next.
const BETWEEN: f32 = 2.;

/// What the player remembers between frames.
pub struct Player {
    pub drop: Floating,
    pub seek: Seek,
    /// 1 with the record out, 0 with it behind the cover.
    record: Spring,
    moving: bool,
    last: Option<Instant>,
}

/// Where on the song the pointer is, 0..=1, and whether it's taking it there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seek {
    at: Option<f32>,
    held: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            drop: Floating::default(),
            seek: Seek::default(),
            record: Spring::new(0., 1.5, 0.72),
            moving: false,
            last: None,
        }
    }
}

impl Player {
    /// Moves the record along; true while it's on its way.
    fn step(&mut self, out: bool, instant: bool) -> bool {
        let now = Instant::now();
        let last = self.last.replace(now);
        let dt = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if self.moving { dt.min(1. / 30.) } else { 1. / 120. };
        self.record.target = f32::from(u8::from(out));
        if instant || last.is_none() || self.record.settled(0.002) {
            self.record.jump(self.record.target);
        } else {
            self.record.step(dt);
        }
        self.moving = !self.record.settled(0.002);
        self.moving
    }
}

/// What goes into the glass.
fn filling(
    playing: &Playing,
    colors: Option<[Rgba; 2]>,
    seek: Seek,
    pour: Pour,
    theme: &Theme,
) -> Filling {
    let colors = colors.map_or([theme.accent.into(); 2], |colors| colors.map(Oklch::from));
    let liquid = scene::liquid(colors, theme.is_dark);
    Filling {
        pour,
        song: SongBox {
            playing: playing.song.playing,
            playhead: playing.playhead,
            held: seek.at.filter(|_| seek.held),
        },
        tones: [liquid.lit, liquid.shallow, liquid.deep].map(scene::on_screen),
    }
}

/// Its corners go with the ones of the glass around it.
fn cover(playing: &Playing, size: f32, radius: f32, theme: &Theme) -> AnyElement {
    let art = playing.song.art.clone();
    let none = art.is_none();
    let art: AnyElement = match art {
        Some(path) => img(ImageSource::from(path))
            .size_full()
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => icon_sized(Icon::Music, px(size * 0.42), theme.text).into_any_element(),
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(radius))
        .when(none, |d| {
            d.bg(theme.popover).child(glass::knob(px(radius), false, None, theme))
        })
        .child(art)
        .into_any_element()
}

/// The title, and below it who it's by. With the pointer on the song, when that is.
fn words(
    playing: &Playing,
    seek: Seek,
    (title, artist): (f32, f32),
    quiet: Hsla,
    theme: &Theme,
) -> Div {
    let line = div().text_size(px(artist)).text_color(quiet);
    let when = seek.at.zip(playing.playhead);
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(
            div()
                .text_size(px(title))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .ellipsis_child(plain(&playing.song.title).to_string()),
        )
        .child(match when {
            Some((at, playhead)) => line
                .flex()
                .gap(px(4.))
                .font(tabular_font())
                .child(div().text_color(theme.text).child(clock(at * playhead.length)))
                .child(format!("/ {}", clock(playhead.length))),
            None => line.ellipsis_child(playing.song.artist.clone()),
        })
}

/// `1:05`, the way players write it.
fn clock(seconds: f32) -> String {
    let seconds = seconds.max(0.) as u32;
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A title without what stores add to it about the recording. Another recording is
/// something else: that stays.
fn plain(title: &str) -> &str {
    const WORDS: [&str; 3] = ["mono", "stereo", "deluxe"];
    const PHRASES: [&str; 6] = [
        "remaster",
        "radio edit",
        "album version",
        "single version",
        "bonus track",
        "faixa bônus",
    ];
    let mut left = title.trim();
    loop {
        let from = if left.ends_with([')', ']']) {
            left.rfind(['(', '['])
        } else {
            left.rfind(" - ")
        };
        let Some(from) = from.filter(|from| !left[..*from].trim().is_empty()) else {
            return left;
        };
        let end = left[from..].to_lowercase();
        let mut words = end.split(|c: char| !c.is_alphanumeric());
        let noise = PHRASES.iter().any(|phrase| end.contains(phrase))
            || words.any(|word| WORDS.contains(&word));
        if !noise {
            return left;
        }
        left = left[..from].trim_end();
    }
}

/// Back, play or pause, and forward.
fn buttons(
    key: &str,
    playing: bool,
    model: &Entity<Enki>,
    (room, size): (f32, f32),
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> [AnyElement; 3] {
    let toggle = if playing { Icon::Pause } else { Icon::Play };
    let all = [
        ("prev", Icon::SkipBack, size, MediaCommand::Previous),
        ("toggle", toggle, size + 2., MediaCommand::PlayPause),
        ("next", Icon::SkipForward, size, MediaCommand::Next),
    ];
    all.map(|(name, glyph, size, command)| {
        let symbol = Symbol {
            glyph,
            size,
            room,
            ink: theme.text,
        };
        let press = on_model(model, move |m, cx| m.media(command, cx));
        let button = icon_button(format!("{key}-{name}"), symbol, theme, window, cx, press);
        // Pressing it isn't about the place in the song behind it.
        div().flex_none().occlude().child(button).into_any_element()
    })
}

/// Goes on the glass from where songs start to where they end. Two marks at its edges
/// show where the pointer is, and pressing takes the song there.
fn timeline(
    playing: &Playing,
    seek: Seek,
    view: &Entity<RootView>,
    theme: &Theme,
) -> Option<impl IntoElement + Styled> {
    let length = playing.playhead?.length;
    let (view, ink) = (view.clone(), with_alpha(theme.text, 0.8));
    let drawn = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            // While it's held the liquid's front is there.
            if let Some(at) = seek.at.filter(|_| !seek.held) {
                let mark = size(px(2.), bounds.size.height * 0.13);
                let x = bounds.left() + bounds.size.width * at - px(1.);
                for y in [bounds.top() + px(3.), bounds.bottom() - px(3.) - mark.height] {
                    glass::paint_fill(Bounds::new(point(x, y), mark), px(1.), ink, window);
                }
            }
            let share = move |x: Pixels| ((x - bounds.left()) / bounds.size.width).clamp(0., 1.);
            let set = |view: &Entity<RootView>, seek: Seek, cx: &mut App| {
                view.update(cx, |view, cx| {
                    if view.player.seek != seek {
                        view.player.seek = seek;
                        cx.notify();
                    }
                })
            };
            let (on, here) = (view.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && here.is_hovered(window)
                {
                    native::haptic(Haptic::Generic);
                    let at = Some(share(event.position.x));
                    set(&on, Seek { at, held: true }, cx);
                }
            });
            let (on, here) = (view.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    // Someone may have let go of it while it wasn't there to see.
                    let held = on.read(cx).player.seek.held && event.dragging();
                    let at = (held || here.is_hovered(window)).then(|| share(event.position.x));
                    set(&on, Seek { at, held }, cx);
                }
            });
            let (on, here) = (view.clone(), hitbox);
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                let seek = on.read(cx).player.seek;
                if phase == DispatchPhase::Capture && seek.held && event.button == MouseButton::Left
                {
                    let at = seek.at.filter(|_| here.is_hovered(window));
                    set(&on, Seek { at, held: false }, cx);
                    let model = on.read(cx).model.clone();
                    let to = MediaCommand::Seek(seek.at.unwrap_or(0.) * length);
                    model.update(cx, |model, cx| model.media(to, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && !view.read(cx).player.seek.held {
                    set(&view, Seek::default(), cx);
                }
            });
        },
    );
    Some(drawn.absolute().top_0().bottom_0().right_0())
}

/// Always as wide, so the liquid only moves because the song does.
pub fn card(
    view: &mut RootView,
    playing: &Playing,
    theme: &Theme,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let model = view.model.clone();
    let colors = model.read(cx).song_colors;
    let radius = px(CARD_RADIUS);
    let out = playing.song.playing && theme.bends_glass();
    if view.player.step(out, theme.reduce_motion) {
        window.request_animation_frame();
    }
    let (out, seek) = (view.player.record.value, view.player.seek);
    let edge = CARD_INSET + CARD_COVER;
    let start = edge + CARD_INSET;
    let pour = Pour {
        start,
        record: (edge - RECORD + PEEK * out, RECORD),
        cover: edge,
    };
    let corners = CARD_RADIUS - CARD_INSET;
    let quiet = if theme.scene { theme.text_wet() } else { theme.text_muted };
    let buttons = buttons("player", playing.song.playing, &model, (36., 17.), theme, window, cx);
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .w(px(CARD_WIDTH))
        .max_w_full()
        .h(px(CARD))
        .pl(px(CARD_INSET))
        .pr(px(12.))
        .rounded(radius)
        .child(glass::vessel("player", radius, filling(playing, colors, seek, pour, theme), theme))
        .children(timeline(playing, seek, &cx.entity(), theme).map(|line| line.left(px(start))))
        .child(cover(playing, CARD_COVER, corners, theme))
        .child(
            words(playing, seek, (14.5, 12.5), quiet, theme)
                .relative()
                .flex_1()
                .ml(px(12. + (PEEK - 2.) * out))
                .mr(px(12.)),
        )
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(BETWEEN))
                .children(buttons),
        )
        .into_any_element()
}

/// What the drop remembers between frames.
pub struct Floating {
    /// The pointer is on it.
    pub over: bool,
    /// 1 in place, 0 out of the window.
    there: Spring,
    /// 0 with just the cover, 1 with the rest out.
    open: Spring,
    /// What the words take.
    words: Spring,
    /// It gets darker while the music is paused.
    lit: Spring,
    /// Stays until it's gone, or it would leave without a cover.
    song: Option<Playing>,
    moving: bool,
    last: Option<Instant>,
}

impl Default for Floating {
    fn default() -> Self {
        Self {
            over: false,
            there: Spring::new(0., 1.9, 0.86),
            open: Spring::new(0., OPENS, 0.78),
            words: Spring::new(WORDS.0, 3., 0.9),
            lit: Spring::new(1., 2.4, 1.),
            song: None,
            moving: false,
            last: None,
        }
    }
}

const OPENS: f32 = 2.7;
const CLOSES: f32 = 3.4;

impl Floating {
    pub fn shows(&self) -> bool {
        self.song.is_some() && self.there.value > 0.01
    }

    /// Moves everything along; true while something is still on its way. `words` is
    /// how wide those of a song are, and nobody lets go of one that's `held`.
    fn step(
        &mut self,
        song: Option<Playing>,
        held: bool,
        words: impl Fn(&Playing) -> f32,
        instant: bool,
    ) -> bool {
        let now = Instant::now();
        let last = self.last.replace(now);
        let dt = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if self.moving { dt.min(1. / 30.) } else { 1. / 120. };
        self.there.target = f32::from(u8::from(song.is_some()));
        self.over &= song.is_some();
        let open = self.over || (held && song.is_some());
        self.open.target = f32::from(u8::from(open));
        self.open.set_frequency(if open { OPENS } else { CLOSES });
        if let Some(playing) = song {
            self.lit.target = if playing.song.playing { 1. } else { 0.45 };
            self.words.target = words(&playing);
            if self.open.value < 0.02 {
                self.words.jump(self.words.target);
            }
            self.song = Some(playing);
        } else if self.there.value < 0.01 {
            self.song = None;
        }
        self.moving = false;
        for (spring, close) in [
            (&mut self.there, 0.002),
            (&mut self.open, 0.002),
            (&mut self.words, 0.1),
            (&mut self.lit, 0.004),
        ] {
            if instant || last.is_none() || spring.settled(close) {
                spring.jump(spring.target);
            } else {
                spring.step(dt);
                self.moving = true;
            }
        }
        self.moving
    }

    /// Where the glass is with the bar `beside` it this far out, in a window this
    /// tall.
    fn shape(&self, beside: f32, height: f32) -> Bounds<Pixels> {
        shape(beside * self.there.value, self.open.value, self.words.value, height)
    }
}

fn shape(there: f32, open: f32, words: f32, height: f32) -> Bounds<Pixels> {
    let left = lerp(-TALL - 8., CENTER - TALL / 2., there);
    let whole = INSET + COVER + GAP + words + GAP + 3. * BUTTON + 2. * BETWEEN + 9.;
    let width = lerp(TALL, whole, open).max(TALL);
    Bounds::new(
        point(px(left), px(height - BOTTOM - TALL / 2.)),
        size(px(width), px(TALL)),
    )
}

/// The drop, on every page but the timer's. `beside` is how far out the bar is and
/// `height` the window's.
pub fn floating(
    view: &mut RootView,
    beside: f32,
    height: f32,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> Option<AnyElement> {
    let theme = Theme::get(cx).clone();
    let model = view.model.clone();
    let (song, colors) = {
        let enki = model.read(cx);
        if enki.playing.is_none() {
            view.player.seek = Seek::default();
        }
        (enki.playing.clone().filter(|_| enki.page != Page::Timer), enki.song_colors)
    };
    let font = window.text_style().font();
    let wide = |playing: &Playing| {
        let line = |text: &str, size: f32, weight: FontWeight| {
            let text = text.replace(['\r', '\n'], " ");
            let font = Font {
                weight,
                ..font.clone()
            };
            let line = shaped(text, size, font, theme.text, window);
            f32::from(line.width).ceil() + 1.
        };
        let title = line(plain(&playing.song.title), TITLE, FontWeight::SEMIBOLD);
        let artist = line(&playing.song.artist, ARTIST, FontWeight::NORMAL);
        title.max(artist).clamp(WORDS.0, WORDS.1)
    };
    let seek = view.player.seek;
    let drop = &mut view.player.drop;
    if drop.step(song, seek.held, wide, theme.reduce_motion) {
        window.request_animation_frame();
    }
    if beside < 0.01 || drop.there.value < 0.01 {
        return None;
    }
    let playing = drop.song.clone()?;
    let at = drop.shape(beside, height);
    let (open, lit) = (drop.open.value, drop.lit.value);
    let words_w = drop.words.value;

    let glass = {
        let theme = theme.clone();
        // All around the cover it's always full.
        let pour = Pour {
            start: TALL,
            cover: INSET + COVER,
            ..Pour::default()
        };
        let filling = filling(&playing, colors, seek, pour, &theme);
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let shape = Shape::new(at + bounds.origin, px(RADIUS)).holding(filling);
                glass::paint_over(&shape, Cut::Panel, 1., &theme, window);
            },
        )
    };
    // The rest comes in from the left, each thing once the glass reaches past it.
    let start = INSET + COVER + GAP;
    let come = |right: f32| ((f32::from(at.size.width) - right + 6.) / 16.).clamp(0., 1.);
    let rest = (open > 0.1).then(|| {
        let place = |x: f32, ink: f32| {
            div()
                .absolute()
                .left(px(x - 8. * (1. - ink)))
                .top_0()
                .h_full()
                .flex()
                .items_center()
                .opacity(ink)
        };
        let ink = come(start + words_w).min(open / 0.6);
        let quiet = if theme.scene { theme.text_wet() } else { theme.text_muted };
        let words = words(&playing, seek, (TITLE, ARTIST), quiet, &theme).w(px(words_w));
        let mut x = start + words_w + GAP;
        let is_playing = playing.song.playing;
        let buttons = buttons("drop", is_playing, &model, (BUTTON, 15.), &theme, window, cx);
        let buttons = buttons.map(|button| {
            let one = place(x, come(x + BUTTON)).child(button);
            x += BUTTON + BETWEEN;
            one
        });
        std::iter::once(place(start, ink).child(words)).chain(buttons)
    });
    let timeline = (open > 0.1)
        .then(|| timeline(&playing, seek, &cx.entity(), &theme))
        .flatten()
        .map(|line| line.left(px(TALL)));
    let body = div()
        .id("player-drop")
        .absolute()
        .left(at.left())
        .top(at.top())
        .w(at.size.width)
        .h(at.size.height)
        .occlude()
        .overflow_hidden()
        .on_hover(cx.listener(|view, entered: &bool, _, cx| {
            view.player.drop.over = *entered;
            cx.notify();
        }))
        .children(timeline)
        .child(
            div()
                .id("player-drop-cover")
                .absolute()
                .left(px(INSET))
                .top(px(INSET))
                .cursor_pointer()
                .opacity(lit)
                .on_click(on_model(&model, |m, cx| m.media(MediaCommand::PlayPause, cx)))
                .child(cover(&playing, COVER, RADIUS - INSET, &theme)),
        )
        .children(rest.into_iter().flatten());
    let whole = div().absolute().inset_0().child(glass.absolute().inset_0()).child(body);
    Some(whole.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::NowPlaying;

    fn song(title: &str, playing: bool) -> Playing {
        Playing {
            song: NowPlaying {
                player: "test".into(),
                title: title.into(),
                artist: String::new(),
                playing,
                art: None,
            },
            playhead: None,
        }
    }

    #[test]
    fn it_leaves_with_the_last_song() {
        let mut drop = Floating::default();
        let step = |drop: &mut Floating, song: Option<Playing>, held, instant| {
            drop.step(song, held, |_| 100., instant)
        };
        assert!(!step(&mut drop, Some(song("a", true)), false, false), "appears in place");
        assert!(drop.shows());
        drop.over = true;
        step(&mut drop, Some(song("a", false)), false, true);
        assert_eq!((drop.open.value, drop.lit.value), (1., 0.45));
        // Dragging the song takes the pointer anywhere.
        drop.over = false;
        step(&mut drop, Some(song("a", false)), true, true);
        assert_eq!(drop.open.value, 1.);

        // Nothing playing any more.
        assert!(step(&mut drop, None, false, false));
        assert!(!drop.over);
        assert_eq!(drop.song.as_ref().map(|playing| playing.song.title.as_str()), Some("a"));
        step(&mut drop, None, false, true);
        step(&mut drop, None, false, true);
        assert!(!drop.shows() && drop.song.is_none());
    }

    #[test]
    fn it_grows_to_the_right_of_the_cover() {
        let (closed, open) = (shape(1., 0., 120., 640.), shape(1., 1., 120., 640.));
        assert_eq!(closed.size, size(px(TALL), px(TALL)));
        assert_eq!(closed.center().x, px(CENTER));
        assert_eq!(closed.origin, open.origin);
        assert!(open.size.width > px(250.) && open.size.width < px(320.));
        // Out of the window when it isn't there.
        assert!(shape(0., 0., 120., 640.).right() <= px(0.));
    }

    #[test]
    fn titles_lose_what_stores_add() {
        for (title, wanted) in [
            ("Arriving Somewhere But Not Here - 2017 Remaster", "Arriving Somewhere But Not Here"),
            ("Heroes (2017 Remaster)", "Heroes"),
            ("Paranoid Android [Remastered 2009]", "Paranoid Android"),
            ("Time - 2011 Remastered Version - Mono", "Time"),
            ("Creep (Acoustic)", "Creep (Acoustic)"),
            ("Alive - Live", "Alive - Live"),
            ("Love Story (Taylor's Version)", "Love Story (Taylor's Version)"),
            ("Stone - Monolith", "Stone - Monolith"),
            ("Paint It Black - Mono / Remastered", "Paint It Black"),
            ("Mono", "Mono"),
            ("(Remaster)", "(Remaster)"),
            ("Águas de Março - Remasterizado", "Águas de Março"),
            ("  Só um título ", "Só um título"),
            ("", ""),
        ] {
            assert_eq!(plain(title), wanted, "{title}");
        }
    }

    #[test]
    fn times_read_like_in_a_player() {
        assert_eq!(clock(0.4), "0:00");
        assert_eq!(clock(115.9), "1:55");
        assert_eq!(clock(3725.), "1:02:05");
    }
}
