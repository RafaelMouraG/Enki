//! The song in the player's glass: a liquid the color of its cover that fills it from
//! the left as the song goes on, and a record behind the cover. Both move while the
//! music plays, whatever the timer does.

use std::{f64::consts::TAU, time::Instant};

use super::sim::NOISE_PERIOD;
use crate::{media::Playhead, motion::Spring};

/// What the interface says about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongBox {
    pub playing: bool,
    /// Without one nobody knows how far the song is, and the glass is just full.
    pub playhead: Option<Playhead>,
    /// How far a hand is taking it, 0..=1.
    pub held: Option<f32>,
}

/// How fast the liquid finds its new place, by itself and after a hand.
const FLOWS: f32 = 0.85;
const FOLLOWS: f32 = 3.6;
/// Turns of the record per second. Slower than a real one, which would flicker.
const TURNS: f64 = 0.28;

pub struct Song {
    /// How much of the song is over, 0..=1.
    pub level: Spring,
    /// 1 while it plays, 0 with everything still.
    pub flow: Spring,
    /// 0 when nobody knows how far it is.
    pub known: Spring,
    /// How much its front is shaken up by a change of place.
    churn: f32,
    /// How long it has flowed, in seconds.
    flowed: f64,
    there: bool,
}

impl Default for Song {
    fn default() -> Self {
        Self {
            level: Spring::new(0.0, FLOWS, 0.72),
            flow: Spring::new(0.0, 0.9, 1.0),
            known: Spring::new(0.0, 1.4, 1.0),
            churn: 0.0,
            flowed: 0.0,
            there: false,
        }
    }
}

impl Song {
    pub fn step(&mut self, song: Option<SongBox>, now: Instant, dt: f32, instant: bool) {
        let playing = song.is_some_and(|song| song.playing);
        self.flow.target = f32::from(u8::from(playing && !instant));
        if let Some(song) = song {
            let share = song.held.or(song.playhead.map(|playhead| playhead.share(now)));
            self.known.target = f32::from(u8::from(share.is_some()));
            self.level.target = share.unwrap_or(self.level.target).clamp(0.0, 1.0);
            self.level.set_frequency(if song.held.is_some() { FOLLOWS } else { FLOWS });
        }
        // The one it opens with is already underway.
        let opens = song.is_some() && !std::mem::replace(&mut self.there, song.is_some());
        self.there = song.is_some();
        for spring in [&mut self.level, &mut self.flow, &mut self.known] {
            if instant || opens || spring.settled(5e-4) {
                spring.jump(spring.target);
            }
            spring.step(dt);
        }
        // Going on by itself is no rush.
        let rush = (self.level.velocity.abs() * 7.0 - 0.1).clamp(0.0, 3.0);
        let calmer = self.churn * (-dt * 2.4).exp();
        self.churn = if instant || calmer.max(rush) < 0.01 { 0.0 } else { calmer.max(rush) };
        let moving = self.flow.value.max(self.churn.min(1.0) * 0.6);
        self.flowed += f64::from(dt * moving);
    }

    /// It moves on its own, not just to somewhere.
    pub fn flows(&self) -> bool {
        self.flow.value > 0.01
    }

    pub fn settled(&self) -> bool {
        self.level.settled(0.002)
            && self.flow.settled(0.004)
            && self.known.settled(0.004)
            && self.churn < 0.15
    }

    /// How much of it is over, how much it moves, whether the first is known, and how
    /// high the waves at its front are.
    pub fn state(&self) -> [f32; 4] {
        let flow = self.flow.value.clamp(0.0, 1.0);
        let waves = 0.12 + 0.88 * flow + self.churn;
        [
            self.level.value.clamp(0.0, 1.0),
            flow,
            self.known.value.clamp(0.0, 1.0),
            waves,
        ]
    }

    /// Where drifting noise is, two waves, and the record.
    pub fn phases(&self) -> [f32; 4] {
        let turning = |speed: f64| (self.flowed * speed).rem_euclid(TAU) as f32;
        [
            (self.flowed * 0.22).rem_euclid(NOISE_PERIOD) as f32,
            turning(1.9),
            turning(3.1),
            turning(TURNS * TAU),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const DT: f32 = 1.0 / 60.0;

    fn at(seconds: f32, playing: bool, now: Instant) -> Option<SongBox> {
        Some(SongBox {
            playing,
            playhead: Some(Playhead::new(seconds, 200.0, playing, now)),
            held: None,
        })
    }

    fn run(song: &mut Song, input: Option<SongBox>, start: Instant, seconds: f32) -> Instant {
        let mut now = start;
        for _ in 0..(seconds / DT) as usize {
            now += Duration::from_secs_f32(DT);
            song.step(input, now, DT, false);
        }
        now
    }

    #[test]
    fn it_opens_where_the_song_is_and_goes_on() {
        let start = Instant::now();
        let mut song = Song::default();
        song.step(at(50.0, true, start), start, DT, false);
        assert!((song.level.value - 0.25).abs() < 1e-3, "{}", song.level.value);
        assert!(song.settled() && song.flows());
        run(&mut song, at(50.0, true, start), start, 20.0);
        assert!((song.level.value - 0.35).abs() < 5e-3, "{}", song.level.value);
        assert!(song.settled(), "going on isn't a rush");
    }

    #[test]
    fn a_new_song_drains_it_with_a_splash() {
        let start = Instant::now();
        let mut song = Song::default();
        song.step(at(190.0, true, start), start, DT, false);
        let calm = song.state()[3];
        let now = run(&mut song, at(0.0, true, start), start, 0.3);
        assert!(!song.settled() && song.state()[3] > calm + 1.0);
        run(&mut song, at(0.3, true, now), now, 3.0);
        assert!(song.settled() && song.level.value < 0.03);
        assert!((song.state()[3] - calm).abs() < 0.2);
    }

    #[test]
    fn paused_it_lies_still_but_follows_a_hand() {
        let start = Instant::now();
        let mut song = Song::default();
        let now = run(&mut song, at(50.0, true, start), start, 1.0);
        let now = run(&mut song, at(51.0, false, now), now, 4.0);
        assert!(!song.flows() && song.settled());
        let phases = song.phases();
        let held = at(51.0, false, now).map(|song| SongBox {
            held: Some(0.8),
            ..song
        });
        let now = run(&mut song, held, now, 0.5);
        assert!((song.level.value - 0.8).abs() < 0.02, "{}", song.level.value);
        assert_ne!(song.phases(), phases, "being moved shakes it up");
        let now = run(&mut song, at(160.0, false, now), now, 6.0);
        let phases = song.phases();
        run(&mut song, at(160.0, false, now), now, 1.0);
        assert_eq!(song.phases(), phases);
    }

    #[test]
    fn less_motion_means_no_waves() {
        let start = Instant::now();
        let mut song = Song::default();
        song.step(at(50.0, true, start), start, DT, true);
        song.step(at(150.0, true, start), start, DT, true);
        assert_eq!(song.level.value, 0.75);
        assert!(!song.flows() && song.settled());
        // A player that doesn't tell where the song is.
        let quiet = SongBox {
            playing: true,
            playhead: None,
            held: None,
        };
        song.step(Some(quiet), start, DT, true);
        assert_eq!(song.state()[2], 0.0);
    }
}
