//! Icons are compiled into the binary so the app is a single file.
//! They're solid, drawn for Enki; the ones that light up have what lights apart
//! from the rest, in `*-spark`. The plain signs (check, cross, plus, minus,
//! arrows) are adapted from Lucide (ISC license; portions derived from Feather,
//! MIT license), at a heavier stroke. See THIRD_PARTY_NOTICES.md.

use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

macro_rules! icons {
    ($($variant:ident => $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($variant,)*
        }

        impl Icon {
            pub fn path(self) -> SharedString {
                match self {
                    $(Icon::$variant => concat!("icons/", $file, ".svg").into(),)*
                }
            }
        }

        fn embedded(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file, ".svg") => {
                    Some(include_bytes!(concat!("../assets/icons/", $file, ".svg")))
                })*
                _ => None,
            }
        }

        const ALL_PATHS: &[&str] = &[$(concat!("icons/", $file, ".svg"),)*];
    };
}

icons! {
    Alert => "alert",
    Bell => "bell",
    BellSpark => "bell-spark",
    Chart => "chart",
    ChartSpark => "chart-spark",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronUp => "chevron-up",
    Clock => "clock",
    ClockSpark => "clock-spark",
    Contrast => "contrast",
    ContrastSpark => "contrast-spark",
    DropFill => "drop-fill",
    Expand => "expand",
    Flame => "flame",
    FlameSpark => "flame-spark",
    Image => "image",
    Keyboard => "keyboard",
    KeyboardSpark => "keyboard-spark",
    ListChecks => "list-checks",
    ListChecksSpark => "list-checks-spark",
    Mini => "mini",
    Minus => "minus",
    Monitor => "monitor",
    MonitorSpark => "monitor-spark",
    Moon => "moon",
    MoonSpark => "moon-spark",
    Music => "music",
    MusicSpark => "music-spark",
    Pause => "pause",
    Pencil => "pencil",
    Play => "play",
    Plus => "plus",
    RotateCcw => "rotate-ccw",
    Settings => "settings",
    SettingsSpark => "settings-spark",
    Skip => "skip",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    Sun => "sun",
    SunSpark => "sun-spark",
    Switches => "switches",
    SwitchesSpark => "switches-spark",
    Target => "target",
    TargetSpark => "target-spark",
    Trash => "trash",
    Trophy => "trophy",
    TrophySpark => "trophy-spark",
    WinClose => "win-close",
    WinMax => "win-max",
    WinMin => "win-min",
    X => "x",
}

impl Icon {
    /// The part that lights up, to go on top of the whole symbol.
    pub fn spark(self) -> Option<Icon> {
        Some(match self {
            Icon::Bell => Icon::BellSpark,
            Icon::Chart => Icon::ChartSpark,
            Icon::Check | Icon::DropFill => self,
            Icon::Clock => Icon::ClockSpark,
            Icon::Contrast => Icon::ContrastSpark,
            Icon::Flame => Icon::FlameSpark,
            Icon::Keyboard => Icon::KeyboardSpark,
            Icon::ListChecks => Icon::ListChecksSpark,
            Icon::Monitor => Icon::MonitorSpark,
            Icon::Moon => Icon::MoonSpark,
            Icon::Music => Icon::MusicSpark,
            Icon::Settings => Icon::SettingsSpark,
            Icon::Sun => Icon::SunSpark,
            Icon::Switches => Icon::SwitchesSpark,
            Icon::Target => Icon::TargetSpark,
            Icon::Trophy => Icon::TrophySpark,
            _ => return None,
        })
    }
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(embedded(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ALL_PATHS
            .iter()
            .filter(|p| p.starts_with(path))
            .map(|p| SharedString::from(*p))
            .collect())
    }
}
