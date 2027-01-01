//! The look chosen in WinRust, the owner's desktop. Its programs share it through small files and tell each other when it changes; read
//! here, so RustTube can wear the same colours. Names, colours and rules as in WinRust's own source (common/src/style, MIT licence,
//! (c) 2026 Lemxy).
use crate::gfx::C;
use std::path::PathBuf;
use windows::{Win32::UI::WindowsAndMessaging::RegisterWindowMessageW, core::w};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub bg: C, /** What lies on the background: a bar, a menu. */ pub card: C, pub text: C, pub accent: C, /** Dark words on a light ground. */ pub light: bool }

/// Name, background, accent, text.
const STYLES: [(&str, u32, u32, u32); 15] = [
    ("normal", 0x161618, 0x0A84FF, 0xF5F5F7), ("terminal", 0x080B09, 0x4ADE80, 0xCCE8D4), ("dock", 0x111219, 0x7C86FF, 0xF0F1F6), ("tiling", 0x101114, 0xF5B652, 0xE0E2E7),
    ("road", 0xF7F5F0, 0xB08634, 0x1C1A16), ("ruby", 0x1A070D, 0xE83454, 0xFCEEF1), ("win98", 0xC0C0C0, 0x000080, 0x000000), ("win7", 0x263E5C, 0x70C8FF, 0xFFFFFF),
    ("win7-dark", 0x12141A, 0x589CFF, 0xF3F5F9), ("win11-light", 0xF3F3F3, 0x0067C0, 0x1A1A1A), ("win11-dark", 0x202020, 0x60CDFF, 0xFFFFFF), ("oxid", 0x1E1E20, 0x0A84FF, 0xF2F2F7),
    ("sakura", 0xFDF0F5, 0xD63379, 0x3A1828), ("lagoon", 0x061E22, 0x2DD4BF, 0xE2FAF7), ("caelestia", 0x131318, 0xBEC2FF, 0xE5E1E9),
];
/// The atmospheres of the normal style (Matrix, Glacier, Amber, Iris, Clay): background, card, accent, text.
const AIRS: [(u32, u32, u32, u32); 5] = [
    (0x2B2B2B, 0x323232, 0x53B559, 0xB8FFCA), (0x1A222C, 0x222D39, 0x66B7EE, 0xC1E8FF), (0x2B2521, 0x352E27, 0xE9A94C, 0xFFE0A6), (0x25222F, 0x302A3B, 0xB192EE, 0xE6D7FF), (0x191919, 0x202020, 0xD97757, 0xEFEFEF),
];

/// Never the exact white: that one is `WHITE`, which stands for the colour of the words.
fn hex(v: u32) -> C { let ch = |s: u32| (v >> s & 255) as f32 / 255.0; C(ch(16), ch(8), ch(0).min(0.999), 1.0) }

/// What WinRust sends to every window when its look has changed.
pub fn message() -> u32 { unsafe { RegisterWindowMessageW(w!("WinRustStyleChanged")) } }

/// None where there is no WinRust.
pub fn look() -> Option<Look> {
    let dir = |var: &str| std::env::var_os(var).map(PathBuf::from);
    let shared = dir("ProgramData")?.join("WinRust");
    if !shared.is_dir() { return None }
    let file = |name: &str| std::fs::read_to_string(match name { "atmosphere.txt" => dir("APPDATA")?.join("WinRust"), "caelestia-colors.txt" => dir("LOCALAPPDATA")?, _ => shared.clone() }.join(name)).ok();
    Some(look_of(file, crate::settings::windows_light()))
}

/// `file` reads one of WinRust's files; `day`: Windows shows its programs light.
pub fn look_of(file: impl Fn(&str) -> Option<String>, day: bool) -> Look {
    let read = |name: &str| file(name).unwrap_or_default();
    let named = |name: &str| STYLES.iter().position(|s| s.0.eq_ignore_ascii_case(name.trim())).unwrap_or(if name.trim().eq_ignore_ascii_case("macos") { 11 } else { 0 });
    // a pair of looks that follows Windows' own light and dark: a saved one by its name, or a style by a tab and its name
    let (pair, saved) = (read("windows-looks.txt"), read("themes.txt"));
    let half = |key: &str| {
        let name = pair.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).filter(|n| !n.is_empty())?;
        if let Some(own) = name.strip_prefix('\t') { return Some((named(own), String::new())) }
        saved.trim_start_matches('\u{feff}').lines().map(|l| l.split('\t').collect::<Vec<_>>()).find(|f| f[0] == name && f.len() > 2).map(|f| (named(f[1]), f.get(3).unwrap_or(&"").to_string()))
    };
    let (style, colors) = match (half("light"), half("dark")) {
        (Some(l), Some(d)) => if day { l } else { d },
        _ => {
            let style = named(&read("style.txt"));
            // that one takes its colours from the wallpaper; chosen ones win over them
            (style, if STYLES[style].0 == "caelestia" { read("caelestia-colors.txt") + "\n" } else { String::new() } + &read("colors.txt"))
        }
    };
    let (name, mut bg, mut accent, mut text) = STYLES[style];
    if name == "normal" && let Some(a) = read("atmosphere.txt").lines().find_map(|l| l.trim().strip_prefix("theme=")?.parse::<usize>().ok()).and_then(|n| AIRS.get(n.wrapping_sub(1))) {
        return Look { bg: hex(a.0), card: hex(a.1), accent: hex(a.2), text: hex(a.3), light: false };
    }
    let bright = match read("glass.txt").lines().find_map(|l| l.trim().strip_prefix("appearance=")?.parse().ok()).unwrap_or(2) { 0 => true, 1 => false, _ => day };
    if name == "oxid" && bright { (bg, accent, text) = (0xECEEF2, 0x007AFF, 0x1C1C1E); }
    for (key, v) in colors.split(['\n', ';']).filter_map(|p| p.split_once('=')) {
        let Ok(v) = u32::from_str_radix(v.trim(), 16) else { continue };
        match key.trim() { _ if v > 0xFFFFFF => {} "bg" => bg = v, "accent" => accent = v, "text" => text = v, _ => {} }
    }
    let (bg, text) = (hex(bg), hex(text));
    let light = bg.shine() > text.shine();
    Look { bg, card: if light { C(1.0, 1.0, 0.999, 1.0) } else { bg.mix(text, 0.06) }, text, accent: hex(accent), light }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(files: &[(&str, &str)], day: bool) -> Look { look_of(|n| files.iter().find(|f| f.0 == n).map(|f| f.1.to_string()), day) }

    #[test]
    fn every_way_to_choose_a_look() {
        assert_eq!(with(&[], true).bg, hex(0x161618), "nothing chosen");
        assert_eq!(with(&[("atmosphere.txt", "theme=4\nscenery=true\ntransparency=0\ngrain=0\n")], true).accent, hex(0xB192EE), "Iris");
        assert_eq!(with(&[("atmosphere.txt", "theme=4\n"), ("style.txt", "ruby\r\n")], true).accent, hex(0xE83454), "an atmosphere belongs to the normal style");
        assert_eq!(with(&[("atmosphere.txt", "theme=9\n")], true).bg, hex(0x161618), "one this version does not know");
        let mine = with(&[("style.txt", "Dock"), ("colors.txt", "bg=F0F0F0\naccent=zz\ntext=101010\nline=1000000\n")], true);
        assert_eq!((mine.bg, mine.accent, mine.light), (hex(0xF0F0F0), hex(0x7C86FF), true));
        assert_eq!((with(&[("style.txt", "macos")], true).light, with(&[("style.txt", "oxid"), ("glass.txt", "tint=3\nappearance=1\n")], true).light), (true, false));
        let wall = [("style.txt", "caelestia"), ("caelestia-colors.txt", "bg=202030\naccent=FFAA00"), ("colors.txt", "accent=00FF00")];
        assert_eq!((with(&wall, true).bg, with(&wall, true).accent), (hex(0x202030), hex(0x00FF00)));
        let white = with(&[("style.txt", "road"), ("colors.txt", "bg=FFFFFF\naccent=FFFFFF\n")], true);
        assert!(white.bg != crate::gfx::WHITE && white.accent != crate::gfx::WHITE, "a white ground must not turn into the colour of the words");
        let pair = [("windows-looks.txt", "light=\tsakura\ndark=Night = ink\n"), ("themes.txt", "Other\truby\t100\t\nNight = ink\tdock\t85\taccent=123456;\n"), ("style.txt", "ruby")];
        assert_eq!((with(&pair, true).accent, with(&pair, false).accent), (hex(0xD63379), hex(0x123456)));
        assert_eq!(with(&pair[..1], false).bg, hex(0x161618), "half a pair is none");
    }

    #[test]
    fn words_can_be_read_in_every_look() {
        let far = |a: C, b: C| { let (x, y) = (a.shine(), b.shine()); (x.max(y) + 0.05) / (x.min(y) + 0.05) };
        let airs = (1..=AIRS.len()).map(|n| with(&[("atmosphere.txt", &format!("theme={n}"))], true));
        for l in STYLES.iter().map(|s| with(&[("style.txt", s.0)], true)).chain(airs) {
            assert!(far(l.text, l.bg) > 7.0 && far(l.text, l.card) > 7.0, "{l:?}");
            assert!(far(l.accent.on_it(), l.accent) > 2.9, "{l:?}");
            for n in 1..crate::settings::ACCENTS.len() { let c = crate::app::chosen(n, l.light); assert!(far(c, l.bg) > 3.0 && far(c.on_it(), c) > 2.9, "{n} on {l:?}"); }
        }
    }
}
