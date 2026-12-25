//! What's playing, and where in the song it is.
//!
//! Talks to the local player instead of the Spotify Web API, so there is no
//! login and it works on free accounts: AppleScript on macOS (Spotify with
//! Apple Music fallback), MPRIS over D-Bus on Linux (Spotify preferred, any
//! player otherwise).

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Local copy of the album art once downloaded.
    pub art: Option<PathBuf>,
}

/// Where in a song it is. Goes on by itself from when the player told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playhead {
    /// How far into the song it was then, in seconds.
    seconds: f32,
    then: Instant,
    playing: bool,
    /// How long the song is, in seconds.
    pub length: f32,
}

impl Playhead {
    /// Players tell when they were asked, and not to the millisecond.
    const LEEWAY: f32 = 0.75;

    pub fn new(seconds: f32, length: f32, playing: bool, then: Instant) -> Self {
        Self {
            seconds: seconds.clamp(0., length),
            then,
            playing,
            length,
        }
    }

    pub fn seconds(&self, now: Instant) -> f32 {
        let since = now.saturating_duration_since(self.then).as_secs_f32();
        (self.seconds + if self.playing { since } else { 0. }).min(self.length)
    }

    /// How much of the song is over, 0..=1.
    pub fn share(&self, now: Instant) -> f32 {
        self.seconds(now) / self.length
    }

    /// The same song after a command.
    fn after(&self, command: MediaCommand, now: Instant) -> Self {
        let (seconds, playing) = match command {
            MediaCommand::PlayPause => (self.seconds(now), !self.playing),
            MediaCommand::Seek(to) => (to, self.playing),
            // Whichever it will be starts there.
            MediaCommand::Next | MediaCommand::Previous => (0., true),
        };
        Self::new(seconds, self.length, playing, now)
    }

    /// Says the same, as far as anyone can tell.
    fn agrees(&self, other: &Self, now: Instant) -> bool {
        self.playing == other.playing
            && (self.length - other.length).abs() < Self::LEEWAY
            && (self.seconds(now) - other.seconds(now)).abs() < Self::LEEWAY
    }
}

/// A song in a player.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub song: NowPlaying,
    /// Not every player tells.
    pub playhead: Option<Playhead>,
}

impl Playing {
    /// The same song, going on just as it was.
    fn agrees(&self, other: &Self, now: Instant) -> bool {
        self.song == other.song
            && match (&self.playhead, &other.playhead) {
                (Some(one), Some(other)) => one.agrees(other, now),
                (one, other) => one.is_none() && other.is_none(),
            }
    }

    /// What it will be once the player has done this.
    pub fn after(&mut self, command: MediaCommand, now: Instant) {
        if matches!(command, MediaCommand::PlayPause) {
            self.song.playing = !self.song.playing;
        }
        self.playhead = self.playhead.map(|playhead| playhead.after(command, now));
    }
}

/// Nothing worth showing changed from one time to the other.
pub fn same(before: &Option<Playing>, after: &Option<Playing>, now: Instant) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => before.agrees(after, now),
        (before, after) => before.is_none() && after.is_none(),
    }
}

#[derive(Clone, Copy, Debug)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    /// To this many seconds from the start.
    Seek(f32),
}

/// What a player says when it's asked.
struct Report {
    song: NowPlaying,
    /// Where to get the cover.
    art: Option<String>,
    /// How far into the song it is and how long that is, in seconds.
    place: Option<(f32, f32)>,
}

impl Report {
    /// With the cover from a local file.
    fn read(mut self, then: Instant) -> Playing {
        if let Some(url) = self.art {
            self.song.art = cache_art(&url);
        }
        let playing = self.song.playing;
        let place = self.place.filter(|(_, length)| *length >= 1.);
        let playhead = place.map(|(at, length)| Playhead::new(at, length, playing, then));
        Playing {
            song: self.song,
            playhead,
        }
    }
}

/// What the interface and the thread that asks the player share.
#[derive(Default)]
struct Desk {
    playing: Option<Playing>,
    /// Commands sent so far, and how many of them `playing` counts with.
    sent: u32,
    done: u32,
}

/// Polls the player on a background thread.
pub struct MediaWatcher {
    desk: Arc<Mutex<Desk>>,
    enabled: Arc<AtomicBool>,
    commands: mpsc::Sender<MediaCommand>,
    /// These stand in for a real player.
    pretended: Vec<Playing>,
}

const POLL_EVERY: Duration = Duration::from_millis(1500);
/// After a command: what it does takes players a moment. This often, and at most this
/// many times until it has to have happened.
const POLL_SOON: Duration = Duration::from_millis(600);
const PATIENCE: u32 = 3;

/// `ENKI_DEBUG_PLAYING="title|artist|cover.png|seconds|length"` stands in for a real
/// player, with everything after the title left out at will. After a `;` comes the
/// next song.
fn pretended() -> Vec<Playing> {
    let spec = std::env::var("ENKI_DEBUG_PLAYING").ok();
    let Some(spec) = spec.filter(|_| cfg!(debug_assertions)) else {
        return Vec::new();
    };
    let song = |spec: &str| {
        let mut parts = spec.split('|').filter(|part| !part.is_empty());
        let song = NowPlaying {
            player: "debug".into(),
            title: parts.next().unwrap_or_default().into(),
            artist: parts.next().unwrap_or_default().into(),
            playing: true,
            art: parts.next().map(PathBuf::from),
        };
        let mut number = || parts.next()?.parse::<f32>().ok();
        let place = number().zip(number());
        Report {
            song,
            art: None,
            place,
        }
        .read(Instant::now())
    };
    spec.split(';').map(song).collect()
}

impl MediaWatcher {
    pub fn spawn(enabled: bool) -> Self {
        let pretended = pretended();
        let desk = Arc::new(Mutex::new(Desk {
            playing: pretended.first().cloned(),
            ..Desk::default()
        }));
        let enabled = Arc::new(AtomicBool::new(enabled));
        let (tx, rx) = mpsc::channel::<MediaCommand>();
        if pretended.is_empty() {
            let (desk, enabled) = (desk.clone(), enabled.clone());
            std::thread::Builder::new()
                .name("enki-media".into())
                .spawn(move || watch(&desk, &enabled, &rx))
                .expect("spawning media thread");
        }
        Self {
            desk,
            enabled,
            commands: tx,
            pretended,
        }
    }

    /// What's playing, unless the player is still busy with a command: until then it
    /// would only tell how things were.
    pub fn news(&self) -> Option<Option<Playing>> {
        let desk = self.desk.lock().unwrap();
        (desk.sent == desk.done).then(|| desk.playing.clone())
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            self.desk.lock().unwrap().playing = None;
        }
    }

    pub fn send(&self, command: MediaCommand) {
        let mut desk = self.desk.lock().unwrap();
        if self.pretended.is_empty() {
            desk.sent += 1;
            let _ = self.commands.send(command);
        } else if let Some(playing) = &mut desk.playing {
            let now = Instant::now();
            playing.after(command, now);
            let all = &self.pretended;
            let at = all.iter().position(|one| one.song.title == playing.song.title);
            let to = match command {
                MediaCommand::Next => at.unwrap_or(0) + 1,
                MediaCommand::Previous => at.unwrap_or(0) + all.len() - 1,
                _ => return,
            };
            *playing = all[to % all.len()].clone();
            playing.playhead = playing.playhead.map(|playhead| playhead.after(command, now));
        }
    }
}

/// Asks the player how things are every now and then, and passes commands on.
fn watch(desk: &Mutex<Desk>, enabled: &AtomicBool, commands: &mpsc::Receiver<MediaCommand>) {
    // A unit struct on macOS, stateful on Linux.
    #[allow(clippy::default_constructed_unit_structs)]
    let mut backend = backend::Backend::default();
    let mut done = 0;
    let mut patience = 0;
    loop {
        let pause = if patience > 0 { POLL_SOON } else { POLL_EVERY };
        // Wakes up early when a command arrives so the player reacts at once.
        match commands.recv_timeout(pause) {
            Ok(first) => {
                for command in std::iter::once(first).chain(commands.try_iter()) {
                    if let Err(err) = backend.command(command) {
                        eprintln!("enki: media command failed: {err}");
                    }
                    done += 1;
                }
                std::thread::sleep(Duration::from_millis(150));
                patience = PATIENCE;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => patience = patience.saturating_sub(1),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let playing = if enabled.load(Ordering::Relaxed) {
            let asked = Instant::now();
            let report = backend.poll().ok().flatten();
            // It told somewhere in between.
            let then = asked + asked.elapsed() / 2;
            report.map(|report| report.read(then))
        } else {
            None
        };
        let mut desk = desk.lock().unwrap();
        if desk.done != done && patience > 0 && same(&desk.playing, &playing, Instant::now()) {
            // It didn't get to it yet.
            continue;
        }
        desk.playing = playing;
        desk.done = done;
    }
}

const MAX_ART_CACHE_FILES: usize = 100;
const ART_HTTP_TIMEOUT: Duration = Duration::from_secs(5);

fn art_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(ART_HTTP_TIMEOUT))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

fn touch_modified(path: &Path) {
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(SystemTime::now()));
}

fn prune_art_cache(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| {
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                (mtime, path)
            })
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, path) in files.into_iter().skip(max_files) {
        let _ = std::fs::remove_file(path);
    }
}

fn cache_art(url: &str) -> Option<PathBuf> {
    if let Some(path) = url.strip_prefix("file://") {
        return Some(PathBuf::from(path));
    }
    if !url.starts_with("http") {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    let dir = crate::paths::cache_dir().join("art");
    let path = dir.join(format!("{:016x}.jpg", hasher.finish()));
    if path.exists() {
        touch_modified(&path);
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let mut body = art_agent().get(url).call().ok()?.into_body();
    let bytes = body
        .with_config()
        .limit(5 * 1024 * 1024)
        .read_to_vec()
        .ok()?;
    std::fs::write(&path, bytes).ok()?;
    prune_art_cache(&dir, MAX_ART_CACHE_FILES);
    Some(path)
}

#[cfg(target_os = "macos")]
mod backend {
    use super::{MediaCommand, NowPlaying, Report};
    use anyhow::{bail, Result};
    use std::process::Command;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum MacPlayer {
        Spotify,
        Music,
    }

    impl MacPlayer {
        fn process_name(self) -> &'static str {
            match self {
                MacPlayer::Spotify => "Spotify",
                MacPlayer::Music => "Music",
            }
        }

        fn display_name(self) -> &'static str {
            match self {
                MacPlayer::Spotify => "Spotify",
                MacPlayer::Music => "Apple Music",
            }
        }

        fn query(self) -> &'static str {
            match self {
                MacPlayer::Spotify => SPOTIFY_QUERY,
                MacPlayer::Music => MUSIC_QUERY,
            }
        }
    }

    #[derive(Default)]
    pub struct Backend {
        active: Option<MacPlayer>,
    }

    // Times are whole milliseconds: how numbers print depends on the language.
    const SPOTIFY_QUERY: &str = r#"tell application "Spotify"
    if player state is stopped then return ""
    set t to current track
    set p to player position
    return (player state as string) & linefeed & (name of t) & linefeed & (artist of t) & linefeed & (artwork url of t) & linefeed & ((p * 1000) div 1) & linefeed & (duration of t)
end tell"#;

    /// A radio has no position. There's no address for its covers.
    const MUSIC_QUERY: &str = r#"tell application "Music"
    if player state is stopped then return ""
    try
        set t to current track
        set {p, d} to {0, 0}
        try
            set {p, d} to {player position * 1, (duration of t) * 1}
        end try
        return (player state as string) & linefeed & (name of t) & linefeed & (artist of t) & linefeed & linefeed & ((p * 1000) div 1) & linefeed & ((d * 1000) div 1)
    on error
        return ""
    end try
end tell"#;

    impl Backend {
        /// Never launches the player: AppleScript is only used while the
        /// process runs, avoiding "Where is ...?" dialogs when not installed.
        fn is_running(process: &str) -> bool {
            Command::new("pgrep")
                .args(["-x", process])
                .output()
                .is_ok_and(|o| o.status.success())
        }

        fn poll_player(player: MacPlayer) -> Result<Option<Report>> {
            if !Self::is_running(player.process_name()) {
                return Ok(None);
            }
            let out = Command::new("osascript")
                .args(["-e", player.query()])
                .output()?;
            if !out.status.success() {
                bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
            }
            Ok(parse(
                player.display_name(),
                &String::from_utf8_lossy(&out.stdout),
            ))
        }

        pub fn poll(&mut self) -> Result<Option<Report>> {
            let spotify = Self::poll_player(MacPlayer::Spotify);
            if let Ok(Some(report)) = spotify {
                self.active = Some(MacPlayer::Spotify);
                return Ok(Some(report));
            }
            let music = Self::poll_player(MacPlayer::Music);
            if let Ok(Some(report)) = music {
                self.active = Some(MacPlayer::Music);
                return Ok(Some(report));
            }
            self.active = None;
            spotify.and(music)
        }

        fn command_target(&self) -> Option<MacPlayer> {
            if let Some(active) = self.active {
                if Self::is_running(active.process_name()) {
                    return Some(active);
                }
            }
            [MacPlayer::Spotify, MacPlayer::Music]
                .into_iter()
                .find(|p| Self::is_running(p.process_name()))
        }

        pub fn command(&mut self, cmd: MediaCommand) -> Result<()> {
            let Some(player) = self.command_target() else {
                return Ok(());
            };
            let verb = match cmd {
                MediaCommand::PlayPause => "playpause".to_string(),
                MediaCommand::Next => "next track".to_string(),
                MediaCommand::Previous => "previous track".to_string(),
                MediaCommand::Seek(seconds) => {
                    let ms = (seconds.max(0.) * 1000.).round() as i64;
                    format!("set player position to ({ms} / 1000)")
                }
            };
            Command::new("osascript")
                .args([
                    "-e",
                    &format!("tell application \"{}\" to {verb}", player.process_name()),
                ])
                .output()?;
            Ok(())
        }
    }

    pub(super) fn parse(player: &str, out: &str) -> Option<Report> {
        let mut lines = out.trim_end_matches('\n').split('\n');
        let state = lines.next()?.trim();
        if state.is_empty() || state.eq_ignore_ascii_case("stopped") {
            return None;
        }
        let title = lines.next().unwrap_or_default().to_string();
        let artist = lines.next().unwrap_or_default().to_string();
        let art = lines
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let mut seconds = || Some(lines.next()?.trim().parse::<f32>().ok()? / 1000.);
        let place = seconds().zip(seconds());
        Some(Report {
            song: NowPlaying {
                player: player.into(),
                title,
                artist,
                playing: state == "playing",
                art: None,
            },
            art,
            place,
        })
    }
}

#[cfg(target_os = "linux")]
mod backend {
    use super::{MediaCommand, NowPlaying, Report};
    use anyhow::{Context as _, Result};
    use std::collections::HashMap;
    use zbus::{
        blocking::{fdo::DBusProxy, Connection, Proxy},
        zvariant::{ObjectPath, OwnedValue, Value},
    };

    const PREFIX: &str = "org.mpris.MediaPlayer2.";

    #[derive(Default)]
    pub struct Backend {
        conn: Option<Connection>,
    }

    impl Backend {
        fn conn(&mut self) -> Result<&Connection> {
            if self.conn.is_none() {
                self.conn = Some(Connection::session().context("connecting to the session bus")?);
            }
            Ok(self.conn.as_ref().unwrap())
        }

        fn player(&mut self) -> Result<Option<Proxy<'static>>> {
            let conn = self.conn()?.clone();
            let names = DBusProxy::new(&conn)?.list_names()?;
            let mut players: Vec<String> = names
                .into_iter()
                .map(|n| n.to_string())
                .filter(|n| n.starts_with(PREFIX))
                .collect();
            players.sort_by_key(|n| !n.to_lowercase().contains("spotify"));
            let Some(name) = players.into_iter().next() else {
                return Ok(None);
            };
            let proxy = Proxy::new(
                &conn,
                name,
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
            )?;
            Ok(Some(proxy))
        }

        pub fn poll(&mut self) -> Result<Option<Report>> {
            let result = self.poll_inner();
            if result.is_err() {
                // The bus may have gone away (session restart); reconnect next time.
                self.conn = None;
            }
            result
        }

        fn poll_inner(&mut self) -> Result<Option<Report>> {
            let Some(proxy) = self.player()? else {
                return Ok(None);
            };
            let status: String = proxy.get_property("PlaybackStatus")?;
            if status == "Stopped" {
                return Ok(None);
            }
            let meta: HashMap<String, OwnedValue> = proxy.get_property("Metadata")?;
            let text = |key: &str| -> Option<String> {
                meta.get(key)
                    .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
            };
            let artist = meta
                .get("xesam:artist")
                .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
                .map(|a| a.join(", "))
                .unwrap_or_default();
            let player = proxy
                .destination()
                .as_str()
                .trim_start_matches(PREFIX)
                .split('.')
                .next()
                .unwrap_or("Player");
            let mut player_name = player.to_string();
            if let Some(first) = player_name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            // Both in microseconds. The proxy is new, so it asks for the position.
            let at = proxy.get_property::<i64>("Position").ok();
            let length = meta.get("mpris:length").and_then(|v| whole(v));
            let place = at.zip(length).map(|(at, length)| (at as f32 / 1e6, length as f32 / 1e6));
            Ok(Some(Report {
                song: NowPlaying {
                    player: player_name,
                    title: text("xesam:title").unwrap_or_default(),
                    artist,
                    playing: status == "Playing",
                    art: None,
                },
                art: text("mpris:artUrl"),
                place,
            }))
        }

        pub fn command(&mut self, cmd: MediaCommand) -> Result<()> {
            let Some(proxy) = self.player()? else {
                return Ok(());
            };
            let method = match cmd {
                MediaCommand::PlayPause => "PlayPause",
                MediaCommand::Next => "Next",
                MediaCommand::Previous => "Previous",
                MediaCommand::Seek(seconds) => {
                    let meta: HashMap<String, OwnedValue> = proxy.get_property("Metadata")?;
                    let track = meta.get("mpris:trackid").context("a song without an id")?;
                    let to = (f64::from(seconds.max(0.)) * 1e6) as i64;
                    proxy.call_method("SetPosition", &(path(track)?, to))?;
                    return Ok(());
                }
            };
            proxy.call_method(method, &())?;
            Ok(())
        }
    }

    /// Players don't agree on what kind of number a length is.
    fn whole(value: &Value) -> Option<i64> {
        match value {
            Value::I64(n) => Some(*n),
            Value::U64(n) => i64::try_from(*n).ok(),
            Value::I32(n) => Some(i64::from(*n)),
            Value::U32(n) => Some(i64::from(*n)),
            Value::F64(n) => Some(*n as i64),
            Value::Value(inner) => whole(inner),
            _ => None,
        }
    }

    /// Nor on whether an id is a path or just looks like one.
    fn path<'a>(value: &'a Value<'a>) -> Result<ObjectPath<'a>> {
        match value {
            Value::ObjectPath(path) => Ok(path.as_ref()),
            Value::Str(path) => Ok(ObjectPath::try_from(path.as_str())?),
            Value::Value(inner) => path(inner),
            _ => anyhow::bail!("a song's id is a {}", value.value_signature()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_what_players_make_of_the_standard() {
            assert_eq!(whole(&Value::I64(5)), Some(5));
            assert_eq!(whole(&Value::U64(6)), Some(6));
            assert_eq!(whole(&Value::Value(Box::new(Value::I64(7)))), Some(7));
            assert_eq!(whole(&Value::from("8")), None);
            let id = "/com/spotify/track/abc";
            assert_eq!(path(&Value::from(id)).unwrap().as_str(), id);
            let proper = Value::ObjectPath(ObjectPath::try_from(id).unwrap());
            assert_eq!(path(&proper).unwrap().as_str(), id);
            assert!(path(&Value::from("spotify:track:abc")).is_err());
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod backend {
    use super::{MediaCommand, Report};

    #[derive(Default)]
    pub struct Backend;

    impl Backend {
        pub fn poll(&mut self) -> anyhow::Result<Option<Report>> {
            Ok(None)
        }
        pub fn command(&mut self, _: MediaCommand) -> anyhow::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_art_cache_keeps_newest_files() {
        let dir = std::env::temp_dir().join(format!("enki-art-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        for i in 0..5u64 {
            let p = dir.join(format!("art-{i}.jpg"));
            std::fs::write(&p, b"img").unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            f.set_modified(now - Duration::from_secs((5 - i) * 60))
                .unwrap();
        }

        prune_art_cache(&dir, 3);

        assert!(!dir.join("art-0.jpg").exists());
        assert!(!dir.join("art-1.jpg").exists());
        assert!(dir.join("art-2.jpg").exists());
        assert!(dir.join("art-3.jpg").exists());
        assert!(dir.join("art-4.jpg").exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn parses_spotify_and_apple_music_osascript_output() {
        let report = backend::parse(
            "Spotify",
            "playing\nBohemian Rhapsody\nQueen\nhttps://i.scdn.co/image/abc\n83457\n354320\n",
        )
        .unwrap();
        assert_eq!(report.song.player, "Spotify");
        assert!(report.song.playing);
        assert_eq!(report.song.title, "Bohemian Rhapsody");
        assert_eq!(report.song.artist, "Queen");
        assert_eq!(report.art.as_deref(), Some("https://i.scdn.co/image/abc"));
        assert_eq!(report.place, Some((83.457, 354.32)));

        assert!(backend::parse("Spotify", "\n").is_none());
        assert!(backend::parse("Spotify", "stopped\n\n\n").is_none());

        // Nothing but the names.
        let paused = backend::parse("Spotify", "paused\nSong\nArtist\n\n").unwrap();
        assert!(!paused.song.playing);
        assert!(paused.art.is_none() && paused.place.is_none());

        // Apple Music has no address for the cover.
        let music = "playing\nClair de Lune\nClaude Debussy\n\n1500\n300250\n";
        let music = backend::parse("Apple Music", music).unwrap();
        assert_eq!(music.song.player, "Apple Music");
        assert!(music.song.playing);
        assert_eq!(music.song.title, "Clair de Lune");
        assert_eq!(music.song.artist, "Claude Debussy");
        assert!(music.art.is_none());
        assert_eq!(music.place, Some((1.5, 300.25)));

        // A radio: no length, so nobody can say where in it this is.
        let radio = backend::parse("Apple Music", "playing\nRadio\n\n\n0\n0\n").unwrap();
        assert!(radio.read(Instant::now()).playhead.is_none());

        assert!(backend::parse("Apple Music", "").is_none());
        assert!(backend::parse("Apple Music", "stopped\n").is_none());
    }

    #[test]
    fn a_playhead_goes_on_by_itself() {
        let start = Instant::now();
        let later = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let playing = Playhead::new(60., 240., true, start);
        assert_eq!(playing.seconds(later(30.)), 90.);
        assert_eq!(playing.share(later(60.)), 0.5);
        assert_eq!(playing.seconds(later(900.)), 240., "not past the end");

        let paused = playing.after(MediaCommand::PlayPause, later(10.));
        assert_eq!(paused.seconds(later(500.)), 70.);
        let moved = paused.after(MediaCommand::Seek(180.), later(500.));
        assert_eq!(moved.share(later(501.)), 0.75, "still paused");
        assert_eq!(playing.after(MediaCommand::Next, later(9.)).seconds(later(9.)), 0.);
    }

    #[test]
    fn asking_again_is_no_news_unless_something_happened() {
        let start = Instant::now();
        let later = start + Duration::from_secs(3);
        let told = |seconds: f32, playing: bool, then: Instant| Playing {
            song: NowPlaying {
                player: "test".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                playing,
                art: None,
            },
            playhead: Some(Playhead::new(seconds, 200., playing, then)),
        };
        let first = told(10., true, start);
        assert!(first.agrees(&told(13.2, true, later), later));
        assert!(!first.agrees(&told(95., true, later), later), "someone moved it");
        assert!(!first.agrees(&told(13., false, later), later), "paused");
        let unknown = Playing {
            playhead: None,
            ..first.clone()
        };
        assert!(!first.agrees(&unknown, later) && unknown.agrees(&unknown, later));

        // The interface doesn't wait for the player to answer.
        let mut paused = first.clone();
        paused.after(MediaCommand::PlayPause, later);
        assert!(paused.agrees(&told(13., false, later), later));

        assert!(same(&None, &None, later) && !same(&None, &Some(first), later));
    }
}
