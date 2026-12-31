//! Afterglow: a native YouTube Music player. This file is the window, the message loop and the traffic between the screens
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
mod model;
mod pic;
mod queue;
mod ui;

use app::{App, Status, WinAct};
use engine::{Engine, Msg};
use model::*;
use queue::More;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::{HashMap, VecDeque}, rc::Rc, time::{Duration, Instant}};
use ui::{Cursor, Key, Press};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::{InvalidateRect, ScreenToClient, ValidateRect}},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::{CreateMutexW, INFINITE}},
        UI::{Controls::{MARGINS, WM_MOUSELEAVE}, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

const WAKE: u32 = WM_APP + 1; // a picture is ready
const SHOW: u32 = WM_APP + 2; // a second start asks the first one to come forward

/// What an answer from the page was asked for.
enum Want { Clock, Js, Queue { turn: u32, started: bool }, MoreQueue(u32), Page(Go), More(Go), Hints(String), LyricsTab(String), LyricsText(String), Nothing }

/// Mouse input in the order it came.
enum Ev { At((f32, f32)), Button(bool) }

struct State {
    app: App, engine: Option<Engine>, wants: HashMap<u32, Want>, events: VecDeque<Ev>, last: Instant, dirty: bool, resized: bool,
    shot: Option<(String, Instant)>,
    /// When the next frame is due although nobody touched anything.
    due: Option<Instant>,
    /// Counts what the user started, so the answer to an older click cannot replace a newer one.
    turn: u32,
    /// The queue ended before more songs arrived: go on as soon as they do.
    hungry: bool,
    discord: discord::Discord,
    /// Developer runs: the window is off screen and takes pictures on request.
    test: bool,
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });
thread_local!(static GIVE_WAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Runs `f` on the state unless it is already in use: Windows can call the window back from inside another call.
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1).cloned());
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let class = w!("Afterglow");
        let test = args.iter().any(|a| a == "--far");
        let once = CreateMutexW(None, false, w!("Local\\Afterglow"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(class, None) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(h), SHOW, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class, hIcon: LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default(), style: CS_DBLCLKS, ..Default::default() });
        let k = GetDpiForSystem() as f32 / 96.0;
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&mut work as *mut RECT).cast()), Default::default())?;
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let (w, h) = (((1280.0 * k) as i32).min(ww * 94 / 100), ((820.0 * k) as i32).min(wh * 94 / 100));
        let hwnd = CreateWindowExW(if test { WS_EX_TOOLWINDOW } else { WINDOW_EX_STYLE(0) }, class, w!("Afterglow"), WS_OVERLAPPEDWINDOW, if test { -4000 } else { work.left + (ww - w) / 2 }, work.top + (wh - h) / 2, w, h, None, None, Some(inst), None)?;
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const BOOL).cast(), 4);
        let edge = COLORREF(0x0024_2028);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&edge as *const COLORREF).cast(), 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 1 }); // keeps the shadow

        let mut ui = ui::Ui::new(gfx::Gfx::new(hwnd)?);
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&mut anim as *mut BOOL).cast()), Default::default());
        ui.calm = !anim.as_bool(); // Windows' own "show animations" switch
        let app = App::new(ui, pic::Pics::new(hwnd, WAKE));
        let engine = Engine::start(args.iter().any(|a| a == "--mute"), if test { engine::Diet::from_env() } else { engine::Diet::normal() });
        let mut st = State { app, engine: None, wants: HashMap::new(), events: VecDeque::new(), last: Instant::now(), dirty: true, resized: false, shot: None, due: None, turn: 0, hungry: false, discord: discord::Discord::start(!test || std::env::var_os("AG_DISCORD").is_some()), test };
        st.app.open = args.iter().any(|a| a == "--stage"); // developer pictures of the full-window player
        match engine { Ok(e) => st.engine = Some(e), Err(e) => st.app.status = Status::Down(e.message()) }
        if let Some(p) = value("--shot") {
            let after = value("--after").and_then(|s| s.parse().ok()).unwrap_or(9.0);
            st.shot = Some((p, Instant::now() + Duration::from_secs_f32(after)));
        }
        STATE.with(|s| *s.borrow_mut() = Some(st));
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, if args.iter().any(|a| a == "--quiet") { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });
        std::thread::spawn(|| pic::tidy(400 << 20));
        run(hwnd);
        STATE.with(|s| if let Some(mut s) = s.borrow_mut().take() && let Some(e) = s.engine.as_mut() { e.close() });
        if GIVE_WAY.get() {
            let _ = CloseHandle(once);
            let _ = std::process::Command::new(std::env::var("LOCALAPPDATA").unwrap_or_default() + "\\Programs\\Afterglow\\afterglow.exe").spawn();
        }
        Ok(())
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
            while let Some(m) = with(|s| s.engine.as_ref().and_then(Engine::inbox)).flatten() { with(|s| s.hear(m)); }
            if IsIconic(hwnd).as_bool() && with(|s| s.test).unwrap_or(false) { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); } // "show desktop" must not stop a test
            let shown = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
            let more = with(|s| { s.flush(); shown && s.frame() }).unwrap_or(false);
            if let Some(a) = with(|s| s.app.act.take()).flatten() {
                match a {
                    WinAct::Min => { let _ = ShowWindow(hwnd, SW_MINIMIZE); }
                    WinAct::Max => { let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                    WinAct::Close => { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                }
                continue;
            }
            if more { continue }
            // Nothing moves: sleep until something happens, or until the clock on screen has to move on.
            let wait = with(|s| s.pause(shown)).unwrap_or(500);
            MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            with(|s| if s.due.is_some_and(|d| Instant::now() >= d) { s.dirty = true });
            with(State::asked_shot);
        }
    }
}

impl State {
    /// How long the window may sleep, in milliseconds. Nothing on screen moves until then, so nothing is drawn either.
    fn pause(&mut self, shown: bool) -> u32 {
        let p = &self.app.player;
        let ticking = shown && (p.playing || self.app.ui.focus != 0 || self.shot.is_some());
        let mut s = if ticking { 0.25 } else { f32::INFINITY };
        if shown {
            s = s.min(self.app.ui.wake);
            if p.playing && self.app.open && let Lyrics::Timed(l) = &self.app.lyrics {
                // wake exactly when the next line is sung
                let now = p.now() + 0.12;
                if let Some(n) = l.iter().find(|l| l.at > now) { s = s.min((n.at - now).max(0.015)); }
            }
        }
        if let Some(left) = self.engine.as_ref().and_then(Engine::rest) { s = s.min(left.as_secs_f32() + 0.05); }
        self.due = s.is_finite().then(|| Instant::now() + Duration::from_secs_f32(s));
        let ms = if s.is_finite() { (s * 1000.0) as u32 } else { INFINITE };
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
                Ev::Button(_) if moved => break,
                Ev::Button(down) => {
                    (ui.down, ui.pressed, ui.released) = (down, down, !down);
                    self.events.pop_front();
                    break;
                }
            }
            self.events.pop_front();
        }
        !self.events.is_empty()
    }

    /// Developer runs: a file named shots/ask holds the name of the picture to take now.
    fn asked_shot(&mut self) {
        // a developer run proves every few seconds that the song really moves on
        thread_local!(static ASKED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });
        if self.test && ASKED.get().is_none_or(|t| t.elapsed().as_secs() >= 3) { ASKED.set(Some(Instant::now())); self.ask("clock", json!({}), Want::Clock); }
        // ... and runs the script in shots/js inside the page, to try things out without building
        if self.test && let Ok(js) = std::fs::read_to_string("shots/js") {
            let _ = std::fs::remove_file("shots/js");
            if let Some(id) = self.engine.as_ref().map(|e| e.run(&js)) { self.wants.insert(id, Want::Js); }
        }
        // ... and a command for the browser's own tools: its name, a space, its arguments as JSON
        if self.test && let Ok(cmd) = std::fs::read_to_string("shots/cdp") {
            let _ = std::fs::remove_file("shots/cdp");
            if let (Some(e), Some((m, args))) = (&self.engine, cmd.trim().split_once(' ')) { e.tool(m, args); }
        }
        if self.test && self.shot.is_none() && let Ok(name) = std::fs::read_to_string("shots/ask") {
            let _ = std::fs::remove_file("shots/ask");
            (self.shot, self.dirty) = (Some((format!("shots/{}.png", name.trim()), Instant::now())), true);
        }
    }

    /// Draws if there is a reason to. True when the next frame should follow at once.
    fn frame(&mut self) -> bool {
        if std::mem::take(&mut self.resized) { let _ = self.app.ui.g.resize(); self.dirty = true; }
        if self.app.pics.pump(&self.app.ui) { self.dirty = true; }
        if !self.dirty && self.events.is_empty() { return false }
        let rest = self.feed();
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(1.0 / 20.0);
        self.last = now;
        self.app.ui.begin(dt);
        self.app.draw();
        let more = self.app.ui.finish() || rest;
        let due = self.shot.take_if(|s| Instant::now() >= s.1);
        if self.app.ui.g.end(due.as_ref().map(|s| s.0.as_str()), !rest).is_err() { self.app.pics.forget(); }
        if due.is_some() { println!("shot saved"); }
        self.dirty = more;
        more || !self.app.out.is_empty()
    }

    fn ask(&mut self, op: &str, args: Value, want: Want) {
        let Some(e) = &self.engine else { return };
        let id = e.ask(op, args);
        self.wants.insert(id, want);
    }

    /// Carries out what the screens asked for.
    fn flush(&mut self) {
        for d in std::mem::take(&mut self.app.out) {
            self.dirty = true;
            match d {
                Do::Open(go) => {
                    let (ep, body) = match &go {
                        Go::Home => ("/browse", json!({"browseId": "FEmusic_home"})),
                        Go::Explore => ("/browse", json!({"browseId": "FEmusic_explore"})),
                        Go::Library => ("/browse", json!({"browseId": "FEmusic_library_landing"})),
                        Go::Search(q) => ("/search", json!({"query": q})),
                        Go::Page { id, params } if params.is_empty() => ("/browse", json!({"browseId": id})),
                        Go::Page { id, params } => ("/browse", json!({"browseId": id, "params": params})),
                    };
                    self.ask("fetch", json!({"ep": ep, "body": body}), Want::Page(go));
                }
                Do::More(go, token) => self.ask("fetch", json!({"ep": "/browse", "body": {"continuation": token}}), Want::More(go)),
                Do::Play { video, list, shuffle } => self.start(video, list, shuffle),
                Do::QueueTo(i) => self.play_at(i),
                Do::Toggle => self.toggle(),
                Do::Next => self.go_on(false),
                Do::Prev => self.go_back(),
                Do::Seek(t) => self.ask("seek", json!({"t": t}), Want::Nothing),
                Do::Volume(v) => self.ask("volume", json!({"v": (v * 100.0).round()}), Want::Nothing),
                Do::Shuffle => self.app.player.turn_shuffle(std::time::UNIX_EPOCH.elapsed().map_or(1, |d| d.as_nanos() as u64)),
                Do::Repeat => self.app.player.turn_repeat(),
                Do::Like => self.like(),
                Do::Suggest(q) => self.ask("fetch", json!({"ep": "/music/get_search_suggestions", "body": {"input": q}}), Want::Hints(q)),
                Do::Lyrics(t) => self.ask("fetch", json!({"ep": "/next", "body": {"videoId": t.id, "isAudioOnly": true}}), Want::LyricsTab(t.id)),
                Do::ShowSite(on) => if let Some(e) = &self.engine {
                    if on && self.app.status == Status::SignedOut { e.go(engine::SIGN_IN); }
                    e.show(on);
                },
            }
        }
    }

    /// Takes in one message from the music side.
    fn hear(&mut self, m: Msg) {
        self.dirty = true;
        match m {
            Msg::Up(ctl, web) => if let Some(e) = self.engine.as_mut() && let Err(x) = e.up(ctl, web) { self.app.status = Status::Down(x.message()); },
            Msg::Down(why) => self.app.status = Status::Down(why),
            Msg::SiteClosed => {}
            Msg::Said(text) => {
                let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
                match v["ev"].as_str() {
                    Some("ready") => {
                        self.app.player.volume = v["volume"].as_f64().unwrap_or(100.0) as f32 / 100.0;
                        if v["signed"].as_bool() == Some(true) {
                            if let Some(e) = &self.engine { e.show(false); e.settle(); }
                            self.app.ready();
                        } else { self.app.status = Status::SignedOut; self.app.pages.clear(); }
                    }
                    Some("blocked") => self.app.status = Status::Blocked,
                    Some("last") => {
                        // offered, not started: play goes on from here
                        let p = &mut self.app.player;
                        p.take(api::queue(&v), v["index"].as_u64().unwrap_or(0) as usize, None);
                        p.track = p.queue.get(p.index).cloned();
                        p.secs = p.track.as_ref().map_or(0.0, |t| t.secs as f32);
                    }
                    Some("ended") => self.go_on(true),
                    Some("key") => if v["k"] == "next" { self.go_on(false) } else { self.go_back() },
                    Some("state") => self.playing(&v),
                    _ => if let Some(w) = v["id"].as_u64().and_then(|id| self.wants.remove(&(id as u32))) { self.answer(w, &v); }
                }
            }
        }
        self.tell_discord();
    }

    fn tell_discord(&mut self) {
        let p = &self.app.player;
        let song = p.track.as_ref().filter(|_| p.loaded && p.playing && !p.ad && p.secs > 0.0).map(|t| {
            let from = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64).saturating_sub((p.now() * 1000.0) as u64);
            discord::Song { id: t.id.clone(), title: t.title.clone(), by: t.by(), album: t.album.name.clone(), art: pic::sized(&t.art, 512), from, to: from + (p.secs * 1000.0) as u64 }
        });
        self.discord.show(song);
    }

    // ---------- playing ----------

    /// Loads a song into the page's player, which starts it.
    fn load(&mut self, id: &str, at: f32) {
        let p = &mut self.app.player;
        (p.loaded, p.playing, p.waiting, p.pos, p.seen) = (true, true, true, at, Instant::now());
        self.ask("load", json!({"video": id, "at": at}), Want::Nothing);
    }

    fn play_at(&mut self, i: usize) {
        let p = &mut self.app.player;
        let Some(t) = p.queue.get(i).cloned() else { return };
        (p.index, p.secs) = (i, t.secs as f32);
        p.track = Some(t.clone());
        self.load(&t.id, 0.0);
        self.top_up();
    }

    /// Starts a song, and with it the list it belongs to; or a whole list from its first song.
    fn start(&mut self, video: String, list: String, shuffle: bool) {
        self.turn += 1;
        self.hungry = false;
        let list = if list.is_empty() { format!("RDAMVM{video}") } else { list }; // a song on its own starts the radio that follows it
        let mut body = json!({"playlistId": list, "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"});
        if video.is_empty() {
            if shuffle { body["params"] = json!("wAEB8gECKAE%3D"); } // the site's own code for "shuffle play"
        } else {
            body["videoId"] = json!(video);
            // plays at once under the name the screen already shows; the list catches up
            let t = self.app.known(&video);
            let p = &mut self.app.player;
            if let Some(t) = &t { p.secs = t.secs as f32; p.track = Some(t.clone()); }
            p.take(t.into_iter().collect(), 0, None); // the old list is over, so "next" waits for the new one
            self.load(&video, 0.0);
        }
        self.ask("fetch", json!({"ep": "/next", "body": body, "calm": !video.is_empty()}), Want::Queue { turn: self.turn, started: !video.is_empty() });
    }

    /// Asks for more songs before the queue runs out.
    fn top_up(&mut self) {
        if !self.app.player.runs_low() { return }
        let body = match self.app.player.more.take() {
            Some(More::Token(t)) => json!({"continuation": t, "isAudioOnly": true, "enablePersistentPlaylistPanel": true}),
            Some(More::Radio { list, params }) => json!({"playlistId": list, "params": params, "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"}),
            None => return,
        };
        self.ask("fetch", json!({"ep": "/next", "body": body}), Want::MoreQueue(self.turn));
    }

    /// Goes to the next song. `by_itself`: the last one ended.
    fn go_on(&mut self, by_itself: bool) {
        match self.app.player.after(by_itself) {
            Some(i) => self.play_at(i),
            None => {
                self.hungry = by_itself || self.wants.values().any(|w| matches!(w, Want::Queue { .. } | Want::MoreQueue(_)));
                self.top_up();
            }
        }
    }

    fn go_back(&mut self) {
        // like every player: a press in the middle of a song starts it again, one right at its start goes back
        let p = &self.app.player;
        match p.before() { Some(i) if p.now() < 4.0 => self.play_at(i), _ => { self.app.player.pos = 0.0; self.app.player.seen = Instant::now(); self.ask("seek", json!({"t": 0}), Want::Nothing) } }
    }

    fn toggle(&mut self) {
        let p = &self.app.player;
        // a page that has been at rest has let go of the song: it is loaded again at the second it was paused at
        let gone = !p.loaded || self.engine.as_ref().is_some_and(Engine::resting);
        match (&p.track, gone) {
            (Some(t), true) => { let (id, at) = (t.id.clone(), p.pos); self.load(&id, at); self.top_up(); }
            _ => self.ask("toggle", json!({}), Want::Nothing),
        }
    }

    fn like(&mut self) {
        // the screen has turned the heart already; the queue has to remember it too
        let p = &mut self.app.player;
        let Some((id, on)) = p.track.as_ref().map(|t| (t.id.clone(), t.liked == Some(true))) else { return };
        for t in p.queue.iter_mut().chain(&mut p.plain).filter(|t| t.id == id) { t.liked = Some(on); }
        self.ask("fetch", json!({"ep": if on { "/like/like" } else { "/like/removelike" }, "body": {"target": {"videoId": id}}}), Want::Nothing);
    }

    fn playing(&mut self, v: &Value) {
        if self.test { println!("[state playing={} wait={} t={:.1}]", v["playing"], v["wait"], v["t"].as_f64().unwrap_or(0.0)); }
        let num = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        if let Some(e) = &self.engine { e.heard(v["playing"] == true, v["wait"] == true, num("t")); }
        let id = v["id"].as_str().unwrap_or("");
        let known = self.app.known(id);
        let p = &mut self.app.player;
        self.app.still = v["there"] == true;
        if id.is_empty() || !p.loaded { return } // nothing loaded yet: what the screen offers to go on with stays
        (p.playing, p.waiting, p.ad) = (v["playing"] == true, v["wait"] == true, v["ad"] == true);
        (p.pos, p.seen, p.volume) = (num("t"), Instant::now(), num("volume") / 100.0);
        if num("secs") > 0.0 && !p.ad { p.secs = num("secs"); }
        if p.ad || p.track.as_ref().is_some_and(|t| t.id == id) { return }
        // the page plays something else than the screen says: believe the page
        let from = p.queue.get(p.index).filter(|t| t.id == id).cloned().or(known);
        p.track = Some(from.unwrap_or_else(|| Track { id: id.into(), title: v["title"].as_str().unwrap_or("").into(), artists: vec![Link { name: v["by"].as_str().unwrap_or("").into(), id: String::new() }], art: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), ..Default::default() }));
    }

    fn answer(&mut self, w: Want, v: &Value) {
        let ok = &v["ok"];
        let err = v["err"].as_str();
        match w {
            Want::Page(go) => {
                // developer runs keep the last search answer to look at its shape; other pages hold personal data and are not kept
                if self.test && matches!(go, Go::Search(_)) { let _ = std::fs::write("shots/search.json", ok.to_string()); }
                let page = api::page(ok);
                if self.test { println!("[page shelves={} tracks={}]", page.shelves.len(), page.tracks.len()); }
                let empty = page.head.is_none() && page.shelves.is_empty() && page.tracks.is_empty();
                self.app.pages.insert(go, match err {
                    Some(e) => Load::Failed(e.into()),
                    None if empty => Load::Failed("YouTube Music sent nothing this app can show.".into()),
                    None => Load::Ready(Rc::new(page)),
                });
            }
            Want::More(go) => if err.is_none() && let Some(Load::Ready(p)) = self.app.pages.get_mut(&go) {
                let more = api::page(ok);
                let p = Rc::make_mut(p);
                p.shelves.extend(more.shelves);
                p.tracks.extend(more.tracks);
                p.next = more.next;
            },
            Want::Queue { turn, started } => if turn == self.turn {
                let (tracks, on, more) = api::up_next(ok);
                if tracks.is_empty() { if !started { self.app.say("YouTube Music has nothing to play here."); } return }
                let p = &mut self.app.player;
                p.take(tracks, on, more);
                if started { p.track = p.queue.get(p.index).cloned().or(p.track.take()); self.top_up(); } else { let i = p.index; self.play_at(i); }
                if std::mem::take(&mut self.hungry) { self.go_on(false); }
            },
            Want::MoreQueue(turn) => if turn == self.turn && err.is_none() {
                let (tracks, _, more) = api::up_next(ok);
                self.app.player.extend(tracks, more);
                if std::mem::take(&mut self.hungry) { self.go_on(false); }
            },
            Want::Hints(q) => if self.app.wants_hints(&q) { self.app.hints = api::suggestions(ok) },
            Want::LyricsTab(id) => match api::lyrics_id(ok) {
                Some(b) => self.ask("fetch", json!({"ep": "/browse", "body": {"browseId": b}}), Want::LyricsText(id)),
                None => self.lyrics(&id, Lyrics::None),
            },
            Want::LyricsText(id) => self.lyrics(&id, api::plain_lyrics(ok).map_or(Lyrics::None, Lyrics::Plain)),
            Want::Js => println!("[js {} {}]", ok, err.unwrap_or("")),
            Want::Clock => println!("[clock {:.1} playing={}]", ok.as_f64().unwrap_or(-1.0), self.app.player.playing),
            Want::Nothing => if let Some(e) = err { self.app.say(&format!("That didn't work: {e}")); },
        }
    }

    fn lyrics(&mut self, id: &str, l: Lyrics) {
        if self.app.player.track.as_ref().is_some_and(|t| t.id == id) { self.app.lyrics = l; }
    }

    fn input(&mut self, l: LPARAM) {
        let k = self.app.ui.g.scale;
        self.events.push_back(Ev::At(((l.0 & 0xffff) as i16 as f32 / k, (l.0 >> 16 & 0xffff) as i16 as f32 / k)));
        self.dirty = true;
    }
}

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
                if !IsZoomed(h).as_bool() {
                    let (l, r, t, b) = (p.x < e, p.x >= rc.right - e, p.y < e, p.y >= rc.bottom - e);
                    let edge = match (l, r, t, b) {
                        (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ => HTNOWHERE,
                    };
                    if edge != HTNOWHERE { return LRESULT(edge as isize) }
                }
                let hit = with(|s| {
                    let k = s.app.ui.g.scale;
                    let at = (p.x as f32 / k, p.y as f32 / k);
                    if s.app.max_at.has(at) { return HTMAXBUTTON }
                    s.app.ui.mouse = at;
                    if at.1 < 60.0 && s.app.ui.idle_spot() { HTCAPTION } else { HTCLIENT }
                });
                return LRESULT(hit.unwrap_or(HTCLIENT) as isize);
            }
            // Windows 11 shows its snap layouts over a real maximize button, so its clicks arrive as frame messages
            WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => {
                with(|s| {
                    let r = s.app.max_at;
                    (s.app.ui.mouse, s.dirty) = ((r.cx(), r.cy()), true);
                    if m == WM_NCLBUTTONUP { s.app.act = Some(WinAct::Max); }
                });
                return zero;
            }
            WM_NCMOUSEMOVE => { with(|s| s.dirty = true); }
            WM_NCMOUSELEAVE | WM_MOUSELEAVE => { with(|s| { s.app.ui.mouse = (-1.0, -1.0); s.dirty = true; }); }
            WM_MOUSEMOVE => {
                if !with(|s| s.test).unwrap_or(false) { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
                with(|s| s.input(l));
                return zero;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(h);
                with(|s| { s.input(l); s.events.push_back(Ev::Button(true)); });
                return zero;
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                with(|s| { s.input(l); s.events.push_back(Ev::Button(false)); });
                return zero;
            }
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
                    VK_BACK => Some(Key::Back), VK_DELETE => Some(Key::Del), VK_RETURN => Some(Key::Enter), VK_ESCAPE => Some(Key::Esc), VK_TAB => Some(Key::Tab), VK_SPACE => Some(Key::Space),
                    VK_PRIOR => Some(Key::PageUp), VK_NEXT => Some(Key::PageDown),
                    k if ctrl && !alt && (0x41..=0x5A).contains(&k.0) => Some(Key::Char((k.0 as u8 as char).to_ascii_lowercase())), // AltGr is Ctrl+Alt: that is typing
                    _ => None,
                };
                if let Some(key) = key {
                    with(|s| { s.app.ui.keys.push(Press { key, ctrl, shift, alt }); s.dirty = true; });
                    if !alt { return zero }
                }
            }
            WM_CHAR => {
                // UTF-16: characters beyond the first plane arrive as two messages
                thread_local!(static HIGH: std::cell::Cell<u16> = const { std::cell::Cell::new(0) });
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
                with(|s| { s.dirty = true; s.frame(); });
                return zero;
            }
            WM_SIZING => { let _ = InvalidateRect(Some(h), None, false); }
            WM_ERASEBKGND => return LRESULT(1),
            WM_ACTIVATE => { with(|s| { (s.app.active, s.dirty) = (w.0 & 0xffff != 0, true); }); }
            WM_DPICHANGED => {
                let r = *(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                with(|s| s.resized = true);
                return zero;
            }
            WM_GETMINMAXINFO => {
                let k = GetDpiForWindow(h).max(96) as i32;
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 760 * k / 96, y: 560 * k / 96 };
                return zero;
            }
            WAKE => { with(|s| s.dirty = true); return zero; }
            // the user opens the app while a developer run is on: that run ends, and the real one starts
            SHOW if with(|s| s.test).unwrap_or(false) => { GIVE_WAY.set(true); let _ = DestroyWindow(h); return zero; }
            SHOW => {
                let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(h);
                return zero;
            }
            WM_DESTROY => { PostQuitMessage(0); return zero; }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}
