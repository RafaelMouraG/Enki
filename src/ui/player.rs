//! The music. On the timer page it's a card under the controls. On the others it's a
//! drop of glass below the bar, with the cover in it. The rest comes out while the
//! pointer is on it.

use std::time::Instant;

use gpui::{
    canvas, div, img, point, prelude::*, px, size, AnyElement, App, Bounds, Context, Div, Entity,
    FontWeight, Hsla, ImageSource, ObjectFit, SharedString, TextRun, Window,
};

use crate::{
    assets::Icon,
    media::{MediaCommand, NowPlaying},
    motion::Spring,
    scene::glass::Cut,
    state::{Enki, Page},
    theme::Theme,
    ui::{
        components::{icon_button, icon_sized, StyledExt as _, Symbol},
        glass::{self, Shape},
        lerp,
        nav::CENTER,
        on_model,
        root::RootView,
    },
};

/// How tall the card is.
pub const CARD: f32 = 60.;
const CARD_RADIUS: f32 = 20.;
const CARD_INSET: f32 = 8.;

/// How tall the drop is, its corners, and what's left around the cover in it.
const TALL: f32 = 48.;
const RADIUS: f32 = 18.;
const INSET: f32 = 6.;
const COVER: f32 = TALL - 2. * INSET;
/// Its middle, from the bottom of the window.
const BOTTOM: f32 = 46.;
/// Between the cover, the words and the buttons.
const GAP: f32 = 10.;
/// The words are as wide as they are, within reason.
const WORDS: (f32, f32) = (84., 190.);
const TITLE: f32 = 13.5;
const ARTIST: f32 = 12.;
const BUTTON: f32 = 30.;
/// From one button to the next.
const BETWEEN: f32 = 4.;

/// Its corners go with the ones of the glass around it.
fn cover(np: &NowPlaying, size: f32, radius: f32, theme: &Theme) -> AnyElement {
    let art: AnyElement = match np.art.clone() {
        Some(path) => img(ImageSource::from(path))
            .size_full()
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => icon_sized(Icon::Music, px(16.), theme.text_muted).into_any_element(),
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .when(np.art.is_none(), |d| {
            d.child(glass::knob(px(radius), false, None, theme))
        })
        .child(art)
        .into_any_element()
}

fn words(np: &NowPlaying, (title, artist): (f32, f32), quiet: Hsla, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(
            div()
                .text_size(px(title))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .ellipsis_child(np.title.clone()),
        )
        .child(
            div()
                .text_size(px(artist))
                .text_color(quiet)
                .ellipsis_child(np.artist.clone()),
        )
}

/// Back, play or pause, and forward.
fn buttons(
    key: &str,
    np: &NowPlaying,
    model: &Entity<Enki>,
    (room, size): (f32, f32),
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> [AnyElement; 3] {
    let toggle = if np.playing { Icon::Pause } else { Icon::Play };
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
        icon_button(format!("{key}-{name}"), symbol, theme, window, cx, press)
    })
}

/// No wider than its title needs.
pub fn card(
    np: &NowPlaying,
    model: &Entity<Enki>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let radius = px(CARD_RADIUS);
    let cover = cover(np, CARD - 2. * CARD_INSET, CARD_RADIUS - CARD_INSET, theme);
    let buttons = buttons("player", np, model, (36., 16.), theme, window, cx);
    let quiet = if theme.scene { theme.text_wet() } else { theme.text_muted };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(20.))
        .min_w(px(300.))
        .max_w_full()
        .h(px(CARD))
        .pl(px(CARD_INSET))
        .pr(px(12.))
        .rounded(radius)
        .child(glass::pane("player", radius, Cut::Panel, None, theme))
        .child(
            div()
                .relative()
                .flex()
                .flex_initial()
                .min_w_0()
                .items_center()
                .gap(px(12.))
                .child(cover)
                .child(words(np, (14.5, 12.5), quiet, theme).flex_initial()),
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
    song: Option<NowPlaying>,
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
    /// how wide those of a song are.
    fn step(
        &mut self,
        song: Option<NowPlaying>,
        words: impl Fn(&NowPlaying) -> f32,
        instant: bool,
    ) -> bool {
        let now = Instant::now();
        let last = self.last.replace(now);
        let dt = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        // What comes after a quiet spell starts now, not at the last frame.
        let dt = if self.moving { dt.min(1. / 30.) } else { 1. / 120. };
        self.there.target = f32::from(u8::from(song.is_some()));
        self.over &= song.is_some();
        self.open.target = f32::from(u8::from(self.over));
        self.open.set_frequency(if self.over { OPENS } else { CLOSES });
        if let Some(song) = song {
            self.lit.target = if song.playing { 1. } else { 0.45 };
            self.words.target = words(&song);
            if self.open.value < 0.02 {
                self.words.jump(self.words.target);
            }
            self.song = Some(song);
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
    fn shape(&self, beside: f32, height: f32) -> Bounds<gpui::Pixels> {
        shape(beside * self.there.value, self.open.value, self.words.value, height)
    }

    /// Where it will be in a frame, which is when the scene gets to it.
    fn ahead(&self, beside: f32, height: f32) -> Bounds<gpui::Pixels> {
        let [there, open, words] = [self.there, self.open, self.words]
            .map(|mut spring| spring.step(1. / 60.));
        shape(beside * there, open, words, height)
    }
}

fn shape(there: f32, open: f32, words: f32, height: f32) -> Bounds<gpui::Pixels> {
    let left = lerp(-TALL - 8., CENTER - TALL / 2., there);
    let whole = INSET + COVER + GAP + words + GAP + 3. * BUTTON + 2. * BETWEEN + 10.;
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
    let song = {
        let enki = model.read(cx);
        enki.now_playing.clone().filter(|_| enki.page != Page::Timer)
    };
    let font = window.text_style().font();
    let wide = |np: &NowPlaying| {
        let line = |text: &str, size: f32, weight: FontWeight| {
            let text = SharedString::from(text.replace(['\r', '\n'], " "));
            let mut font = font.clone();
            font.weight = weight;
            let run = TextRun {
                len: text.len(),
                font,
                color: theme.text,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, px(size), &[run], None);
            f32::from(line.width).ceil() + 1.
        };
        let title = line(&np.title, TITLE, FontWeight::SEMIBOLD);
        let artist = line(&np.artist, ARTIST, FontWeight::NORMAL);
        title.max(artist).clamp(WORDS.0, WORDS.1)
    };
    let drop = &mut view.player;
    if drop.step(song, wide, theme.reduce_motion) {
        window.request_animation_frame();
    }
    if beside < 0.01 || drop.there.value < 0.01 {
        return None;
    }
    let song = drop.song.clone()?;
    let (at, ahead) = (drop.shape(beside, height), drop.ahead(beside, height));
    let (open, lit) = (drop.open.value, drop.lit.value);
    let words_w = drop.words.value;

    let glass = {
        let theme = theme.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let whole = |at: Bounds<gpui::Pixels>| Shape::new(at + bounds.origin, px(RADIUS));
                glass::paint_over(&whole(at), &whole(ahead), Cut::Panel, 1., &theme, window);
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
        let words = words(&song, (TITLE, ARTIST), theme.text_muted, &theme).w(px(words_w));
        let mut x = start + words_w + GAP;
        let buttons = buttons("drop", &song, &model, (BUTTON, 15.), &theme, window, cx);
        let buttons = buttons.map(|button| {
            let one = place(x, come(x + BUTTON)).child(button);
            x += BUTTON + BETWEEN;
            one
        });
        std::iter::once(place(start, ink).child(words)).chain(buttons)
    });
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
            view.player.over = *entered;
            cx.notify();
        }))
        .child(
            div()
                .id("player-drop-cover")
                .absolute()
                .left(px(INSET))
                .top(px(INSET))
                .cursor_pointer()
                .opacity(lit)
                .on_click(on_model(&model, |m, cx| m.media(MediaCommand::PlayPause, cx)))
                .child(cover(&song, COVER, RADIUS - INSET, &theme)),
        )
        .children(rest.into_iter().flatten());
    let whole = div().absolute().inset_0().child(glass.absolute().inset_0()).child(body);
    Some(whole.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, playing: bool) -> NowPlaying {
        NowPlaying {
            player: "test".into(),
            title: title.into(),
            artist: String::new(),
            playing,
            art: None,
        }
    }

    #[test]
    fn it_leaves_with_the_last_song() {
        let mut drop = Floating::default();
        assert!(!drop.step(Some(song("a", true)), |_| 100., false), "appears in place");
        assert!(drop.shows());
        drop.over = true;
        drop.step(Some(song("a", false)), |_| 100., true);
        assert_eq!((drop.open.value, drop.lit.value), (1., 0.45));

        // Nothing playing any more.
        assert!(drop.step(None, |_| 100., false));
        assert!(!drop.over);
        assert_eq!(drop.song.as_ref().map(|song| song.title.as_str()), Some("a"));
        drop.step(None, |_| 100., true);
        drop.step(None, |_| 100., true);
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
}
