//! The other end of the browser extension. The browser starts this program with the extension's address as its argument, writes one
//! message to it and reads one answer. The song goes on to the running app, which is started first if need be.
use crate::settings::Settings;
use serde_json::{Value, json};
use std::{io::{Read, Result, Write}, os::windows::process::CommandExt, process::{Command, Stdio}, time::Duration};
use windows::{
    Win32::{Foundation::{HWND, LPARAM, WPARAM}, System::{DataExchange::COPYDATASTRUCT, Threading::*}, UI::WindowsAndMessaging::*},
    core::PCWSTR,
};

/// Marks a song among the messages windows can send each other.
pub const SONG: usize = 0x5254_0001;
pub const LONGEST: usize = 1 << 16;

/// The browser's format, both ways: the length as four bytes, then JSON.
fn take(input: &mut impl Read) -> Result<Value> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let mut text = vec![0; (u32::from_ne_bytes(len) as usize).min(LONGEST)];
    input.read_exact(&mut text)?;
    Ok(serde_json::from_slice(&text)?)
}

fn give(out: &mut impl Write, v: &Value) -> Result<()> {
    let text = v.to_string();
    out.write_all(&[&(text.len() as u32).to_ne_bytes(), text.as_bytes()].concat())?;
    out.flush()
}

pub fn run(class: PCWSTR) {
    let Ok(v) = take(&mut std::io::stdin().lock()) else { return };
    let taken = if crate::api::sent(&v).is_some() { hand_over(class, &v.to_string()) } else { 0 };
    let _ = give(&mut std::io::stdout().lock(), &match taken {
        1 => json!({"ok": true, "play": Settings::load().play_sent}),
        NOBODY => json!({"ok": false, "why": "Sign in to RustTube first"}),
        _ => json!({"ok": false}),
    });
}

/// What the app answers when it has no account to play with.
pub const NOBODY: usize = 2;

/// The app's answer: 1 if it has taken the song, 0 if it did not answer.
fn hand_over(class: PCWSTR, text: &str) -> usize {
    unsafe {
        let find = || FindWindowW(class, None).ok();
        let app: Option<HWND> = find().or_else(|| {
            start().ok()?;
            (0..200).find_map(|_| { std::thread::sleep(Duration::from_millis(30)); find() })
        });
        let Some(app) = app else { return 0 };
        let _ = AllowSetForegroundWindow(ASFW_ANY); // the click was in the browser: pass its right to come forward on
        let song = COPYDATASTRUCT { dwData: SONG, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
        let mut taken = 0;
        if SendMessageTimeoutW(app, WM_COPYDATA, WPARAM(0), LPARAM(&song as *const _ as isize), SMTO_ABORTIFHUNG, 4000, Some(&mut taken)).0 == 0 { 0 } else { taken }
    }
}

/// Starts the app without a window. It has to outlive this program, which the browser may put into a job of its own.
fn start() -> Result<()> {
    let exe = std::env::current_exe()?;
    let go = |flags: PROCESS_CREATION_FLAGS| Command::new(&exe).arg("--tray").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags.0).spawn();
    go(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| go(PROCESS_CREATION_FLAGS(0))).map(|_| ())
}

#[test]
fn the_browsers_format_goes_both_ways() {
    let mut wire = vec![];
    give(&mut wire, &json!({"video": "dQw4w9WgXcQ"})).unwrap();
    assert_eq!(&wire[..4], &23u32.to_ne_bytes());
    assert_eq!(take(&mut wire.as_slice()).unwrap()["video"], "dQw4w9WgXcQ");
    assert!(take(&mut [255, 255, 255, 255, b'{'].as_slice()).is_err(), "a length that is a lie");
    assert!(take(&mut [2, 0, 0, 0, b'{', b'{'].as_slice()).is_err());
}
