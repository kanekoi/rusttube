//! RustTube: a native YouTube Music player. This file is the window, the message loop and the traffic between the screens
//! and the music page.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod app;
mod clip;
mod discord;
mod engine;
mod gfx;
mod http;
mod icons;
mod lyrics;
mod model;
mod pic;
mod queue;
mod sender;
mod settings;
mod skip;
mod tray;
mod ui;
mod winrust;

use app::{App, Status, WinAct};
use engine::{Engine, Msg};
use model::*;
use queue::More;
use serde_json::{Value, json};
use settings::Settings;
use std::{cell::{Cell, RefCell}, collections::{HashMap, VecDeque}, rc::Rc, sync::mpsc, time::{Duration, Instant}};
use ui::{Cursor, Key, Press};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::{InvalidateRect, ScreenToClient, ValidateRect}},
        System::{Com::*, DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::{CreateMutexW, INFINITE}},
        UI::{Controls::{MARGINS, WM_MOUSELEAVE}, HiDpi::*, Input::KeyboardAndMouse::*, Shell::{NIN_SELECT, ShellExecuteW}, WindowsAndMessaging::*},
    },
    core::*,
};

const WAKE: u32 = WM_APP + 1; // a picture is ready
const SHOW: u32 = WM_APP + 2; // a second start, or this program itself, asks for one of the faces below
const TRAY: u32 = WM_APP + 3; // the mouse is at the tray icon
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const MEANWHILE: usize = 1; // the timer that stands in for the message loop

/// What of the app is to be seen: the window, the small player at the tray, or only the icon there.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Face { Gone, Full, Mini, /** The small player, only to show something: it does not take the keyboard and leaves by itself. */ Peek, Quit }
const FACES: [Face; 5] = [Face::Gone, Face::Full, Face::Mini, Face::Peek, Face::Quit];

/// What an answer from the page was asked for.
enum Want {
    Clock, Js, /** `args`: the question itself, to put it again should the page be lost before it has answered. */ Queue { turn: u32, video: String, shuffle: bool, args: Value }, MoreQueue(u32, More), /** A whole list for the queue; it comes in parts. */ AddTo { next: bool, name: String, have: Vec<Track> }, Page(Go), /** More of a page, and the mark it was asked for with. */ More(Go, String), Hints(String), LyricsTab(String), LyricsText(String),
    /** A song the player has to take. */ Load(String), Blend(u32), Playlists(String), /** Something in the account was changed: what to say then. */ Done(String), /** A heart, and how it should be now. */ Like(String, bool), Nothing,
}

/// What other places on the net know about a song, brought by a thread of its own.
enum Found { Lyrics(String, Option<Lyrics>), Parts(String, Vec<(f32, f32)>) }

/// The parts of the song `id` that are talk and not music: all of them, and those that were not skipped yet.
#[derive(Default)]
struct Parts { id: String, all: Vec<(f32, f32)>, left: Vec<(f32, f32)> }

/// Mouse input in the order it came.
enum Ev { At((f32, f32)), Button(bool), Right }

struct State {
    hwnd: HWND, app: App, engine: Option<Engine>, wants: HashMap<u32, Want>, events: VecDeque<Ev>, dirty: bool, resized: bool,
    /// What has to wait until the page can do it.
    held: Vec<(String, Value, Want)>,
    can_fetch: bool, can_play: bool,
    /// When the last frame was drawn, and when the next one is due although nobody touched anything.
    last: Instant,
    due: Option<Instant>,
    /// When the music page is started: a moment after the window has its first picture.
    start: Option<Instant>,
    /// The page could not be reached: when to try again, and how often that has failed.
    retry: Option<Instant>,
    misses: u32,
    /// Until when the page, and then its player, has to be there. A site that changed inside would otherwise never say anything.
    limit: Option<Instant>,
    /// How often the page has crashed lately, and whether a song was on when it did.
    crashes: VecDeque<Instant>,
    resume: bool,
    face: Face,
    place: Option<WINDOWPLACEMENT>,
    /// The small player goes away by itself at this moment; and when it last went because something else was clicked.
    fold: Option<Instant>,
    folded: Option<Instant>,
    /// The press on the tray icon has closed the small player: letting go must not open it again.
    closing: bool,
    /// The taskbar was not there yet: when to try again to put the icon on it.
    icon: Option<Instant>,
    shot: Option<(String, Instant)>,
    /// Counts what the user started, so the answer to an older click cannot replace a newer one.
    turn: u32,
    /// The queue ended before more songs arrived: go on as soon as they do.
    hungry: bool,
    loaded_at: Instant,
    /// Songs in a row that could not be played; and whether the one that is on was chosen by itself and not as part of a list.
    fails: u32,
    single: bool,
    /// The song that was refused once and is being tried a second time.
    again: String,
    /// The listener has paused the song that is on.
    hushed: bool,
    discord: discord::Discord,
    /// Stands for what was written down last, and what the tray icon says.
    kept: u64,
    tip: String,
    found: (mpsc::Sender<Found>, mpsc::Receiver<Found>),
    parts: Parts,
    /// When the listener last did something in the window.
    used: Instant,
    mute: bool,
    /// Developer runs: the window is off screen and takes pictures on request.
    test: bool,
    lab: bool,
    dry: Option<Dry>,
}

/// Developer runs with RT_DRY: songs are only pretended to play and nothing is changed in the account. Such a copy can run next to the
/// owner's own.
struct Dry { id: String, at: f32, since: Instant, on: bool, told: Instant }
impl Dry {
    fn now(&self) -> f32 { self.at + if self.on { self.since.elapsed().as_secs_f32() } else { 0.0 } }

    /// The answer the page would have given; None for what only reads and may really be asked.
    fn ask(&mut self, op: &str, args: &Value) -> Option<Value> {
        let t = |k: &str| args[k].as_f64().unwrap_or(0.0) as f32;
        let now = self.now();
        match op {
            "load" => (self.id, self.at, self.on) = (args["video"].as_str().unwrap_or("").into(), t("at"), true),
            "toggle" => (self.at, self.on) = (now, args["play"] == true),
            "seek" => self.at = t("t"),
            "volume" | "speed" => return Some(json!({"ok": null})),
            "clock" => return Some(json!({"ok": now})),
            "fetch" if ["/like/", "/browse/edit_playlist", "/playlist/create", "/playlist/delete"].iter().any(|p| args["ep"].as_str().is_some_and(|e| e.starts_with(p))) => return Some(json!({"ok": {"status": "STATUS_SUCCEEDED"}})),
            _ => return None,
        }
        (self.since, self.told) = (Instant::now(), Instant::now() - Duration::from_secs(9));
        Some(json!({"ok": null}))
    }
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });
thread_local!(static GIVE_WAY: Cell<bool> = const { Cell::new(false) });
thread_local!(static TASKBAR: Cell<u32> = const { Cell::new(0) });
thread_local!(static DESK: Cell<u32> = const { Cell::new(0) }); // WinRust says that its look has changed

/// Runs `f` on the state unless it is already in use: Windows can call the window back from inside another call.
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn ms_since_start() -> f64 {
    let (mut born, mut a, mut b, mut c) = Default::default();
    unsafe {
        let _ = windows::Win32::System::Threading::GetProcessTimes(windows::Win32::System::Threading::GetCurrentProcess(), &mut born, &mut a, &mut b, &mut c);
        let now = windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime();
        let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        t(now).saturating_sub(t(born)) as f64 / 1e4
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |k: &str| args.iter().any(|a| a == k);
    let value = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1).cloned());
    let dry = has("--far") && std::env::var_os("RT_DRY").is_some();
    // another developer run: a signed-out profile of its own (LOCALAPPDATA says where), to measure real songs next to the owner's copy
    let lab = has("--far") && std::env::var_os("RT_LAB").is_some();
    let class = if dry { w!("RustTubeDry") } else if lab { w!("RustTubeLab") } else { w!("RustTube") };
    if args.first().is_some_and(|a| a.starts_with("chrome-extension://")) { sender::run(class); return Ok(()) }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let test = has("--far");
        let once = CreateMutexW(None, false, if dry { w!("Local\\RustTubeDry") } else if lab { w!("Local\\RustTubeLab") } else { w!("Local\\RustTube") })?;
        let face = if has("--quit") { Face::Quit } else if has("--mini") { Face::Mini } else if has("--tray") { Face::Gone } else { Face::Full };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if face == Face::Gone { return Ok(()) }
            // the other one may have started only a moment ago and have no window yet
            for _ in 0..40 {
                if let Ok(h) = FindWindowW(class, None) {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    let _ = PostMessageW(Some(h), SHOW, WPARAM(face as usize), LPARAM(0));
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Ok(());
        }
        if face == Face::Quit { return Ok(()) }
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class, hIcon: LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default(), style: CS_DBLCLKS, ..Default::default() });
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        DESK.set(winrust::message());
        let k = GetDpiForSystem() as f32 / 96.0;
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&mut work as *mut RECT).cast()), Default::default())?;
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let (w, h) = (((1280.0 * k) as i32).min(ww * 94 / 100), ((820.0 * k) as i32).min(wh * 94 / 100));
        let hwnd = CreateWindowExW(if test { WS_EX_TOOLWINDOW } else { WINDOW_EX_STYLE(0) }, class, w!("RustTube"), WS_OVERLAPPEDWINDOW, if test { -4000 } else { work.left + (ww - w) / 2 }, work.top + (wh - h) / 2, w, h, None, None, Some(inst), None)?;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(), 4); // the small player has no frame that would bring them
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 1 }); // keeps the shadow

        let settings = Settings::load();
        let mut ui = ui::Ui::new(gfx::Gfx::new(hwnd)?);
        ui.g.zoom = settings.zoom;
        let _ = ui.g.resize();
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&mut anim as *mut BOOL).cast()), Default::default());
        ui.calm = !anim.as_bool(); // Windows' own "show animations" switch
        let now = Instant::now();
        let mut st = State {
            hwnd, app: App::new(ui, pic::Pics::new(hwnd, WAKE), settings), engine: None, wants: HashMap::new(), events: VecDeque::new(), dirty: true, resized: false, held: vec![], can_fetch: false, can_play: false,
            last: now, due: None, start: Some(now + Duration::from_millis(if face == Face::Gone { 0 } else { 150 })), retry: None, misses: 0, limit: None, crashes: VecDeque::new(), resume: false,
            face: Face::Gone, place: None, fold: None, folded: None, closing: false, icon: None, shot: None, turn: 0, hungry: false, loaded_at: now - Duration::from_secs(9), fails: 0, single: false, again: String::new(), hushed: false,
            discord: discord::Discord::start(settings.discord && (!test || std::env::var_os("RT_DISCORD").is_some())), kept: 0, tip: String::new(), found: mpsc::channel(), parts: Default::default(), used: now, mute: has("--mute"), test, lab,
            dry: dry.then(|| Dry { id: String::new(), at: 0.0, since: now, on: false, told: now }),
        };
        let mut first = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(hwnd, &mut first).is_ok() { st.place = Some(first); }
        st.recall();
        st.dress();
        st.app.open = has("--stage"); // developer pictures of the full-window player
        if let Some(p) = value("--shot") {
            let after = value("--after").and_then(|s| s.parse().ok()).unwrap_or(9.0);
            st.shot = Some((p, now + Duration::from_secs_f32(after)));
        }
        STATE.with(|s| *s.borrow_mut() = Some(st));
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if !test && !tray::add(hwnd, TRAY) { with(|s| s.icon = Some(now + Duration::from_secs(2))); } // the small player goes to where the icon is
        put(hwnd, face, None);
        if test { println!("[first picture after {:.0} ms]", ms_since_start()); }
        std::thread::spawn(|| pic::tidy(400 << 20));
        run(hwnd);
        if !test { tray::remove(hwnd); }
        STATE.with(|s| if let Some(mut s) = s.borrow_mut().take() && let Some(e) = s.engine.as_mut() { e.close() });
        if GIVE_WAY.get() {
            let _ = CloseHandle(once);
            let _ = std::process::Command::new(std::env::var("LOCALAPPDATA").unwrap_or_default() + "\\Programs\\RustTube\\rusttube.exe").spawn();
        }
        Ok(())
    }
}

/// Shows another face of the app. Never called while the state is in use: Windows calls the window back from in here.
unsafe fn put(hwnd: HWND, to: Face, click: Option<POINT>) {
    unsafe {
        let Some((was, test, quiet)) = with(|s| (s.face, s.test, s.test)) else { return };
        if to == Face::Quit { let _ = DestroyWindow(hwnd); return }
        if was == Face::Full {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(hwnd, &mut p).is_ok() { with(|s| s.place = Some(p)); }
        }
        let small = matches!(to, Face::Mini | Face::Peek);
        let was_small = matches!(was, Face::Mini | Face::Peek);
        with(|s| {
            s.face = to;
            s.fold = (to == Face::Peek).then(|| Instant::now() + Duration::from_secs(7));
            s.app.mini = small;
            s.app.ui.mouse = (-1.0, -1.0);
            s.events.clear();
            if small && !was_small { s.app.greet_small(); }
        });
        if to == Face::Gone {
            let _ = ShowWindow(hwnd, SW_HIDE);
            with(|s| { s.remember(true); if let Some(e) = &s.engine { e.tidy_soon(); } });
            return;
        }
        if to == Face::Full && was == Face::Full && IsWindowVisible(hwnd).as_bool() {
            if IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); }
            let _ = SetForegroundWindow(hwnd);
            return;
        }
        if small && was_small && IsWindowVisible(hwnd).as_bool() { if to == Face::Mini { let _ = SetForegroundWindow(hwnd); } return }
        // another kind of window: changed while it is hidden, drawn once, and only then shown, so it comes up finished. Hiding takes the focus
        // from it, and for the small player that would mean somebody had clicked elsewhere: so at that moment it is none yet
        with(|s| s.face = Face::Gone);
        let _ = ShowWindow(hwnd, SW_HIDE);
        with(|s| s.face = to);
        let tool = WS_EX_TOOLWINDOW.0 as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, if small { WS_POPUP } else { WS_OVERLAPPEDWINDOW }.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if small { tool | WS_EX_TOPMOST.0 as isize } else if test { tool } else { 0 });
        let mut open = SW_SHOWNORMAL;
        if small {
            let k = GetDpiForWindow(hwnd) as f32 / 96.0 * with(|s| s.app.ui.g.zoom).unwrap_or(1.0);
            let (w, h) = ((App::SMALL.0 * k).round() as i32, (App::SMALL.1 * k).round() as i32);
            let (x, y) = tray::spot(hwnd, click, w, h, (12.0 * k) as i32);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), if test { -4000 } else { x }, y, w, h, SWP_FRAMECHANGED | SWP_NOACTIVATE);
        } else {
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if let Some(mut p) = with(|s| s.place).flatten() {
                if p.showCmd == SW_SHOWMAXIMIZED.0 as u32 || p.showCmd == SW_SHOWMINIMIZED.0 as u32 && p.flags.contains(WPF_RESTORETOMAXIMIZED) { open = SW_SHOWMAXIMIZED; }
                p.showCmd = SW_HIDE.0 as u32;
                let _ = SetWindowPlacement(hwnd, &p);
            }
        }
        with(|s| { (s.resized, s.dirty) = (true, true); s.frame(false); });
        if quiet || to == Face::Peek { open = SW_SHOWNOACTIVATE; }
        let _ = ShowWindow(hwnd, open);
        if !quiet && to != Face::Peek { let _ = SetForegroundWindow(hwnd); }
    }
}

unsafe fn run(hwnd: HWND) {
    let mut msg = MSG::default();
    loop {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { return }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while let Some(m) = engine::inbox() { with(|s| s.hear(m)); }
            with(State::take_found);
            if IsIconic(hwnd).as_bool() && with(|s| s.test).unwrap_or(false) { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); } // "show desktop" must not stop a test
            let shown = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
            let more = with(|s| { s.tend(); s.flush(); shown && s.frame(true) }).unwrap_or(false);
            if let Some(a) = with(|s| s.app.act.take()).flatten() {
                match a {
                    WinAct::Min => { let _ = ShowWindow(hwnd, SW_MINIMIZE); }
                    WinAct::Max => { let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                    WinAct::Close => { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                    WinAct::Full => put(hwnd, Face::Full, None),
                    WinAct::Peek => if with(|s| matches!(s.face, Face::Gone | Face::Peek)).unwrap_or(false) { put(hwnd, Face::Peek, None) }, // not over another one that was opened since
                }
                continue;
            }
            with(State::asked_shot);
            if more { continue }
            // Nothing moves: sleep until something happens, or until the clock on screen has to move on.
            let wait = with(|s| s.pause(shown)).unwrap_or(500);
            MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            with(|s| if s.due.is_some_and(|d| Instant::now() >= d) { s.dirty = true });
        }
    }
}

impl State {
    /// What the last session left: its pages and the song that was on. They are there before YouTube has answered at all.
    fn recall(&mut self) {
        let read = |name: &str| std::fs::read(pic::data_dir().join(name)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        for (go, name) in [(Go::Home, "home.json"), (Go::Library, "library.json")] {
            if let Some(p) = read(name).map(|v| api::page(&v)).filter(|p| !p.shelves.is_empty()) { self.app.pages.insert(go, Load::Ready(Rc::new(p))); }
        }
        if let Some(v) = read("last.json") { api::load_queue(&v, &mut self.app.player); }
    }

    /// Puts on the colours of the owner's desktop, or the app's own.
    fn dress(&mut self) {
        // developer runs can try any look: RT_LOOK=sakura, or a number for one of the normal style's atmospheres
        let tried = std::env::var("RT_LOOK").ok().filter(|_| self.test).map(|l| winrust::look_of(|f| match f { "style.txt" => Some(l.clone()), "atmosphere.txt" => Some(format!("theme={l}")), _ => None }, true));
        let there = tried.or_else(winrust::look);
        self.app.desk = there.is_some();
        self.app.look = there.filter(|_| self.app.settings.winrust);
        let light = self.app.look.is_some_and(|l| l.light);
        let edge = self.app.look.map_or(gfx::C(0.157, 0.125, 0.141, 1.0), |l| l.bg.mix(l.text, 0.14));
        let (dark, edge) = (BOOL(!light as i32), COLORREF([edge.2, edge.1, edge.0].iter().fold(0, |k, v| k << 8 | (v * 255.0) as u32)));
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const BOOL).cast(), 4);
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_BORDER_COLOR, (&edge as *const COLORREF).cast(), 4);
        }
        self.dirty = true;
    }

    /// Writes down what is on, for the next start: when it changed, every half minute while it plays, and when the app goes out of sight.
    fn remember(&mut self, now: bool) {
        let p = &self.app.player;
        if p.track.is_none() { return }
        let ids: Vec<&str> = p.queue.iter().map(|t| t.id.as_str()).collect();
        let is = ui::id((ids, p.index, p.playing, p.repeat as u8, p.shuffle, p.own, (p.now() / 30.0) as u32));
        if self.test || !now && is == self.kept { return }
        self.kept = is;
        pic::keep("last.json", &api::save_queue(p));
    }

    fn start_engine(&mut self) {
        if let Some(mut e) = self.engine.take() { e.close(); }
        (self.start, self.retry, self.limit) = (None, None, Some(Instant::now() + Duration::from_secs(30)));
        self.app.status = Status::Starting;
        let diet = if self.test { engine::Diet::from_env() } else { engine::Diet::normal() };
        match Engine::start(self.mute, diet) { Ok(e) => self.engine = Some(e), Err(e) => self.app.status = Status::Down(e.message()) }
    }

    /// The music page once more, or the whole engine if it never got that far.
    fn once_more(&mut self) {
        match &self.engine { Some(e) if e.alive() => { e.again(); self.limit = Some(Instant::now() + Duration::from_secs(30)); } _ => self.start_engine() }
    }

    /// Somebody wants something and the page is not there: no waiting for the next try.
    fn hurry(&mut self) {
        if self.can_fetch || !matches!(self.app.status, Status::Down(_)) { return }
        if (self.retry.is_some() || self.limit.is_some()) && self.engine.as_ref().is_some_and(Engine::alive) {
            if self.retry.is_some() { self.retry = Some(Instant::now()); }
            self.app.status = Status::Starting;
        } else { self.let_go(); self.start_engine(); }
    }

    /// What is due by the clock.
    fn tend(&mut self) {
        let now = Instant::now();
        let due = |t: &mut Option<Instant>| t.take_if(|t| *t <= now).is_some();
        if due(&mut self.start) { self.start_engine(); }
        if due(&mut self.icon) { if tray::add(self.hwnd, TRAY) { self.tip.clear(); self.tell(); } else { self.icon = Some(now + Duration::from_secs(3)); } }
        if due(&mut self.retry) { self.once_more(); }
        if due(&mut self.limit) {
            let why = "YouTube Music didn't open. Press \u{201C}Try again\u{201D}, or close RustTube and open it again.";
            self.app.say(if self.can_fetch { "The player of YouTube Music didn't start. Trying again." } else { "YouTube Music didn't open." });
            // the pages are there but the player is not: all of it once more, a few times at most
            if self.can_fetch { self.lost(true); } else {
                self.app.status = Status::Down(why.into());
                self.retry = Some(now + Duration::from_secs(60));
                self.held.retain(|h| h.0 == "fetch");
                let p = &mut self.app.player;
                (p.playing, p.waiting, p.loaded) = (false, false, false);
            }
            self.dirty = true;
        }
        if self.fold.is_some_and(|t| t <= now) {
            // not while the mouse is on it
            if self.app.ui.mouse.0 >= 0.0 { self.fold = Some(now + Duration::from_secs(2)); } else { self.fold = None; self.ask_for(Face::Gone); }
        }
        if let Some(d) = self.dry.as_mut().filter(|d| !d.id.is_empty() && d.told.elapsed() > Duration::from_millis(900)) {
            d.told = now;
            let (id, t, on) = (d.id.clone(), d.now(), d.on);
            let secs = self.app.player.secs.max(20.0);
            if on && t >= secs { d.id.clear(); self.hear(Msg::Said(json!({"ev": "ended", "id": id}).to_string())); }
            else { self.playing(&json!({"id": id, "playing": on, "wait": false, "secs": secs, "volume": self.app.player.volume * 100.0, "t": t})); }
            self.dirty = true;
        }
        let p = &self.app.player;
        if p.playing && !p.waiting && !p.ad {
            let t = p.now();
            if let (Some(a), Some(b)) = p.ab && t >= b { self.seek(a); }
            else if let Some(i) = self.parts.left.iter().position(|x| t >= x.0 && t < x.1 - 0.8) && p.track.as_ref().is_some_and(|t| t.id == self.parts.id) {
                let (end, secs) = (self.parts.left.remove(i).1, p.secs); // only once: who goes back wants to hear it
                if secs <= 0.0 || end <= secs - 2.0 { self.seek(end); }
                else if self.app.sleep == Sleep::AfterSong { self.seek(end.min(secs - 0.3)); } // to its very end, where the timer stops the music
                else { self.go_on(true); }
                self.app.say("Skipped a part without music");
                self.dirty = true;
            }
        }
        if let Sleep::At(t) = self.app.sleep && t <= now {
            self.app.sleep = Sleep::Off;
            self.resume = false;
            if self.app.player.playing { self.press_play(); }
        }
    }

    /// Asks another place on the net about a song, on a thread of its own.
    fn find(&self, job: impl FnOnce() -> Found + Send + 'static) {
        let (to, hwnd) = (self.found.0.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let _ = to.send(job());
            let _ = unsafe { PostMessageW(Some(HWND(hwnd as _)), WAKE, WPARAM(0), LPARAM(0)) };
        });
    }

    fn take_found(&mut self) {
        while let Ok(f) = self.found.1.try_recv() {
            self.dirty = true;
            match f {
                Found::Lyrics(id, Some(l)) => self.lyrics(&id, l),
                Found::Lyrics(id, None) => self.site_lyrics(id),
                Found::Parts(id, all) => if self.app.player.track.as_ref().is_some_and(|t| t.id == id) { self.parts = Parts { id, left: all.clone(), all }; },
            }
        }
    }

    /// The lyrics YouTube Music itself has: without times.
    fn site_lyrics(&mut self, id: String) {
        self.ask("fetch", json!({"ep": "/next", "body": {"videoId": id, "isAudioOnly": true}, "only": ["watchNextTabbedResultsRenderer"], "fields": api::LYRICS_FIELDS}), Want::LyricsTab(id));
    }

    fn seek(&mut self, t: f32) {
        let p = &mut self.app.player;
        (p.pos, p.seen) = (t, Instant::now());
        if p.loaded { self.ask("seek", json!({"t": t}), Want::Nothing); } // otherwise it starts there
    }

    fn ask_for(&self, f: Face) { let _ = unsafe { PostMessageW(Some(self.hwnd), SHOW, WPARAM(f as usize), LPARAM(0)) }; }

    /// How long the window may sleep, in milliseconds. Nothing on screen moves until then, so nothing is drawn either.
    fn pause(&mut self, shown: bool) -> u32 {
        let now = Instant::now();
        self.due = None;
        if shown {
            let p = &self.app.player;
            // counted from the last frame: waking up in between must not push the next one further away
            let mut s = if p.playing && !p.waiting || self.app.ui.focus != 0 || self.shot.is_some() { 0.25 } else { f32::INFINITY };
            s = s.min(self.app.ui.wake);
            if s.is_finite() { self.due = Some(self.last + Duration::from_secs_f32(s)); }
            if p.playing && self.app.open && let Lyrics::Timed(l) = &self.app.lyrics {
                // wake exactly when the next line is sung
                let at = p.now() + 0.12;
                if let Some(n) = l.iter().find(|l| l.at > at) {
                    let sung = now + Duration::from_secs_f32(((n.at - at) / p.rate).max(0.015));
                    self.due = Some(self.due.map_or(sung, |d| d.min(sung)));
                }
            }
        }
        let nap = if let Sleep::At(t) = self.app.sleep { Some(t) } else { None };
        // the next place in the song where something has to happen
        let p = &self.app.player;
        let at = p.now();
        let jump = Some(p).filter(|p| p.playing && !p.waiting).and_then(|p| {
            let part = self.parts.left.iter().map(|x| x.0).filter(|s| *s >= at).min_by(f32::total_cmp);
            let turn = p.ab.1.filter(|b| p.ab.0.is_some() && *b >= at);
            [part, turn].into_iter().flatten().min_by(f32::total_cmp).map(|s| now + Duration::from_secs_f32((s - at) / p.rate + 0.02))
        });
        // our own memory only goes back while nobody is at the window: fetching it again takes some milliseconds
        let idle = !shown || self.used.elapsed() > Duration::from_millis(2500);
        let rest = self.engine.as_ref().and_then(|e| e.rest(idle)).map(|d| now + d);
        let until = [self.due, self.start, self.icon, self.retry, self.limit, self.fold, nap, jump, rest].into_iter().flatten().min();
        let ms = until.map_or(INFINITE, |t| t.saturating_duration_since(now).as_micros().div_ceil(1000) as u32);
        if self.test { ms.min(60) } else { ms }
    }

    /// Hands the screens at most one button change per frame, and only after a frame in which the mouse was already there:
    /// a quick tap arrives as move, press and release at once, and none of it may get lost. True while more is waiting.
    fn feed(&mut self) -> bool {
        let ui = &mut self.app.ui;
        let mut moved = false;
        while let Some(e) = self.events.front() {
            match *e {
                Ev::At(p) => { moved |= ui.mouse != p; ui.mouse = p; }
                Ev::Button(_) | Ev::Right if moved => break,
                Ev::Button(down) => {
                    (ui.down, ui.pressed, ui.released) = (down, down, !down);
                    self.events.pop_front();
                    break;
                }
                Ev::Right => { ui.right = true; self.events.pop_front(); break }
            }
            self.events.pop_front();
        }
        !self.events.is_empty()
    }

    /// Developer runs: a file named shots/ask holds the name of the picture to take now.
    fn asked_shot(&mut self) {
        if !self.test { return }
        // a developer run proves every few seconds that the song really moves on
        thread_local!(static ASKED: Cell<Option<Instant>> = const { Cell::new(None) });
        if ASKED.get().is_none_or(|t| t.elapsed().as_secs() >= 3) { ASKED.set(Some(Instant::now())); self.ask("clock", json!({}), Want::Clock); }
        let take = |name: &str| std::fs::read_to_string(name).ok().inspect(|_| { let _ = std::fs::remove_file(name); });
        // ... and runs the script in shots/js inside the page, to try things out without building
        if let Some(js) = take("shots/js") && let Some(id) = self.engine.as_ref().map(|e| e.run(&js)) { self.wants.insert(id, Want::Js); }
        // ... and a command for the browser's own tools: its name, a space, its arguments as JSON
        if let Some(cmd) = take("shots/cdp") && let (Some(e), Some((m, args))) = (&self.engine, cmd.trim().split_once(' ')) { e.tool(m, args); }
        if self.shot.is_none() && let Some(name) = take("shots/ask") { (self.shot, self.dirty) = (Some((format!("shots/{}.png", name.trim()), Instant::now())), true); }
    }

    /// Draws if there is a reason to. True when the next frame should follow at once.
    fn frame(&mut self, wait: bool) -> bool {
        if !self.app.ui.g.ready() { (self.app.ui.wake, self.last) = (1.0, Instant::now()); return false }
        if std::mem::take(&mut self.resized) { let _ = self.app.ui.g.resize(); self.dirty = true; }
        if self.app.pics.pump(&self.app.ui) { self.dirty = true; }
        if !self.dirty && self.events.is_empty() { return false }
        let rest = self.feed();
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(1.0 / 20.0) * if self.test { slow() } else { 1.0 };
        self.last = now;
        self.app.ui.begin(dt);
        self.app.draw();
        let more = self.app.ui.finish() || rest;
        let due = self.shot.take_if(|s| Instant::now() >= s.1);
        if self.app.ui.g.end(due.as_ref().map(|s| s.0.as_str()), wait && !rest).is_err() {
            // the graphics driver was reset: all pictures have to be made again, and it takes a moment until it is back
            self.app.forget();
            (self.app.ui.wake, self.dirty) = (1.0, false);
            return false;
        }
        if due.is_some() { println!("shot saved"); }
        self.dirty = more;
        more || !self.app.out.is_empty()
    }

    fn ask(&mut self, op: &str, mut args: Value, want: Want) {
        if let Some(d) = &mut self.dry {
            if let Some(answer) = d.ask(op, &args) { return self.answer(want, &answer) }
            args["calm"] = json!(false); // its player does not run, so there is nothing to wait for
        }
        let open = if op == "fetch" { self.can_fetch } else { self.can_play };
        match &self.engine {
            Some(e) if open => { let id = e.ask(op, args); self.wants.insert(id, want); }
            _ if matches!(want, Want::Clock) => {}
            _ => {
                // the page is still on its way and this waits for it; but of songs only the last one asked for counts
                if op == "load" { self.held.retain(|h| !matches!(h.0.as_str(), "load" | "toggle" | "seek")); }
                self.held.push((op.into(), args, want));
            }
        }
    }

    fn release(&mut self) { for (op, args, want) in std::mem::take(&mut self.held) { self.ask(&op, args, want); } }

    /// Carries out what the screens asked for.
    fn flush(&mut self) {
        for d in std::mem::take(&mut self.app.out) {
            self.dirty = true;
            match d {
                Do::Open(go) => {
                    self.hurry();
                    self.held.retain(|h| !matches!(&h.2, Want::Page(g) if *g == go)); // pressed again and again, it is still asked for once
                    let (ep, body) = match &go {
                        Go::Home => ("/browse", json!({"browseId": "FEmusic_home"})),
                        Go::Explore => ("/browse", json!({"browseId": "FEmusic_explore"})),
                        Go::Library => ("/browse", json!({"browseId": "FEmusic_library_landing"})),
                        Go::History => ("/browse", json!({"browseId": "FEmusic_history"})),
                        Go::Settings => continue,
                        Go::Search { q, params } if params.is_empty() => ("/search", json!({"query": q})),
                        Go::Search { q, params } => ("/search", json!({"query": q, "params": params})),
                        Go::Page { id, params } if params.is_empty() => ("/browse", json!({"browseId": id})),
                        Go::Page { id, params } => ("/browse", json!({"browseId": id, "params": params})),
                    };
                    self.ask("fetch", json!({"ep": ep, "body": body}), Want::Page(go));
                }
                Do::More(go, token) => {
                    let ep = if matches!(go, Go::Search { .. }) { "/search" } else { "/browse" };
                    self.ask("fetch", json!({"ep": ep, "body": {"continuation": token}}), Want::More(go, token));
                }
                Do::Play { video, list, shuffle } => self.start(video, list, shuffle),
                Do::PlayRows { tracks, at, next, shuffle } => self.start_rows(tracks, at, next, shuffle),
                Do::Add(tracks, next) => self.add(tracks, next, None),
                Do::AddList { list, name, next } => self.ask("fetch", json!({"ep": "/next", "body": {"playlistId": list, "isAudioOnly": true, "enablePersistentPlaylistPanel": true}, "only": PANEL, "fields": api::LIST_FIELDS}), Want::AddTo { next, name, have: vec![] }),
                Do::QueueTo(i) => self.play_at(i, true),
                Do::QueueDrop(i, id) => if self.app.player.queue.get(i).is_some_and(|t| t.id == id) { self.app.player.drop_at(i) },
                Do::QueueMove(from, to) => self.app.player.move_to(from, to),
                Do::QueueClear => { self.turn += 1; self.hungry = false; self.app.player.clear_rest(); } // what is still on its way is not wanted any more
                Do::Toggle => self.press_play(),
                Do::ToggleRow => if self.loaded_at.elapsed() > Duration::from_millis(600) { self.press_play() },
                Do::Next => self.go_on(false),
                Do::Prev => self.go_back(),
                Do::Seek(t) => self.seek(t),
                Do::Loop(a, b) => {
                    self.app.player.ab = (a, b);
                    if let (Some(a), Some(b)) = (a, b) { self.app.say(&format!("Repeats {} to {}", clock(a), clock(b))); self.seek(a); }
                    else { self.app.say(if a.is_some() { "Now choose where it ends" } else { "Plays on as usual" }); }
                }
                Do::Blend => if let Some(t) = self.app.player.track.clone() {
                    let body = json!({"videoId": t.id, "playlistId": format!("RDAMVM{}", t.id), "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"});
                    self.ask("fetch", json!({"ep": "/next", "body": body, "only": PANEL, "fields": api::LIST_FIELDS}), Want::Blend(self.turn));
                },
                Do::NewList { name, video } => {
                    let videos: Vec<&String> = [&video].into_iter().filter(|v| !v.is_empty()).collect();
                    self.ask("fetch", json!({"ep": "/playlist/create", "body": {"title": name, "privacyStatus": "PRIVATE", "videoIds": videos}}), Want::Done(format!("Made the playlist {name}")));
                }
                Do::Rename { list, name } => self.ask("fetch", json!({"ep": "/browse/edit_playlist", "body": {"playlistId": list, "actions": [{"action": "ACTION_SET_PLAYLIST_NAME", "playlistName": name}]}}), Want::Done(format!("It is called {name} now"))),
                Do::TakeOut { list, track } => {
                    self.app.taken_out(&track);
                    self.ask("fetch", json!({"ep": "/browse/edit_playlist", "body": {"playlistId": list, "actions": [{"action": "ACTION_REMOVE_VIDEO", "setVideoId": track.entry, "removedVideoId": track.id}]}}), Want::Done(format!("Removed {}", track.title)));
                }
                Do::Volume(v) => self.ask("volume", json!({"v": (v * 100.0).round()}), Want::Nothing),
                Do::Shuffle => self.app.player.turn_shuffle(seed()),
                Do::Repeat => { self.app.player.turn_repeat(); self.top_up(); }
                Do::Speed(r) => {
                    let p = &mut self.app.player;
                    (p.pos, p.seen, p.rate) = (p.now(), Instant::now(), r);
                    self.ask("speed", json!({"r": r}), Want::Nothing);
                    self.app.say(&if r == 1.0 { "Normal speed".to_string() } else { format!("Speed {r}\u{00D7}") });
                    self.tell();
                }
                Do::Sleep(s) => {
                    self.app.sleep = s;
                    self.app.say(match s { Sleep::Off => "Sleep timer off".into(), Sleep::AfterSong => "The music stops after this song".into(), Sleep::At(t) => format!("The music stops in {} minutes", t.saturating_duration_since(Instant::now()).as_secs().div_ceil(60)) }.as_str());
                }
                Do::Like(t) => self.like(t),
                Do::Playlists(video) => self.ask("fetch", json!({"ep": "/playlist/get_add_to_playlist", "body": {"videoIds": [video], "excludeWatchLater": true}}), Want::Playlists(video)),
                Do::SaveTo { video, list, name } => self.ask("fetch", json!({"ep": "/browse/edit_playlist", "body": {"playlistId": list, "actions": [{"action": "ACTION_ADD_VIDEO", "addedVideoId": video, "dedupeOption": "DEDUPE_OPTION_SKIP"}]}}), Want::Done(format!("Saved to {name}"))),
                Do::Keep { list, name } => self.ask("fetch", json!({"ep": "/like/like", "body": {"target": {"playlistId": list}}}), Want::Done(format!("{name} is in your library"))),
                Do::Suggest(q) => self.ask("fetch", json!({"ep": "/music/get_search_suggestions", "body": {"input": q}}), Want::Hints(q)),
                Do::Lyrics(t) => if self.app.settings.lyrics { self.find(move || Found::Lyrics(t.id.clone(), lyrics::look_up(&t))) } else { self.site_lyrics(t.id) },
                Do::ShowSite(on) => if let Some(e) = &self.engine {
                    if on && matches!(self.app.status, Status::SignedOut | Status::Blocked) { e.go(engine::SIGN_IN); }
                    e.show(on);
                },
                Do::Settings(s) => {
                    if (!self.test || self.lab) && !s.save() { self.app.say("This could not be saved."); }
                    if !self.test { self.discord.turn(s.discord); }
                    self.ask("eq", json!({"bands": s.eq}), Want::Nothing);
                    if s.zoom != self.app.ui.g.zoom { (self.app.ui.g.zoom, self.resized) = (s.zoom, true); }
                    if !s.skip { (self.parts.all, self.parts.left) = (vec![], vec![]); }
                    self.dress();
                    self.tell();
                }
                Do::Extension => {
                    let dir = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("extension"))).unwrap_or_default();
                    let done = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(dir.as_os_str()), None, None, SW_SHOWNORMAL) };
                    if done.0 as isize <= 32 { self.app.say("The folder is missing. Install RustTube once more."); }
                }
            }
        }
    }

    /// Takes in one message from the music side.
    fn hear(&mut self, m: Msg) {
        self.dirty = true;
        match m {
            Msg::Up(ctl, web) => if let Some(e) = self.engine.as_mut() && let Err(x) = e.up(ctl, web) { self.app.status = Status::Down(x.message()); },
            Msg::Down(why) => { if self.test { println!("[down: {why}]"); } self.app.status = Status::Down(why); }
            Msg::SiteClosed => if let Some(e) = &self.engine { e.show(false); },
            Msg::Arrived(true) => self.misses = 0,
            Msg::Arrived(false) => {
                if self.can_fetch { self.let_go(); self.app.status = Status::Starting; } // it was loading itself anew
                if !matches!(self.app.status, Status::Starting | Status::Down(_)) { return }
                self.app.status = Status::Down("YouTube Music can't be reached. Trying again by itself.".into());
                if self.misses == 0 { self.app.say("No connection to YouTube Music. Trying again."); }
                self.retry = Some(Instant::now() + Duration::from_secs((5 << self.misses.min(4)).min(60)));
                self.misses += 1;
                self.limit = None;
            },
            Msg::Lost { all } => { if self.test { println!("[page lost, all={all}]"); } self.lost(all); }
            Msg::Sent(text) => self.sent(&text),
            Msg::Said(text) => {
                let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
                match v["ev"].as_str() {
                    Some("up") => {
                        if self.test { println!("[page up after {:.0} ms]", ms_since_start()); }
                        if self.can_fetch { // the site has loaded itself anew
                            self.let_go();
                            if let Some(e) = &self.engine { e.anew(); }
                        }
                        (self.limit, self.retry, self.misses) = (None, None, 0);
                        if v["signed"].as_bool() == Some(true) || self.lab {
                            // another account than last time: what is here belongs to someone else
                            let who = json!({"is": ui::id(v["who"].as_str().unwrap_or(""))});
                            let file = pic::data_dir().join("account.json");
                            if !self.test && std::fs::read_to_string(&file).ok().as_deref() != Some(&who.to_string()) { if file.exists() { self.forget(); } pic::keep("account.json", &who); }
                            self.can_fetch = true;
                            self.limit = Some(Instant::now() + Duration::from_secs(30));
                            if let Some(e) = &self.engine { e.show(false); }
                            self.app.ready();
                            self.release();
                        } else {
                            self.app.status = Status::SignedOut;
                            self.forget();
                        }
                    }
                    Some("ready") => if self.can_fetch {
                        if self.test { println!("[player ready after {:.0} ms]", ms_since_start()); }
                        self.can_play = true;
                        self.limit = None;
                        if !self.held.iter().any(|h| h.0 == "volume") { self.app.player.volume = v["volume"].as_f64().unwrap_or(100.0) as f32 / 100.0; }
                        if let Some(e) = &self.engine { e.settle(); }
                        if self.app.settings.eq != [0.0; 10] { self.ask("eq", json!({"bands": self.app.settings.eq}), Want::Nothing); }
                        if self.app.player.rate != 1.0 { self.ask("speed", json!({"r": self.app.player.rate}), Want::Nothing); }
                        self.release();
                        if std::mem::take(&mut self.resume) && !self.app.player.playing { self.press_play(); }
                    },
                    Some("blocked") if v["really"] == true => (self.app.status, self.limit, self.retry) = (Status::Blocked, None, None),
                    Some("blocked") => self.hear(Msg::Arrived(false)),
                    Some("state" | "failed") if self.dry.is_some() => {}
                    Some("ended") => {
                        // word of an older song can come late, just after a new one was chosen
                        let old = self.loaded_at.elapsed() < Duration::from_secs(3) && self.app.player.track.as_ref().is_some_and(|t| v["id"] != t.id.as_str());
                        if old { return }
                        if self.app.sleep == Sleep::AfterSong { (self.app.sleep, self.app.player.playing) = (Sleep::Off, false); } else { self.go_on(true); }
                    }
                    Some("failed") => self.failed(&v),
                    Some("key") => match v["k"].as_str() {
                        Some("next") => self.go_on(false),
                        Some("prev") => self.go_back(),
                        Some(k @ ("play" | "pause")) => if self.app.player.playing != (k == "play") { self.press_play() },
                        _ => {}
                    },
                    Some("state") => self.playing(&v),
                    _ => if let Some(w) = v["id"].as_u64().and_then(|id| self.wants.remove(&(id as u32))) { self.answer(w, &v); }
                }
            }
        }
        self.tell();
    }

    /// Nothing of the account that was signed in stays behind.
    fn forget(&mut self) {
        self.held.clear();
        self.resume = false;
        (self.app.player, self.kept) = (Player { volume: self.app.player.volume, ..Default::default() }, 0);
        self.app.leave();
        if !self.test { for f in ["home.json", "library.json", "last.json", "account.json"] { let _ = std::fs::remove_file(pic::data_dir().join(f)); } }
    }

    /// The page no longer has the song: it can go on later at the second it was at.
    fn let_go(&mut self) {
        let p = &mut self.app.player;
        self.resume |= p.playing;
        (p.pos, p.seen) = (p.now(), Instant::now());
        (p.playing, p.waiting, p.loaded) = (false, false, false);
        (self.can_fetch, self.can_play) = (false, false);
        self.held.retain(|h| !matches!(h.0.as_str(), "load" | "toggle" | "seek")); // `resume` stands for them
        self.app.stop_waiting();
        for w in std::mem::take(&mut self.wants).into_values() {
            match w {
                Want::MoreQueue(turn, more) if turn == self.turn => self.app.player.more = Some(more),
                Want::Queue { turn, ref args, .. } if turn == self.turn => { let args = args.clone(); self.held.push(("fetch".into(), args, w)); }
                _ => {}
            }
        }
    }

    /// The page's process has died. It is started again, and a song that was on goes on.
    fn lost(&mut self, all: bool) {
        self.let_go();
        self.crashes.retain(|t| t.elapsed() < Duration::from_secs(300));
        self.crashes.push_back(Instant::now());
        if self.crashes.len() > 3 {
            self.app.status = Status::Down("The music page keeps crashing.".into());
            self.app.say("The music page keeps crashing.");
            (self.limit, self.retry) = (None, None);
            if let Some(mut e) = self.engine.take() { e.close(); } // whoever wants something next starts all of it anew
            return;
        }
        self.app.status = Status::Starting; // and if it cannot be reached now, it is tried again soon
        if all { self.start_engine(); } else { self.once_more(); }
    }

    /// A song was sent from the browser.
    fn sent(&mut self, text: &str) {
        let Some((t, at)) = serde_json::from_str(text).ok().and_then(|v| api::sent(&v)) else { return };
        let t = self.app.known(&t.id).unwrap_or(t);
        if self.app.settings.play_sent { self.begin(t, String::new(), at); }
        else if self.app.player.playing || self.resume { self.add(vec![t], true, None); }
        else {
            // it waits, in front of what was going to play
            let p = &mut self.app.player;
            if p.queue.is_empty() { self.turn += 1; p.take(vec![t.clone()], 0, Some(More::after(&t.id))); } else {
                let over = p.secs > 0.0 && p.now() > p.secs - 2.0;
                p.add(vec![t.clone()], true);
                // a song that was only paused comes after it; one that had ended does not come again
                if over { p.index += 1; } else { p.move_to(p.index + 1, p.index); p.index -= 1; }
            }
            (p.pos, p.seen, p.secs, p.loaded, p.waiting) = (at, Instant::now(), t.secs as f32, false, false);
            p.track = Some(t);
        }
        match self.face {
            Face::Gone => self.app.act = Some(WinAct::Peek),
            Face::Peek => self.fold = Some(Instant::now() + Duration::from_secs(7)),
            _ => {}
        }
    }

    /// Keeps Discord, the tray icon and the note for the next start up to date.
    fn tell(&mut self) {
        let p = &self.app.player;
        let song = p.track.as_ref().filter(|_| p.loaded && p.playing && !p.ad && p.secs > 0.0).map(|t| {
            let from = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64).saturating_sub((p.now() / p.rate * 1000.0) as u64);
            discord::Song { id: t.id.clone(), title: t.title.clone(), by: t.by(), album: t.album.name.clone(), art: pic::sized(&t.art, 512), from, to: from + (p.secs / p.rate * 1000.0) as u64 }
        });
        self.discord.show(song);
        let tip = p.track.as_ref().map_or("RustTube".into(), |t| format!("{}\n{}", t.title, t.by()));
        if !self.test && tip != self.tip { tray::tip(self.hwnd, &tip); self.tip = tip; }
        self.remember(false);
    }

    // ---------- playing ----------

    /// Loads a song into the page's player, which starts it. `hand`: the listener asked for it, it did not come by itself.
    fn load(&mut self, id: &str, at: f32, hand: bool) {
        self.hurry();
        (self.resume, self.hushed) = (false, false); // this is what goes on now
        let p = &mut self.app.player;
        (p.loaded, p.playing, p.waiting, p.pos, p.seen) = (true, true, true, at, Instant::now());
        self.loaded_at = Instant::now();
        if p.ab != (None, None) && self.parts.id != id { p.ab = (None, None); }
        if self.parts.id == id { if at == 0.0 { self.parts.left = self.parts.all.clone(); } } // from the top: skipped once more
        else {
            self.parts = Parts { id: id.into(), ..Default::default() };
            let id = id.to_string();
            if self.app.settings.skip { self.find(move || { let parts = skip::parts(&id).unwrap_or_default(); Found::Parts(id, parts) }); }
        }
        if !hand && self.app.settings.popup && self.face == Face::Gone { self.app.act = Some(WinAct::Peek); }
        self.ask("load", json!({"video": id, "at": at, "hand": hand}), Want::Load(id.into()));
    }

    fn play_at(&mut self, i: usize, hand: bool) {
        self.hungry = false;
        let p = &mut self.app.player;
        let Some(t) = p.queue.get(i).cloned() else { return };
        (p.index, p.secs) = (i, t.secs as f32);
        p.track = Some(t.clone());
        self.single = false;
        self.load(&t.id, 0.0, hand);
        self.top_up();
    }

    /// Starts a song, and with it the list it belongs to; or a whole list from its first song.
    fn start(&mut self, video: String, list: String, shuffle: bool) {
        if !video.is_empty() {
            let t = self.app.known(&video).unwrap_or(Track { id: video, ..Default::default() });
            return self.begin(t, list, 0.0);
        }
        self.turn += 1;
        self.hungry = false;
        let mut body = json!({"playlistId": list, "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"});
        if shuffle { body["params"] = json!("wAEB8gECKAE%3D"); } // the site's own code for "shuffle play"
        self.ask_list(json!({"ep": "/next", "body": body, "only": PANEL, "fields": api::LIST_FIELDS}), String::new(), shuffle);
    }

    fn ask_list(&mut self, args: Value, video: String, shuffle: bool) {
        self.hurry();
        self.ask("fetch", args.clone(), Want::Queue { turn: self.turn, video, shuffle, args });
    }

    /// Plays a song at once, under the name the screen already shows; the list it belongs to catches up. A song on its own starts the
    /// radio that follows it.
    fn begin(&mut self, t: Track, list: String, at: f32) {
        self.turn += 1;
        let list = if list.is_empty() { format!("RDAMVM{}", t.id) } else { list };
        let p = &mut self.app.player;
        (p.secs, p.track) = (t.secs as f32, Some(t.clone()));
        p.take(vec![t.clone()], 0, None); // the old list is over, so "next" waits for the new one
        self.hungry = false;
        self.held.retain(|h| !matches!(h.2, Want::Queue { .. }));
        self.single = true;
        self.load(&t.id, at, true);
        let body = json!({"videoId": t.id, "playlistId": list, "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"});
        self.ask_list(json!({"ep": "/next", "body": body, "calm": !t.title.is_empty(), "only": PANEL, "fields": api::LIST_FIELDS}), t.id, false);
    }

    /// Plays a list exactly as the screen shows it.
    fn start_rows(&mut self, mut tracks: Vec<Track>, mut at: usize, next: String, shuffle: bool) {
        self.turn += 1;
        // what is greyed out on the page is left out
        if tracks.iter().any(|t| !t.gone) {
            at -= tracks[..at.min(tracks.len())].iter().filter(|t| t.gone).count();
            tracks.retain(|t| !t.gone);
        }
        let more = if next.is_empty() { tracks.last().map(|t| More::after(&t.id)) } else { Some(More::Rows(next)) };
        let p = &mut self.app.player;
        if shuffle { let at = seed() as usize % tracks.len().max(1); p.take_shuffled(tracks, at, more, seed()); } else { p.take(tracks, at, more); }
        self.play_at(self.app.player.index, true);
    }

    /// Puts songs into the queue. With nothing on, they simply start.
    fn add(&mut self, tracks: Vec<Track>, next: bool, name: Option<String>) {
        if tracks.is_empty() { self.app.say("YouTube Music has nothing to add here."); return }
        let what = name.unwrap_or_else(|| if tracks.len() == 1 { tracks[0].title.clone() } else { format!("{} songs", tracks.len()) });
        if self.app.player.track.is_none() { return self.start_rows(tracks, 0, String::new(), false) }
        self.app.player.add(tracks, next);
        self.app.say(&if next { format!("Plays next: {what}") } else { format!("Added to the queue: {what}") });
    }

    /// Asks for more songs before the queue runs out.
    fn top_up(&mut self) {
        if !self.app.player.runs_low() { return }
        let Some(more) = self.app.player.more.take() else { return };
        let (ep, body) = match &more {
            More::Token(t) => ("/next", json!({"continuation": t, "isAudioOnly": true, "enablePersistentPlaylistPanel": true})),
            More::Radio { list, params } => {
                let mut b = json!({"playlistId": list, "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"});
                if !params.is_empty() { b["params"] = json!(params); }
                ("/next", b)
            }
            More::Rows(t) => ("/browse", json!({"continuation": t})),
        };
        let (only, fields) = if ep == "/next" { (json!(PANEL), json!(api::LIST_FIELDS)) } else { (Value::Null, Value::Null) };
        self.ask("fetch", json!({"ep": ep, "body": body, "only": only, "fields": fields}), Want::MoreQueue(self.turn, more));
    }

    /// The songs after the last one are on their way.
    fn on_the_way(&self) -> bool {
        self.wants.values().chain(self.held.iter().map(|h| &h.2)).any(|w| matches!(w, Want::Queue { turn, .. } | Want::MoreQueue(turn, _) if *turn == self.turn))
    }

    /// Goes to the next song. `by_itself`: the last one ended.
    fn go_on(&mut self, by_itself: bool) {
        let p = &self.app.player;
        let (next, end) = (p.after(by_itself), p.index + 1 >= p.queue.len());
        if end && !(by_itself && p.repeat == Repeat::One) {
            self.top_up();
            if self.on_the_way() { self.hungry = true; return } // goes on as soon as they are here
        }
        match next {
            Some(i) => self.play_at(i, !by_itself),
            // nothing follows, and this one does not sound either
            None => { let p = &mut self.app.player; if p.waiting { (p.playing, p.waiting) = (false, false); } }
        }
    }

    fn go_back(&mut self) {
        // like every player: a press in the middle of a song starts it again, one right at its start goes back
        let p = &mut self.app.player;
        match p.before() {
            Some(i) if p.now() < 4.0 => self.play_at(i, true),
            _ => { (p.pos, p.seen) = (0.0, Instant::now()); if p.loaded { self.ask("seek", json!({"t": 0}), Want::Nothing) } }
        }
    }

    /// Play or pause. The button turns at once; the page confirms.
    fn press_play(&mut self) {
        let gone = !self.app.player.loaded || self.engine.as_ref().is_some_and(Engine::resting);
        self.resume = false; // from here on it is as the listener wants it
        let p = &mut self.app.player;
        let Some(t) = p.track.clone() else { return };
        (p.pos, p.seen, p.playing) = (p.now(), Instant::now(), !p.playing);
        let (play, at) = (p.playing, p.pos);
        self.hushed = !play;
        if !self.can_play && !play {
            // it has not started yet: called off
            self.held.retain(|h| h.0 != "load");
            (self.app.player.loaded, self.app.player.waiting) = (false, false);
        } else if play && gone {
            // a page that has been at rest has let go of the song: it is loaded again at the second it was paused at
            let at = if self.app.player.secs > 0.0 && at > self.app.player.secs - 2.0 { 0.0 } else { at };
            self.load(&t.id, at, true);
            self.top_up();
        } else { self.ask("toggle", json!({"play": play}), Want::Nothing); }
    }

    fn like(&mut self, t: Track) {
        let on = t.liked == Some(true);
        self.app.liked(&t.id, on);
        self.ask("fetch", json!({"ep": if on { "/like/like" } else { "/like/removelike" }, "body": {"target": {"videoId": t.id}}}), Want::Like(t.id, on));
    }

    /// The player refused a song: removed, not offered here, or the connection is gone.
    fn failed(&mut self, v: &Value) {
        if self.test { println!("[refused {v}]"); }
        let Some(t) = self.app.player.track.clone().filter(|t| v["id"] == t.id.as_str() || v["id"] == "") else { return };
        let p = &mut self.app.player;
        let taken = v["code"].as_str().is_some_and(|c| c.starts_with("heartbeat")); // the account plays somewhere else
        if v["online"] == false || taken || self.fails >= 3 {
            (p.pos, p.seen) = (p.now(), Instant::now());
            (p.playing, p.waiting, p.loaded) = (false, false, false);
            self.app.say(if taken { "Paused: this account is playing on another device." } else if v["online"] == false { "No connection. Press play to try again." } else { "Several songs in a row can't be played." });
            self.fails = 0;
            return;
        }
        if self.hushed { (p.playing, p.waiting, p.loaded) = (false, false, false); return } // tried again with the next press on play
        if self.again != t.id {
            // once more before it is given up
            self.again = t.id.clone();
            if let Some(e) = &self.engine { e.doubt(); }
            let at = p.now();
            return self.load(&t.id, at, true);
        }
        if self.single {
            // chosen by itself, so nobody asked for another one instead
            (p.playing, p.waiting, p.loaded) = (false, false, false);
            self.app.say(&format!("YouTube doesn't let {} be played here.", if t.title.is_empty() { "this" } else { &t.title }));
            return;
        }
        self.fails += 1;
        self.app.say(&format!("Can't be played here: {}", t.title));
        self.go_on(false);
    }

    fn playing(&mut self, v: &Value) {
        if self.test { println!("[state playing={} wait={} t={:.1}]", v["playing"], v["wait"], v["t"].as_f64().unwrap_or(0.0)); }
        let num = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        let (on, wait) = (v["playing"] == true, v["wait"] == true);
        if let Some(e) = &self.engine { e.heard(on, wait, num("t")); }
        if on && num("t") > 2.0 {
            self.fails = 0;
            if self.loaded_at.elapsed() > Duration::from_secs(20) { self.again.clear(); } // not before: it may break at the same place once more
        }
        let id = v["id"].as_str().unwrap_or("");
        let known = self.app.known(id);
        let p = &mut self.app.player;
        self.app.still = v["there"] == true;
        if id.is_empty() || !p.loaded { return } // nothing loaded yet: what the screen offers to go on with stays
        // while a song is only just loading, the player says "not playing": the button would offer to start what is starting
        let starting = self.loaded_at.elapsed() < Duration::from_secs(8) && p.playing && num("t") < 0.1;
        (p.playing, p.waiting, p.ad) = (on || starting, wait || starting && !on, v["ad"] == true);
        if !starting || on { (p.pos, p.seen) = (num("t"), Instant::now()); }
        p.volume = num("volume") / 100.0;
        if num("secs") > 0.0 && !p.ad { p.secs = num("secs"); }
        // sent or pasted without a name: the player knows it
        let (title, by) = (v["title"].as_str().unwrap_or(""), v["by"].as_str().unwrap_or(""));
        let at = p.index;
        let secs = if on && !wait && !p.ad && num("t") > 0.3 { num("secs").round() as u32 } else { 0 };
        for t in p.track.iter_mut().chain(p.queue.get_mut(at)).filter(|t| t.id == id) {
            if t.secs == 0 && secs > 0 { t.secs = secs; self.app.lyrics_for.clear(); } // lyrics looked up without it may be the wrong ones
            if title.is_empty() || !t.title.is_empty() && t.title != api::UNNAMED { continue }
            self.app.lyrics_for.clear();
            t.title = title.into();
            if t.artists.is_empty() && !by.is_empty() { t.artists = vec![Link { name: by.into(), id: String::new() }]; }
        }
        if p.ad || p.track.as_ref().is_some_and(|t| t.id == id) { return }
        if self.loaded_at.elapsed() < Duration::from_secs(3) { return } // still word of the song before
        // the page plays something else than the screen says: believe the page
        let from = p.queue.get(p.index).filter(|t| t.id == id).cloned().or(known);
        p.track = Some(from.unwrap_or_else(|| Track { id: id.into(), title: v["title"].as_str().unwrap_or("").into(), artists: vec![Link { name: v["by"].as_str().unwrap_or("").into(), id: String::new() }], art: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), ..Default::default() }));
    }

    fn answer(&mut self, w: Want, v: &Value) {
        let ok = &v["ok"];
        let err = v["err"].as_str();
        match w {
            Want::Page(go) => {
                let mut page = api::page(ok);
                // a playlist's page is named after it. What its buttons name first can be the radio that starts from it
                if let (Go::Page { id, .. }, Some(h)) = (&go, &mut page.head) && let Some(own) = id.strip_prefix("VL") { h.list = own.into(); }
                if self.app.settings.hide_explicit { clean(&mut page); }
                if self.test { println!("[page {go:?} shelves={} tracks={} chips={} next={}]", page.shelves.len(), page.tracks.len(), page.chips.len(), !page.next.is_empty()); }
                let empty = page.head.is_none() && page.shelves.is_empty() && page.tracks.is_empty();
                let name = match go { Go::Home => "home.json", Go::Library => "library.json", _ => "" };
                if !empty && err.is_none() && !name.is_empty() { pic::keep(name, ok); }
                self.app.arrived(go.clone(), match err {
                    Some(e) => Load::Failed(e.into()),
                    None if empty && !matches!(go, Go::Search { .. }) => Load::Failed("YouTube Music sent nothing this app can show.".into()),
                    None => Load::Ready(Rc::new(page)),
                });
            }
            Want::More(go, mark) => {
                let mut page = err.is_none().then(|| api::page(ok));
                if self.app.settings.hide_explicit && let Some(p) = &mut page { clean(p); }
                self.app.arrived_more(go, mark, page);
            }
            Want::Load(id) => if let Some(e) = err { self.failed(&json!({"id": id, "online": true, "why": e})); },
            Want::Blend(turn) => if turn == self.turn {
                let tracks = self.songs(ok, false).0;
                if tracks.is_empty() { self.app.say("YouTube Music has nothing similar here."); } else { self.app.player.blend(tracks); self.app.say("Similar songs are mixed in"); }
            },
            Want::Queue { turn, video, shuffle, .. } => if turn == self.turn {
                let (tracks, on, more) = self.songs(ok, !video.is_empty());
                if self.test && let Some(e) = err { println!("[the list did not come: {e}]"); }
                let p = &mut self.app.player;
                if tracks.is_empty() {
                    if video.is_empty() { self.app.say(if err.is_some() { "The songs didn't come. Try again." } else { "YouTube Music has nothing to play here." }); return }
                    p.more = Some(More::after(&video)); // the song plays on; its radio is asked for again when it ends
                } else if video.is_empty() {
                    p.take(tracks, on, more);
                    if shuffle { (p.plain, p.shuffle) = (p.queue.clone(), true); } // the site has shuffled it already
                    let i = p.index;
                    return self.play_at(i, true);
                } else {
                    p.catch_up(tracks, on, more, &video, seed());
                    p.track = p.queue.get(p.index).cloned().or(p.track.take());
                }
                if std::mem::take(&mut self.hungry) { self.go_on(false); } else { self.top_up(); }
            },
            Want::MoreQueue(turn, asked) => if turn == self.turn {
                let hungry = std::mem::take(&mut self.hungry);
                if err.is_some() {
                    // at its very end, a list whose rest is refused goes on with the radio of its last song
                    let radio = self.app.player.queue.last().filter(|_| hungry && v["online"] == true && !matches!(asked, More::Radio { .. })).map(|t| More::after(&t.id));
                    if radio.is_some() { self.app.player.more = radio; return self.go_on(false) }
                    self.app.player.more = Some(asked); // asked for again with the next song
                    if hungry { self.app.say("The next songs didn't come. Press next to try again."); self.app.player.playing = false; }
                    return;
                }
                let (tracks, more) = if let More::Rows(_) = asked {
                    let (mut p, hide) = (api::page(ok), self.app.settings.hide_explicit);
                    p.tracks.retain(|t| !t.gone && !(hide && t.explicit));
                    (p.tracks, Some(p.next).filter(|n| !n.is_empty()).map(More::Rows))
                } else { let (t, _, m) = self.songs(ok, false); (t, m) };
                let p = &mut self.app.player;
                p.extend(tracks, more, &asked, seed());
                if p.more.is_none() && !matches!(asked, More::Radio { .. }) { p.more = p.queue.last().map(|t| More::after(&t.id)); } // after the last row comes its radio
                if hungry { self.go_on(false); }
            },
            Want::AddTo { next, name, mut have } => {
                let (tracks, _, more) = self.songs(ok, false);
                let new = !tracks.is_empty();
                have.extend(tracks);
                match more {
                    Some(More::Token(t)) if new && have.len() < 1000 => self.ask("fetch", json!({"ep": "/next", "body": {"continuation": t, "isAudioOnly": true, "enablePersistentPlaylistPanel": true}, "only": PANEL, "fields": api::LIST_FIELDS}), Want::AddTo { next, name, have }),
                    _ => self.add(have, next, Some(name)),
                }
            }
            Want::Like(id, on) => if err.is_none() { self.app.say(if on { "Added to liked songs" } else { "Removed from liked songs" }); } else {
                self.app.liked(&id, !on);
                self.app.say("YouTube Music didn't accept that.");
            },
            Want::Playlists(video) => { let lists = api::playlists(ok); self.app.offer_playlists(&video, lists); if let Some(e) = err { self.app.say(&format!("That didn't work: {e}")); } }
            Want::Done(what) => match err {
                None if ok["status"].as_str().is_none_or(|s| s == "STATUS_SUCCEEDED") => self.app.say(&what),
                _ => self.app.say("YouTube Music didn't accept that."),
            },
            Want::Hints(q) => if self.app.wants_hints(&q) { self.app.hints = api::suggestions(ok) },
            Want::LyricsTab(id) => match api::lyrics_id(ok) {
                Some(b) => self.ask("fetch", json!({"ep": "/browse", "body": {"browseId": b}}), Want::LyricsText(id)),
                None => self.lyrics(&id, Lyrics::None),
            },
            Want::LyricsText(id) => self.lyrics(&id, api::plain_lyrics(ok).map_or(Lyrics::None, Lyrics::Plain)),
            Want::Js => println!("[js {} {}]", ok, err.unwrap_or("")),
            Want::Clock => println!("[clock {:.1} playing={} song={} queue={}/{}]", ok.as_f64().unwrap_or(-1.0), self.app.player.playing, self.app.player.track.as_ref().map_or("", |t| &t.title), self.app.player.index + 1, self.app.player.queue.len()),
            Want::Nothing => if let Some(e) = err { self.app.say(&format!("That didn't work: {e}")); },
        }
    }

    /// The songs of a `next` answer, without the ones the listener does not want to hear. `named`: one of them was asked for by name.
    fn songs(&self, v: &Value, named: bool) -> (Vec<Track>, usize, Option<More>) {
        let (mut t, mut on, more) = api::up_next(v);
        if self.app.settings.hide_explicit {
            let chosen = t.get(on).filter(|_| named).map(|t| t.id.clone()); // that one stays
            t.retain(|t| !t.explicit || Some(&t.id) == chosen.as_ref());
            on = t.iter().position(|t| Some(&t.id) == chosen.as_ref()).unwrap_or(0);
        }
        (t, on, more)
    }

    fn lyrics(&mut self, id: &str, l: Lyrics) {
        if self.app.lyrics_for == id { self.app.lyrics = l; } // another song may be on by now: they are kept for when this one comes back
    }

    fn at(&mut self, l: LPARAM) {
        let k = self.app.ui.g.scale;
        self.used = Instant::now();
        self.events.push_back(Ev::At(((l.0 & 0xffff) as i16 as f32 / k, (l.0 >> 16 & 0xffff) as i16 as f32 / k)));
        self.dirty = true;
    }
}

/// The part of a `next` answer that holds the songs.
const PANEL: [&str; 2] = ["playlistPanelRenderer", "playlistPanelContinuation"];

/// Leaves explicit songs out of a page.
fn clean(p: &mut Page) {
    p.tracks.retain(|t| !t.explicit);
    for s in &mut p.shelves { if let Row::Tracks(t) = &mut s.row { t.retain(|t| !t.explicit); } }
    p.shelves.retain(|s| !matches!(&s.row, Row::Tracks(t) if t.is_empty()));
}

/// Developer runs in slow motion, to take pictures of what is moving: RT_SLOW=0.05 is a twentieth of the speed.
fn slow() -> f32 {
    thread_local!(static SLOW: f32 = std::env::var("RT_SLOW").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0));
    SLOW.with(|s| *s)
}

fn seed() -> u64 { std::time::UNIX_EPOCH.elapsed().map_or(1, |d| d.as_nanos() as u64 / 100) }

fn down(k: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(k.0 as i32) < 0 } }

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let zero = LRESULT(0);
        match m {
            WM_NCCALCSIZE if w.0 != 0 => {
                // the whole window is ours to draw; maximised, Windows makes it larger than the screen by its border
                if IsZoomed(h).as_bool() {
                    let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    let dpi = GetDpiForWindow(h);
                    let b = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let (x, y) = (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + b, GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + b);
                    r.left += x; r.right -= x; r.top += y; r.bottom -= y;
                }
                return zero;
            }
            WM_NCHITTEST => {
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                let e = 7 * GetDpiForWindow(h) as i32 / 96;
                let hit = with(|s| {
                    if s.app.mini { return HTCLIENT }
                    if !IsZoomed(h).as_bool() {
                        let (l, r, t, b) = (p.x < e, p.x >= rc.right - e, p.y < e, p.y >= rc.bottom - e);
                        let edge = match (l, r, t, b) {
                            (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
                            (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ => HTNOWHERE,
                        };
                        if edge != HTNOWHERE { return edge }
                    }
                    let k = s.app.ui.g.scale;
                    let at = (p.x as f32 / k, p.y as f32 / k);
                    if s.app.max_at.has(at) { return HTMAXBUTTON }
                    // over the empty part of the top bar no other message tells where the mouse is
                    if at.1 < 60.0 && s.app.ui.idle_spot() && !s.app.modal() { s.events.push_back(Ev::At(at)); HTCAPTION } else { HTCLIENT }
                });
                return LRESULT(hit.unwrap_or(HTCLIENT) as isize);
            }
            // Windows 11 shows its snap layouts over a real maximize button, so its clicks arrive as frame messages
            WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => {
                with(|s| {
                    let r = s.app.max_at;
                    s.events.push_back(Ev::At((r.cx(), r.cy())));
                    s.dirty = true;
                    if m == WM_NCLBUTTONUP { s.app.act = Some(WinAct::Max); }
                });
                return zero;
            }
            WM_NCMOUSEMOVE => { with(|s| s.dirty = true); }
            WM_MOUSELEAVE => { with(|s| { s.events.push_back(Ev::At((-1.0, -1.0))); s.dirty = true; }); }
            WM_MOUSEMOVE => {
                if !with(|s| s.test).unwrap_or(false) { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
                with(|s| s.at(l));
                return zero;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(h);
                with(|s| { s.at(l); s.app.ui.shift = down(VK_SHIFT); s.events.push_back(Ev::Button(true)); });
                return zero;
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                with(|s| { s.at(l); s.events.push_back(Ev::Button(false)); });
                return zero;
            }
            WM_RBUTTONUP => { with(|s| { s.at(l); s.events.push_back(Ev::Right); }); return zero; }
            WM_XBUTTONUP => {
                let forward = (w.0 >> 16 & 0xffff) == 2;
                with(|s| { s.app.ui.keys.push(Press { key: if forward { Key::Right } else { Key::Left }, ctrl: false, shift: false, alt: true }); s.dirty = true; });
                return LRESULT(1);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let d = (w.0 >> 16 & 0xffff) as i16 as f32;
                let sideways = m == WM_MOUSEHWHEEL || down(VK_SHIFT);
                with(|s| {
                    let step = d / 120.0 * 116.0;
                    s.app.ui.fine = d as i32 % 120 != 0;
                    if sideways { s.app.ui.wheel.0 += if m == WM_MOUSEHWHEEL { step } else { -step } } else { s.app.ui.wheel.1 -= step }
                    s.dirty = true;
                });
                return zero;
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let (ctrl, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
                let key = match VIRTUAL_KEY(w.0 as u16) {
                    VK_LEFT => Some(Key::Left), VK_RIGHT => Some(Key::Right), VK_UP => Some(Key::Up), VK_DOWN => Some(Key::Down), VK_HOME => Some(Key::Home), VK_END => Some(Key::End),
                    VK_BACK => Some(Key::Back), VK_DELETE => Some(Key::Del), VK_RETURN => Some(Key::Enter), VK_ESCAPE => Some(Key::Esc), VK_TAB => Some(Key::Tab), VK_SPACE if !alt => Some(Key::Space), // Alt+Space is the window's menu
                    VK_PRIOR => Some(Key::PageUp), VK_NEXT => Some(Key::PageDown), VK_F5 => Some(Key::Again),
                    k if ctrl && !alt && (0x41..=0x5A).contains(&k.0) => Some(Key::Char((k.0 as u8 as char).to_ascii_lowercase())), // AltGr is Ctrl+Alt: that is typing
                    _ => None,
                };
                if let Some(key) = key {
                    with(|s| { s.used = Instant::now(); s.app.ui.keys.push(Press { key, ctrl, shift, alt }); s.dirty = true; });
                    if !alt { return zero }
                }
            }
            // a tap on Alt or F10 would open the window's menu, and Windows would run its own loop until something else is pressed
            WM_SYSCOMMAND if w.0 & 0xfff0 == SC_KEYMENU as usize && l.0 == 0 => return zero,
            WM_CHAR => {
                // UTF-16: characters beyond the first plane arrive as two messages
                thread_local!(static HIGH: Cell<u16> = const { Cell::new(0) });
                let u = w.0 as u16;
                let units = if (0xDC00..0xE000).contains(&u) { vec![HIGH.replace(0), u] } else { HIGH.set(if (0xD800..0xDC00).contains(&u) { u } else { 0 }); vec![u] };
                for c in char::decode_utf16(units).flatten().filter(|c| !c.is_control()) { with(|s| { s.app.ui.keys.push(Press { key: Key::Type(c), ctrl: false, shift: false, alt: false }); s.dirty = true; }); }
                return zero;
            }
            WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => {
                let c = with(|s| s.app.ui.cursor).unwrap_or_default();
                if let Ok(c) = LoadCursorW(None, match c { Cursor::Arrow => IDC_ARROW, Cursor::Hand => IDC_HAND, Cursor::Text => IDC_IBEAM }) { SetCursor(Some(c)); }
                return LRESULT(1);
            }
            WM_SIZE => {
                let max = w.0 as u32 == SIZE_MAXIMIZED;
                with(|s| { (s.resized, s.app.maximized, s.dirty) = (true, max, true); });
                return zero;
            }
            // while the edge is dragged Windows runs its own loop, so frames have to be drawn from here
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
                with(|s| { s.dirty = true; s.frame(true); });
                return zero;
            }
            WM_SIZING => { let _ = InvalidateRect(Some(h), None, false); }
            // the same while it is moved or a menu is open: the music and what comes after it must not wait for the mouse to be let go
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => { SetTimer(Some(h), MEANWHILE, 200, None); }
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => { let _ = KillTimer(Some(h), MEANWHILE); }
            WM_TIMER if w.0 == MEANWHILE => { with(|s| { while let Some(m) = engine::inbox() { s.hear(m); } s.take_found(); s.tend(); s.flush(); }); return zero; }
            WM_ERASEBKGND => return LRESULT(1),
            WM_ACTIVATE => {
                let on = w.0 & 0xffff != 0;
                with(|s| {
                    (s.app.active, s.dirty) = (on, true);
                    if on && s.face == Face::Peek { (s.face, s.fold) = (Face::Mini, None); } // someone is using it now: from here on it closes like any other
                    if !on && s.face == Face::Mini && !s.test { s.folded = Some(Instant::now()); s.ask_for(Face::Gone); }
                });
            }
            WM_DPICHANGED => {
                let r = *(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                with(|s| s.resized = true);
                return zero;
            }
            WM_GETMINMAXINFO if !with(|s| s.app.mini).unwrap_or(false) => {
                let k = (GetDpiForWindow(h).max(96) as f32 * with(|s| s.app.ui.g.zoom).unwrap_or(1.0).max(1.0)) as i32;
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 760 * k / 96, y: 560 * k / 96 };
                return zero;
            }
            // asleep the song does not go on, but the clock it is reckoned from does
            WM_POWERBROADCAST => { with(|s| { let p = &mut s.app.player; (p.pos, p.seen, s.dirty) = (if w.0 == PBT_APMSUSPEND as usize { p.now() } else { p.pos }, Instant::now(), true); }); return LRESULT(1); }
            WM_COPYDATA if l.0 != 0 => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData != sender::SONG || c.cbData as usize > sender::LONGEST || c.lpData.is_null() { return zero }
                // right after the start nobody knows yet, unless there has never been an account
                let nobody = |s: &mut State| match s.app.status { Status::SignedOut | Status::Blocked => true, Status::Starting => !s.test && !pic::data_dir().join("account.json").exists(), _ => false };
                if with(nobody).unwrap_or(false) {
                    with(|s| { if matches!(s.face, Face::Gone | Face::Peek) { s.app.act = Some(WinAct::Peek); } s.dirty = true; }); // it says what to do; the large window does already
                    let _ = PostMessageW(Some(h), WAKE, WPARAM(0), LPARAM(0));
                    return LRESULT(sender::NOBODY as isize);
                }
                engine::say(Msg::Sent(String::from_utf8_lossy(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize)).into_owned()));
                let _ = PostMessageW(Some(h), WAKE, WPARAM(0), LPARAM(0));
                return LRESULT(1);
            }
            WAKE => { with(|s| s.dirty = true); return zero; }
            TRAY => {
                let at = POINT { x: (w.0 & 0xffff) as i16 as i32, y: (w.0 >> 16 & 0xffff) as i16 as i32 };
                match (l.0 & 0xffff) as u32 {
                    // a click on the icon first takes the focus from the small player, which closes it: letting go must not open it again
                    WM_LBUTTONDOWN => { with(|s| s.closing = s.folded.is_some_and(|t| t.elapsed() < Duration::from_millis(400))); }
                    NIN_SELECT | NIN_KEYSELECT => {
                        let Some((small, skip)) = with(|s| (matches!(s.face, Face::Mini | Face::Peek), std::mem::take(&mut s.closing) || s.folded.is_some_and(|t| t.elapsed() < Duration::from_millis(400)))) else { return zero };
                        if small { put(h, Face::Gone, Some(at)); } else if !skip { put(h, Face::Mini, Some(at)); }
                    }
                    WM_LBUTTONDBLCLK => { put(h, Face::Full, None); with(|s| s.folded = Some(Instant::now())); } // its second half is no click of its own
                    WM_CONTEXTMENU => {
                        let Some((on, song)) = with(|s| (s.app.player.playing, s.app.player.track.as_ref().map(|t| format!("{}  \u{2022}  {}", t.title, t.by()).chars().take(60).collect::<String>().replace('&', "&&")))) else { return zero };
                        let mut items = vec![];
                        if let Some(s) = &song { items.extend([(tray::ONLY_TEXT, s.as_str()), (0, ""), (1, if on { "Pause" } else { "Play" }), (2, "Next song"), (3, "Previous song"), (0, "")]); }
                        items.extend([(4, "Open RustTube"), (5, "Small player"), (0, ""), (6, "Quit")]);
                        let n = tray::menu(h, &items, with(|s| s.app.look.is_some_and(|l| l.light)).unwrap_or(false));
                        with(|s| { match n { 1 if s.app.player.playing == on => s.press_play(), 2 => s.go_on(false), 3 => s.go_back(), _ => {} } s.dirty = true; s.tell(); });
                        match n { 4 => put(h, Face::Full, None), 5 => put(h, Face::Mini, Some(at)), 6 => put(h, Face::Quit, None), _ => {} }
                    }
                    _ => {}
                }
                return zero;
            }
            // the user opens the app while a developer run is on: that run ends, and the real one starts
            SHOW if with(|s| s.test).unwrap_or(false) && w.0 == Face::Full as usize && l.0 == 0 => { GIVE_WAY.set(true); let _ = DestroyWindow(h); return zero; }
            SHOW => { put(h, FACES.get(w.0).copied().unwrap_or(Face::Full), None); return zero; }
            WM_CLOSE => {
                put(h, if with(|s| s.app.mini || s.app.settings.tray && !s.test).unwrap_or(false) { Face::Gone } else { Face::Quit }, None);
                return zero;
            }
            WM_ENDSESSION if w.0 != 0 => { with(|s| s.remember(true)); return zero; }
            WM_DESTROY => { with(|s| s.remember(true)); PostQuitMessage(0); return zero; }
            _ if m == DESK.get() && m != 0 => { with(State::dress); return zero; }
            WM_SETTINGCHANGE => { with(State::dress); } // Windows' own light and dark, which a look can follow
            _ if m == TASKBAR.get() && m != 0 => { with(|s| { s.tip.clear(); if !tray::add(h, TRAY) { s.icon = Some(Instant::now() + Duration::from_secs(2)); } s.tell(); }); return zero; }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}
