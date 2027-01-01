//! What the listener chose on the settings page.
use serde_json::{Value, json};
use std::{ffi::c_void, ptr::null_mut};
use windows::core::{HSTRING, PCWSTR, w};

// by hand: for three calls the registry part of the windows crate is a long build
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: isize, sub: PCWSTR, name: PCWSTR, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> u32;
    fn RegSetKeyValueW(key: isize, sub: PCWSTR, name: PCWSTR, kind: u32, data: *const c_void, len: u32) -> u32;
    fn RegDeleteKeyValueW(key: isize, sub: PCWSTR, name: PCWSTR) -> u32;
}
const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
const TEXT: u32 = 1; // REG_SZ
const ONLY_TEXT: u32 = 2; // RRF_RT_REG_SZ
const ONLY_NUMBER: u32 = 0x10; // RRF_RT_REG_DWORD

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    /// A song sent from the browser starts at once; otherwise it waits.
    pub play_sent: bool,
    /// Closing the window leaves the app in the tray.
    pub tray: bool,
    pub discord: bool,
    /// Lyrics that follow the song, looked up at lrclib.net.
    pub lyrics: bool,
    /// Skips talking and skits in music videos.
    pub skip: bool,
    /// The small player comes up for a moment when a new song starts and no window is open.
    pub popup: bool,
    pub hide_explicit: bool,
    /// Which of `ACCENTS`; the first takes the colour from the cover.
    pub accent: usize,
    pub zoom: f32,
    /// The equalizer's ten bands in decibels; all at zero means it is off and costs nothing.
    pub eq: [f32; 10],
    /// Wears the colours chosen in WinRust, where there is one.
    pub winrust: bool,
    /// Not in the file: Windows' own list of what starts with it is the setting.
    pub autostart: bool,
}

/// Where the equalizer's bands sit, and some settings of them worth having ready.
pub const BANDS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
pub const PRESETS: [(&str, [f32; 10]); 9] = [
    ("Off", [0.0; 10]),
    ("Bass boost", [6.0, 5.5, 4.5, 2.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Loud", [5.0, 4.0, 1.5, 0.0, -1.0, -0.5, 1.0, 2.5, 4.0, 4.5]),
    ("Vocals", [-3.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.5, 2.0, 0.5, 0.0]),
    ("Rock", [4.5, 3.5, 2.0, 0.5, -1.0, -0.5, 1.5, 3.0, 3.5, 3.5]),
    ("Electronic", [5.0, 4.5, 2.0, 0.0, -1.5, 1.0, 0.5, 1.5, 3.5, 4.5]),
    ("Hip-hop", [5.5, 5.0, 2.5, 2.0, -1.0, -0.5, 1.0, 0.0, 1.5, 2.5]),
    ("Treble", [0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5, 6.0]),
    ("Night", [-5.0, -4.0, -2.0, 0.0, 1.5, 2.0, 2.0, 1.0, -1.0, -3.0]),
];
/// Colours for the buttons instead of the cover's own, as red, green, blue.
pub const ACCENTS: [(&str, [f32; 3]); 9] = [
    ("From the cover", [0.0; 3]), ("Peach", [0.95, 0.80, 0.66]), ("Red", [1.0, 0.56, 0.52]), ("Pink", [1.0, 0.64, 0.80]), ("Violet", [0.80, 0.68, 1.0]),
    ("Blue", [0.58, 0.76, 1.0]), ("Mint", [0.56, 0.91, 0.78]), ("Lime", [0.79, 0.92, 0.52]), ("White", [0.93, 0.93, 0.95]),
];

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// Whether Windows shows its programs light: so it does unless told otherwise.
pub fn windows_light() -> bool {
    let (mut v, mut len) = (1u32, 4u32);
    let got = unsafe { RegGetValueW(CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme"), ONLY_NUMBER, null_mut(), (&raw mut v).cast(), &mut len) };
    got != 0 || v != 0
}

/// Whether Windows starts the app.
fn starts() -> bool { unsafe { RegGetValueW(CURRENT_USER, RUN, w!("RustTube"), ONLY_TEXT, null_mut(), null_mut(), null_mut()) == 0 } }

impl Settings {
    fn of(v: &Value) -> Settings {
        let on = |k: &str| v[k].as_bool().unwrap_or(true); // unknown or missing: as it comes
        let yes = |k: &str| v[k] == true;
        let eq = std::array::from_fn(|i| v["eq"][i].as_f64().unwrap_or(0.0).clamp(-12.0, 12.0) as f32);
        Settings {
            play_sent: on("play_sent"), tray: on("tray"), discord: on("discord"), lyrics: on("lyrics"), skip: on("skip"), winrust: on("winrust"), popup: yes("popup"), hide_explicit: yes("hide_explicit"),
            accent: v["accent"].as_u64().map_or(0, |n| n as usize).min(ACCENTS.len() - 1), zoom: v["zoom"].as_f64().unwrap_or(1.0).clamp(0.7, 1.6) as f32, eq, autostart: false,
        }
    }

    pub fn load() -> Settings {
        let v = std::fs::read(crate::pic::data_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        Settings { autostart: starts(), ..Settings::of(&v) }
    }

    /// False if something could not be written.
    pub fn save(&self) -> bool {
        let kept = crate::pic::keep("settings.json", &json!({"play_sent": self.play_sent, "tray": self.tray, "discord": self.discord, "lyrics": self.lyrics, "skip": self.skip, "winrust": self.winrust, "popup": self.popup,
            "hide_explicit": self.hide_explicit, "accent": self.accent, "zoom": self.zoom, "eq": self.eq}));
        let listed = self.autostart == starts() || unsafe {
            if self.autostart {
                std::env::current_exe().is_ok_and(|exe| {
                    let line = HSTRING::from(format!("\"{}\" --tray", exe.display()));
                    RegSetKeyValueW(CURRENT_USER, RUN, w!("RustTube"), TEXT, line.as_ptr().cast(), (line.len() as u32 + 1) * 2) == 0
                })
            } else {
                RegDeleteKeyValueW(CURRENT_USER, RUN, w!("RustTube")) == 0
            }
        };
        kept && listed
    }
}

#[test]
fn what_is_missing_or_odd_counts_as_on() {
    let s = Settings::of(&json!({"play_sent": false, "tray": "?", "accent": 99, "zoom": 50, "eq": [3, "x", 99]}));
    assert_eq!((s.play_sent, s.tray, s.discord, s.popup, s.accent, s.zoom), (false, true, true, false, ACCENTS.len() - 1, 1.6));
    assert_eq!(s.eq[..4], [3.0, 0.0, 12.0, 0.0]);
}
