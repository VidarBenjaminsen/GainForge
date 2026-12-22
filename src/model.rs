//! Projects, tracks, and the settings that survive a restart.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::demo::{self, DemoKind};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn note_id(id: u64) {
    let mut current = NEXT_ID.load(Ordering::Relaxed);
    while id >= current {
        match NEXT_ID.compare_exchange(current, id + 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Nav {
    Tracks,
    Recordings,
    Sessions,
    Effects,
    Hotkeys,
    Settings,
}

impl Nav {
    pub const ALL: [Nav; 6] = [
        Nav::Tracks,
        Nav::Recordings,
        Nav::Sessions,
        Nav::Effects,
        Nav::Hotkeys,
        Nav::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Nav::Tracks => "Tracks",
            Nav::Recordings => "Recordings",
            Nav::Sessions => "Sessions",
            Nav::Effects => "Effects",
            Nav::Hotkeys => "Hotkeys",
            Nav::Settings => "Settings",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub accent: [u8; 3],
    pub buffer_size: u32,
    pub listen_while_recording: bool,
    pub auto_save: bool,
    pub monitor_gain: f32,
    pub playback_gain: f32,
    /// Older builds stored an in-app speaker trim here. The output slider now
    /// sets the Windows device volume, so this value is only kept so old files load.
    #[serde(default = "one_gain")]
    pub output_gain: f32,
    pub highpass_hz: f32,
    pub compressor: f32,
    pub input_device: String,
    pub output_device: String,
    pub min_song_secs: f32,
    pub gap_secs: f32,
    /// Session ids currently shown as tabs. Closing a tab only removes the id.
    #[serde(default)]
    pub open_tabs: Vec<String>,
    /// False until the first launch decides which sessions start open.
    #[serde(default)]
    pub tabs_ready: bool,
    #[serde(default)]
    pub hotkeys: HotkeyMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    Pause,
    Record,
    Stop,
    Save,
    Close,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 5] = [
        HotkeyAction::Pause,
        HotkeyAction::Record,
        HotkeyAction::Stop,
        HotkeyAction::Save,
        HotkeyAction::Close,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HotkeyAction::Pause => "Pause or resume",
            HotkeyAction::Record => "Record",
            HotkeyAction::Stop => "Stop",
            HotkeyAction::Save => "Save the session",
            HotkeyAction::Close => "Close a menu or dialog",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub key: String,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
}

impl Hotkey {
    pub fn new(key: &str, ctrl: bool) -> Self {
        Self {
            key: key.to_string(),
            ctrl,
            alt: false,
            shift: false,
        }
    }

    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(match self.key.as_str() {
            "Space" => "Space",
            "Escape" => "Esc",
            "Period" => ".",
            "Comma" => ",",
            "Enter" => "Enter",
            other => other,
        });
        parts.join("+")
    }

    pub fn from_press(key: egui::Key, modifiers: egui::Modifiers) -> Option<Self> {
        let name = key_name(key)?;
        Some(Self {
            key: name.to_string(),
            ctrl: modifiers.ctrl || modifiers.command,
            alt: modifiers.alt,
            shift: modifiers.shift,
        })
    }

    pub fn pressed(&self, input: &egui::InputState) -> bool {
        let Some(key) = key_from_name(&self.key) else {
            return false;
        };
        if !input.key_pressed(key) {
            return false;
        }
        let ctrl = input.modifiers.ctrl || input.modifiers.command;
        ctrl == self.ctrl && input.modifiers.alt == self.alt && input.modifiers.shift == self.shift
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyMap {
    pub pause: Hotkey,
    pub record: Hotkey,
    pub stop: Hotkey,
    pub save: Hotkey,
    pub close: Hotkey,
}

impl Default for HotkeyMap {
    fn default() -> Self {
        Self {
            pause: Hotkey::new("Space", false),
            record: Hotkey::new("R", false),
            stop: Hotkey::new("Period", false),
            save: Hotkey::new("S", true),
            close: Hotkey::new("Escape", false),
        }
    }
}

impl HotkeyMap {
    pub fn get(&self, action: HotkeyAction) -> &Hotkey {
        match action {
            HotkeyAction::Pause => &self.pause,
            HotkeyAction::Record => &self.record,
            HotkeyAction::Stop => &self.stop,
            HotkeyAction::Save => &self.save,
            HotkeyAction::Close => &self.close,
        }
    }

    pub fn set(&mut self, action: HotkeyAction, hotkey: Hotkey) {
        match action {
            HotkeyAction::Pause => self.pause = hotkey,
            HotkeyAction::Record => self.record = hotkey,
            HotkeyAction::Stop => self.stop = hotkey,
            HotkeyAction::Save => self.save = hotkey,
            HotkeyAction::Close => self.close = hotkey,
        }
    }

    pub fn taken_by(&self, hotkey: &Hotkey, except: HotkeyAction) -> Option<HotkeyAction> {
        HotkeyAction::ALL.into_iter().find(|action| *action != except && self.get(*action) == hotkey)
    }
}

fn key_name(key: egui::Key) -> Option<&'static str> {
    Some(match key {
        egui::Key::Space => "Space",
        egui::Key::Escape => "Escape",
        egui::Key::Enter => "Enter",
        egui::Key::Tab => "Tab",
        egui::Key::Backspace => "Backspace",
        egui::Key::Delete => "Delete",
        egui::Key::Insert => "Insert",
        egui::Key::Home => "Home",
        egui::Key::End => "End",
        egui::Key::PageUp => "PageUp",
        egui::Key::PageDown => "PageDown",
        egui::Key::ArrowUp => "ArrowUp",
        egui::Key::ArrowDown => "ArrowDown",
        egui::Key::ArrowLeft => "ArrowLeft",
        egui::Key::ArrowRight => "ArrowRight",
        egui::Key::Period => "Period",
        egui::Key::Comma => "Comma",
        egui::Key::Minus => "Minus",
        egui::Key::Equals => "Equals",
        egui::Key::Slash => "Slash",
        egui::Key::Backslash => "Backslash",
        egui::Key::Semicolon => "Semicolon",
        egui::Key::Quote => "Quote",
        egui::Key::Backtick => "Backtick",
        egui::Key::OpenBracket => "OpenBracket",
        egui::Key::CloseBracket => "CloseBracket",
        egui::Key::A => "A",
        egui::Key::B => "B",
        egui::Key::C => "C",
        egui::Key::D => "D",
        egui::Key::E => "E",
        egui::Key::F => "F",
        egui::Key::G => "G",
        egui::Key::H => "H",
        egui::Key::I => "I",
        egui::Key::J => "J",
        egui::Key::K => "K",
        egui::Key::L => "L",
        egui::Key::M => "M",
        egui::Key::N => "N",
        egui::Key::O => "O",
        egui::Key::P => "P",
        egui::Key::Q => "Q",
        egui::Key::R => "R",
        egui::Key::S => "S",
        egui::Key::T => "T",
        egui::Key::U => "U",
        egui::Key::V => "V",
        egui::Key::W => "W",
        egui::Key::X => "X",
        egui::Key::Y => "Y",
        egui::Key::Z => "Z",
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        egui::Key::F11 => "F11",
        egui::Key::F12 => "F12",
        _ => return None,
    })
}

fn key_from_name(name: &str) -> Option<egui::Key> {
    KEYS.iter().copied().find(|key| key_name(*key) == Some(name))
}

const KEYS: &[egui::Key] = &[
    egui::Key::Space,
    egui::Key::Escape,
    egui::Key::Enter,
    egui::Key::Tab,
    egui::Key::Backspace,
    egui::Key::Delete,
    egui::Key::Insert,
    egui::Key::Home,
    egui::Key::End,
    egui::Key::PageUp,
    egui::Key::PageDown,
    egui::Key::ArrowUp,
    egui::Key::ArrowDown,
    egui::Key::ArrowLeft,
    egui::Key::ArrowRight,
    egui::Key::Period,
    egui::Key::Comma,
    egui::Key::Minus,
    egui::Key::Equals,
    egui::Key::Slash,
    egui::Key::Backslash,
    egui::Key::Semicolon,
    egui::Key::Quote,
    egui::Key::Backtick,
    egui::Key::OpenBracket,
    egui::Key::CloseBracket,
    egui::Key::A,
    egui::Key::B,
    egui::Key::C,
    egui::Key::D,
    egui::Key::E,
    egui::Key::F,
    egui::Key::G,
    egui::Key::H,
    egui::Key::I,
    egui::Key::J,
    egui::Key::K,
    egui::Key::L,
    egui::Key::M,
    egui::Key::N,
    egui::Key::O,
    egui::Key::P,
    egui::Key::Q,
    egui::Key::R,
    egui::Key::S,
    egui::Key::T,
    egui::Key::U,
    egui::Key::V,
    egui::Key::W,
    egui::Key::X,
    egui::Key::Y,
    egui::Key::Z,
    egui::Key::Num0,
    egui::Key::Num1,
    egui::Key::Num2,
    egui::Key::Num3,
    egui::Key::Num4,
    egui::Key::Num5,
    egui::Key::Num6,
    egui::Key::Num7,
    egui::Key::Num8,
    egui::Key::Num9,
    egui::Key::F1,
    egui::Key::F2,
    egui::Key::F3,
    egui::Key::F4,
    egui::Key::F5,
    egui::Key::F6,
    egui::Key::F7,
    egui::Key::F8,
    egui::Key::F9,
    egui::Key::F10,
    egui::Key::F11,
    egui::Key::F12,
];

fn one_gain() -> f32 {
    1.0
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: crate::theme::DEFAULT_ACCENT,
            buffer_size: 256,
            listen_while_recording: true,
            auto_save: true,
            monitor_gain: 0.75,
            playback_gain: 0.9,
            output_gain: 1.0,
            highpass_hz: 30.0,
            compressor: 0.2,
            input_device: String::new(),
            output_device: String::new(),
            min_song_secs: 8.0,
            gap_secs: 5.0,
            open_tabs: Vec::new(),
            tabs_ready: false,
            hotkeys: HotkeyMap::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
    pub recordings: Vec<Recording>,
    pub session_peaks: Vec<f32>,
    pub session_seconds: f32,
    pub session_playhead: f32,
    pub session: SessionSource,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SessionSource {
    Empty,
    Demo { seed: u32 },
    Take { recording_id: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub name: String,
    pub subtitle: String,
    pub duration: f32,
    pub peaks: Vec<f32>,
    pub initial: String,
    pub hue: f32,
    pub ready: bool,
    pub playhead: f32,
    pub source: TrackSource,
    pub stems: Option<StemSet>,
    pub name_locked: bool,
    pub live: bool,
    pub recording_id: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TrackSource {
    Demo { seed: u32, kind: DemoKind },
    Clip {
        path: PathBuf,
        start_frame: u64,
        end_frame: u64,
        sample_rate: u32,
    },
    /// In-progress region of the take still being written.
    Live {
        start_frame: u64,
        end_frame: u64,
        sample_rate: u32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StemSet {
    pub rate: u32,
    pub duration: f32,
    pub paths: [PathBuf; 4],
    pub peaks: [Vec<f32>; 4],
    pub gain: [f32; 4],
    pub mute: [bool; 4],
    pub solo: [bool; 4],
}

impl StemSet {
    pub fn effective_gains(&self) -> [f32; 4] {
        let solo = self.solo.iter().any(|flag| *flag);
        let mut gains = [0.0; 4];
        for i in 0..4 {
            if self.mute[i] || (solo && !self.solo[i]) {
                continue;
            }
            gains[i] = self.gain[i];
        }
        gains
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recording {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub sample_rate: u32,
    pub frames: u64,
    pub peaks: Vec<f32>,
    pub kept: usize,
    pub skipped: usize,
    #[serde(default)]
    pub playhead: f32,
}

impl Project {
    pub fn track(&self, id: u64) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    pub fn track_mut(&mut self, id: u64) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|track| track.id == id)
    }

    pub fn total_seconds(&self) -> f32 {
        self.tracks.iter().map(|track| track.duration).sum()
    }
}

impl Track {
    pub fn demo(
        name: &str,
        subtitle: &str,
        duration: f32,
        kind: DemoKind,
        seed: u32,
        initial: &str,
        hue: f32,
    ) -> Self {
        let points = (duration * 8.0).ceil() as usize;
        Self {
            id: next_id(),
            name: name.into(),
            subtitle: subtitle.into(),
            duration,
            peaks: demo::envelope(kind, seed, duration, points.max(2)),
            initial: initial.into(),
            hue,
            ready: true,
            playhead: 0.0,
            source: TrackSource::Demo { seed, kind },
            stems: None,
            name_locked: true,
            live: false,
            recording_id: None,
        }
    }
}

pub fn seed_projects() -> Vec<Project> {
    let jazz_tracks = vec![
        Track::demo("Track 1 - Intro Riff", "Guitar - Tyler", 72.0, DemoKind::Guitar, 11, "T", 0.08),
        Track::demo("Track 2 - Verse Practice", "Bass - Sam", 128.0, DemoKind::Bass, 22, "S", 0.58),
        Track::demo("Track 3 - Chorus Build", "Drums - Alex", 105.0, DemoKind::Drums, 33, "A", 0.12),
        Track::demo("Track 4 - Bridge Idea", "Guitar - Tyler", 56.0, DemoKind::Guitar, 44, "T", 0.78),
        Track::demo("Track 5 - Solo Take", "Guitar - Tyler", 151.0, DemoKind::Guitar, 55, "T", 0.32),
        Track::demo("Track 6 - Backing Loop", "Keys - Jordan", 202.0, DemoKind::Keys, 66, "J", 0.72),
    ];
    let jazz = Project {
        id: format!("{:x}", next_id()),
        name: "Jazz Jam".into(),
        tracks: jazz_tracks,
        recordings: Vec::new(),
        session_peaks: demo::envelope(DemoKind::Session, 7, 240.0, 1920),
        session_seconds: 240.0,
        session_playhead: 120.0,
        session: SessionSource::Demo { seed: 7 },
    };
    let rock = Project {
        id: format!("{:x}", next_id()),
        name: "Rock Rehearsal".into(),
        tracks: vec![
            Track::demo("Track 1 - Riff A", "Guitar - Maya", 134.0, DemoKind::Guitar, 81, "M", 0.04),
            Track::demo("Track 2 - Chorus", "Bass - Sam", 108.0, DemoKind::Bass, 82, "S", 0.55),
            Track::demo("Track 3 - Drum Groove", "Drums - Alex", 65.0, DemoKind::Drums, 83, "A", 0.1),
            Track::demo("Track 4 - Breakdown", "Keys - Jordan", 160.0, DemoKind::Keys, 84, "J", 0.7),
        ],
        recordings: Vec::new(),
        session_peaks: demo::envelope(DemoKind::Session, 19, 180.0, 1440),
        session_seconds: 180.0,
        session_playhead: 45.0,
        session: SessionSource::Demo { seed: 19 },
    };
    let fresh = Project {
        id: format!("{:x}", next_id()),
        name: "New Session".into(),
        tracks: Vec::new(),
        recordings: Vec::new(),
        session_peaks: Vec::new(),
        session_seconds: 30.0,
        session_playhead: 0.0,
        session: SessionSource::Empty,
    };
    vec![jazz, rock, fresh]
}

pub fn fmt_mmss(seconds: f32) -> String {
    let total = seconds.round().max(0.0) as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

pub fn fmt_hms(seconds: f32) -> String {
    let total = seconds.round().max(0.0) as u32;
    format!(
        "{:02}:{:02}:{:02}",
        total / 3600,
        (total / 60) % 60,
        total % 60
    )
}

pub fn fmt_clock(seconds: f32) -> String {
    let total = seconds.round().max(0.0) as u32;
    if total >= 3600 {
        fmt_hms(seconds)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

pub fn resample(stereo: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == 0 || to == 0 || from == to {
        return stereo.to_vec();
    }
    let frames = stereo.len() / 2;
    if frames == 0 {
        return Vec::new();
    }
    let out_frames = ((frames as f64) * to as f64 / from as f64).round() as usize;
    let mut out = vec![0.0f32; out_frames * 2];
    let last = frames - 1;
    for i in 0..out_frames {
        let src = i as f64 * from as f64 / to as f64;
        let i0 = (src.floor() as usize).min(last);
        let i1 = (i0 + 1).min(last);
        let t = (src - i0 as f64) as f32;
        for channel in 0..2 {
            let a = stereo[i0 * 2 + channel];
            let b = stereo[i1 * 2 + channel];
            out[i * 2 + channel] = a + (b - a) * t;
        }
    }
    out
}
