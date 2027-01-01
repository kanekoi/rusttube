//! The music side: the official YouTube Music page in a WebView2 whose window stays hidden unless its own page is needed.
use serde_json::{Value, json};
use std::{cell::{Cell, RefCell}, collections::VecDeque, rc::Rc, time::{Duration, Instant}};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::*, System::{LibraryLoader::GetModuleHandleW, Threading::*}, UI::WindowsAndMessaging::*},
    core::{Error, Result, *},
};

pub const HOME: &str = "https://music.youtube.com/";
pub const SIGN_IN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F";

/// How long after a pause the page is put to rest.
const REST: Duration = Duration::from_secs(12);
/// When memory is handed back after a burst of work, in seconds from the last time: soon after a song has started, because that is
/// when the page reaches for everything it has, then every 20 seconds. And at rest: a page has clocks of its own, and fetches back a little
/// with each of them.
const TRIMS: [f32; 6] = [1.2, 1.5, 2.0, 3.0, 6.0, 20.0];
const TRIM_AT_REST: f32 = 60.0;
/// How much the page, the browser behind it and each of its helpers may hold in between, in MB. Starting a song, a page goes through 80 MB in a
/// second, most of it only once: looked at ten times a second, it holds little more than it needs. Not a hard limit: with one the page had to
/// fetch everything back again and again, at 65 % of the processor.
const ROOM: (usize, usize, usize) = (25, 8, 5);
/// The page at rest: its own clocks wake it about once a minute, and what it takes for that moment it would keep.
const ROOM_AT_REST: usize = 8;

#[link(name = "kernel32")]
unsafe extern "system" { fn K32GetProcessMemoryInfo(p: HANDLE, to: *mut [usize; 12], len: u32) -> i32; }

/// One process of the engine.
struct Part { handle: HANDLE, kind: COREWEBVIEW2_PROCESS_KIND }
impl Drop for Part { fn drop(&mut self) { let _ = unsafe { CloseHandle(self.handle) }; } }
impl Part {
    /// What it has in memory for itself alone, in MB: the number that Task Manager shows.
    fn holds(&self) -> usize {
        let mut m = [0usize; 12];
        m[0] = size_of_val(&m);
        if unsafe { K32GetProcessMemoryInfo(self.handle, &mut m, size_of_val(&m) as u32) } == 0 { 0 } else { m[10] >> 20 }
    }
    fn let_go(&self) { let _ = unsafe { SetProcessWorkingSetSize(self.handle, usize::MAX, usize::MAX) }; }
}
/// Browser switches: no graphics card for a page nobody sees, small buffers for short-lived script objects, and the engine's own way of
/// behaving on computers with little memory. That one also keeps the script engine cleaning up all the time, and each of these rounds goes
/// through the whole of its memory: so this part of it is switched off again. Measured on 1 January 2027 over eight songs: never above 78 MB
/// instead of 112, at two thirds of the processor time.
const SWITCHES: &str = "--disable-gpu --enable-low-end-device-mode --js-flags=\"--max-semi-space-size=1 --no-optimize-for-size --no-memory-saver-mode --no-memory-reducer --heap-growing-percent=150\"";

pub enum Msg {
    Up(ICoreWebView2Controller, ICoreWebView2), Down(String), Said(String), SiteClosed,
    /// The page has come, or could not be reached.
    Arrived(bool),
    /// The page's process died; `all`: and the whole browser engine with it.
    Lost { all: bool },
    /// A song from the browser, handed over by another copy of this program.
    Sent(String),
}
type Inbox = Rc<RefCell<VecDeque<Msg>>>;

thread_local! {
    static INBOX: Inbox = Default::default();
    static CTL: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
}

/// What keeps the hidden page small. Developer runs can switch single parts off to see what each one saves.
#[derive(Clone)]
pub struct Diet {
    /// Extra switches for the browser engine.
    pub args: String,
    /// Let the page load pictures although nobody sees them.
    pub pictures: bool,
    /// Tell the page it is on screen. Otherwise it behaves like a tab in the background, which costs far less.
    pub awake: bool,
    /// Keep the page's own screens laid out.
    pub screens: bool,
    /// Give memory back to Windows whenever nothing needs it.
    pub low: bool,
    /// How large the page is while nobody sees it.
    pub size: (i32, i32),
    /// Starts songs in the background. Measured on 1 January 2027: coming to the front for it cost five times the processor time and
    /// 90 MB more at the top.
    pub back: bool,
}

impl Diet {
    pub fn normal() -> Diet { Diet { args: SWITCHES.into(), pictures: false, awake: false, screens: false, low: true, size: (320, 240), back: true } }
    pub fn from_env() -> Diet {
        let on = |k: &str, d: bool| std::env::var(k).map_or(d, |v| v == "1");
        let n = Diet::normal();
        Diet { args: std::env::var("AG_ARGS").unwrap_or(n.args), pictures: on("AG_PICTURES", n.pictures), awake: on("AG_AWAKE", n.awake), screens: on("AG_SCREENS", n.screens), low: on("AG_LOW", n.low), back: on("AG_BACK", n.back),
            size: std::env::var("AG_SIZE").ok().and_then(|s| { let (w, h) = s.split_once('x')?; Some((w.parse().ok()?, h.parse().ok()?)) }).unwrap_or(n.size) }
    }
}

pub struct Engine { host: HWND, web: Option<ICoreWebView2>, ctl: Option<ICoreWebView2Controller>, next: Cell<u32>, pub muted: bool, diet: Diet, is_front: Cell<bool>, rest: Cell<Option<Instant>>, trim: Cell<Option<Instant>>, trims: Cell<usize>, sweep: Cell<bool>,
    /// When the allowances are looked after next, and since when there has been work.
    look: Cell<Option<Instant>>,
    since: Cell<Instant>,
    parts: RefCell<(Option<Instant>, Vec<Part>)>, paused: Cell<bool>,
    /// The page has made a sound since it was loaded. Before that the engine holds all media back until the page has been on screen.
    warm: Cell<bool>,
    /// Since when it is silent: after five minutes the engine hardly lets a page in the background do anything.
    silent: Cell<Instant>,
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SIZE => CTL.with_borrow(|c| {
                if let Some(c) = c {
                    let _ = c.SetBounds(RECT { left: 0, top: 0, right: (l.0 & 0xffff) as i32, bottom: (l.0 >> 16 & 0xffff) as i32 });
                }
            }),
            WM_CLOSE => {
                // closing the site's window only hides it: the music comes from there
                let _ = ShowWindow(h, SW_HIDE);
                INBOX.with(|q| q.borrow_mut().push_back(Msg::SiteClosed));
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn wide(s: &str) -> CoTaskMemPWSTR<'_> { CoTaskMemPWSTR::from(s) }

impl Engine {
    /// Starts it in the background; `Msg::Up` or `Msg::Down` follows.
    pub fn start(muted: bool, diet: Diet) -> Result<Engine> {
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = w!("RustTubeSite");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: inst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() });
            let host = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("YouTube Music  -  RustTube"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1200, 860, None, None, Some(inst), None)?;
            let options = CoreWebView2EnvironmentOptions::default();
            options.set_additional_browser_arguments(format!("--autoplay-policy=no-user-gesture-required {}", diet.args).trim().into());
            let options: ICoreWebView2EnvironmentOptions = options.into();
            let own = diet.clone();
            let made = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |code, env| {
                match (code, env) {
                    (Ok(()), Some(env)) => {
                        let (own, maker) = (own.clone(), env.clone());
                        let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |code, ctl| {
                            let up = code.and_then(|()| ctl.ok_or(Error::from(E_POINTER))).and_then(|c| set_up(host, &c, &maker, &own).map(|w| Msg::Up(c, w)));
                            say(up.unwrap_or_else(|e| Msg::Down(e.message())));
                            Ok(())
                        }));
                        if let Err(e) = env.CreateCoreWebView2Controller(host, &done) { say(Msg::Down(e.message())); }
                    }
                    (Err(e), _) => say(Msg::Down(e.message())),
                    _ => say(Msg::Down("WebView2 did not start".into())),
                }
                Ok(())
            }));
            let dir = crate::pic::data_dir().join("WebView");
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), *wide(&dir.to_string_lossy()).as_ref().as_pcwstr(), &options, &made)?;
            Ok(Engine { host, web: None, ctl: None, next: Cell::new(1), muted, diet, is_front: Cell::new(true), rest: Cell::new(None), trim: Cell::new(Some(Instant::now() + Duration::from_secs(4))), trims: Cell::new(0), look: Cell::new(None), since: Cell::new(Instant::now()), parts: Default::default(), sweep: Cell::new(false), paused: Cell::new(true), warm: Cell::new(false), silent: Cell::new(Instant::now()) })
        }
    }

    pub fn up(&mut self, ctl: ICoreWebView2Controller, web: ICoreWebView2) -> Result<()> {
        unsafe {
            if self.muted { web.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?; }
            web.Navigate(*wide(HOME).as_ref().as_pcwstr())?;
        }
        (self.ctl, self.web) = (Some(ctl), Some(web));
        Ok(())
    }

    /// Sends a command to the page; returns the number its answer will carry.
    pub fn ask(&self, op: &str, mut args: Value) -> u32 {
        if matches!(op, "load" | "toggle" | "still") && !self.can_hide() { self.front(true); }
        if op == "load" {
            args["seen"] = json!(self.is_front.get()); // then the page waits until it really is on screen
            self.rest.set(None); // and stays there until this song has been heard
        }
        if op != "clock" { self.busy(); }
        let id = self.next.replace(self.next.get() + 1);
        debug_assert!(args.get("id").is_none() && args.get("op").is_none(), "these two names belong to the message itself");
        args["id"] = json!(id);
        args["op"] = json!(op);
        if let Some(w) = &self.web { let _ = unsafe { w.PostWebMessageAsJson(*wide(&args.to_string()).as_ref().as_pcwstr()) }; }
        id
    }

    /// Developer runs only: runs a script in the page; its answer comes back like that of any command.
    pub fn run(&self, js: &str) -> u32 {
        let id = self.next.replace(self.next.get() + 1);
        let js = format!("(async()=>{{try{{const r=await(async()=>{{{js}\n}})();chrome.webview.postMessage({{id:{id},ok:r??null}})}}catch(e){{chrome.webview.postMessage({{id:{id},err:String(e)}})}}}})()");
        if let Some(w) = &self.web { let _ = unsafe { w.ExecuteScript(*wide(&js).as_ref().as_pcwstr(), None) }; }
        id
    }

    /// Developer runs only: a command of the browser's own tools, such as its profiler. The answer goes to a file.
    pub fn tool(&self, method: &str, args: &str) {
        if method == "HeapProfiler.takeHeapSnapshot" && let Some(w) = &self.web {
            // it comes in pieces before the answer
            use std::io::Write;
            let _ = std::fs::write("shots/heap.pieces", "");
            let piece = DevToolsProtocolEventReceivedEventHandler::create(Box::new(|_, a| {
                let mut s = PWSTR::null();
                if let Some(a) = a { unsafe { a.ParameterObjectAsJson(&mut s)? }; }
                let _ = std::fs::OpenOptions::new().append(true).open("shots/heap.pieces").and_then(|mut f| writeln!(f, "{}", take_pwstr(s)));
                Ok(())
            }));
            let _ = unsafe { w.GetDevToolsProtocolEventReceiver(w!("HeapProfiler.addHeapSnapshotChunk")).and_then(|r| r.add_DevToolsProtocolEventReceived(&piece, &mut 0)) };
        }
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|code, json| { println!("[tool {}]", code.is_ok()); let _ = std::fs::write("shots/tool.json", json); Ok(()) }));
        if let Some(w) = &self.web { let _ = unsafe { w.CallDevToolsProtocolMethod(*wide(method).as_ref().as_pcwstr(), *wide(args).as_ref().as_pcwstr(), &done) }; }
    }

    /// Opens the music page anew, after it crashed or could not be reached.
    pub fn again(&self) { self.anew(); self.go(HOME); }

    /// The page starts from nothing, by our doing or its own: until it has made a sound it has to be on screen for that.
    pub fn anew(&self) { self.warm.set(false); self.front(true); }

    /// Whether there is a page at all. Otherwise only another start of the whole engine helps.
    pub fn alive(&self) -> bool { self.web.is_some() }

    /// A song was refused: the next one starts with the page on screen again, which works for all of them.
    pub fn doubt(&self) { self.warm.set(false); }

    /// Whether the page can start a song without being on screen.
    fn can_hide(&self) -> bool { self.diet.back && self.warm.get() && self.silent.get().elapsed() < Duration::from_secs(240) }

    pub fn go(&self, url: &str) {
        if let Some(w) = &self.web { let _ = unsafe { w.Navigate(*wide(url).as_ref().as_pcwstr()) }; }
    }

    /// Tells the page whether it is on screen. In the background it draws and lays out nothing, but it cannot start a song there.
    fn front(&self, on: bool) {
        if self.diet.awake || self.is_front.replace(on) == on { return }
        if let Some(c) = &self.ctl { let _ = unsafe { c.SetIsVisible(on) }; }
    }

    /// Every report of the player comes by here: once a song really runs, the page goes to the background; a song that is
    /// starting or stuck brings it back.
    pub fn heard(&self, playing: bool, waiting: bool, t: f32) {
        self.paused.set(!playing);
        self.rest.set(if playing || self.shown() { None } else { Some(Instant::now() + REST) });
        if playing && !waiting && t > 0.3 { self.warm.set(true); self.silent.set(Instant::now()); }
        if playing { self.front(self.shown() || !self.can_hide()); }
    }

    /// What is done once it has been quiet for a moment: a paused page goes to rest, and after a burst of work the memory it
    /// took is given back; our own too if `own`. Returns how long until the next of these.
    pub fn rest(&self, own: bool) -> Option<Duration> {
        let due = |c: &Cell<Option<Instant>>| { let now = c.get().is_some_and(|t| t <= Instant::now()); if now { c.set(None); } now };
        if due(&self.rest) && !self.shown() { self.front(false); }
        if due(&self.trim) && self.diet.low {
            if self.sweep.take() {
                // once, after the page let go of its screens: what they held is only free after the scripts' own clean-up
                let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                if let Some(w) = &self.web { let _ = unsafe { w.CallDevToolsProtocolMethod(w!("HeapProfiler.collectGarbage"), w!("{}"), &done) }; }
            } else if !self.shown() { self.give_back(own); }
            let n = self.trims.get() + 1;
            self.trims.set(n.min(TRIMS.len() - 1));
            let next = match TRIMS.get(n) { Some(s) => *s, None if self.paused.get() => TRIM_AT_REST, None => TRIMS[TRIMS.len() - 1] };
            self.trim.set(Some(Instant::now() + Duration::from_secs_f32(next)));
        }
        if due(&self.look) && self.diet.low {
            if !self.shown() { self.look_after(); }
            let wait = match self.since.get().elapsed().as_secs() { 0..15 => 100, _ if self.paused.get() => 5000, 15..60 => 500, _ => 2000 };
            self.look.set(Some(Instant::now() + Duration::from_millis(wait)));
        }
        // read only now: most of what was due has just been put off until later
        [&self.rest, &self.trim, &self.look].into_iter().filter_map(Cell::get).min().map(|t| t.saturating_duration_since(Instant::now()))
    }

    /// Work for the page: its memory is looked after closely again.
    fn busy(&self) {
        self.trims.set(0);
        self.trim.set(Some(Instant::now() + Duration::from_secs_f32(TRIMS[0])));
        self.since.set(Instant::now());
        self.look.set(Some(Instant::now() + Duration::from_millis(100)));
    }

    /// The window is out of sight: what it needed can go back to Windows.
    pub fn tidy_soon(&self) { self.busy(); }

    /// Paused so long that the page may have let go of the song: then it is better loaded again than asked to go on.
    pub fn resting(&self) -> bool { self.paused.get() && !self.is_front.get() && self.silent.get().elapsed() > Duration::from_secs(45) }

    /// The page is up and signed in: from now on it only has to play, so it lets go of everything else.
    pub fn settle(&self) {
        if !self.diet.screens { self.ask("slim", json!({"on": true})); self.sweep.set(true); }
        self.rest.set(Some(Instant::now() + REST));
    }

    /// Hands the memory nothing is using right now to Windows, the page's and our own; what is needed again comes back by itself.
    /// The engine has a "low memory" level for this too, but it also drops compiled code: the next song then cost twice the CPU.
    fn give_back(&self, own: bool) {
        self.find_parts();
        // the one that makes the sound is among the helpers: it must not have to fetch its memory back in the middle of a song
        for p in self.parts.borrow().1.iter().filter(|p| self.paused.get() || p.kind != COREWEBVIEW2_PROCESS_KIND_UTILITY) { p.let_go(); }
        if own { let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) }; }
    }

    /// Whoever holds more than its share lets go of it all: what it really needs is back in a moment. The process that makes the sound needs
    /// two MB and never gets there.
    fn look_after(&self) {
        if self.parts.borrow().0.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) { self.find_parts(); }
        for p in &self.parts.borrow().1 {
            let room = match p.kind { COREWEBVIEW2_PROCESS_KIND_RENDERER if self.paused.get() && self.since.get().elapsed().as_secs() > 15 => ROOM_AT_REST, COREWEBVIEW2_PROCESS_KIND_RENDERER => ROOM.0, COREWEBVIEW2_PROCESS_KIND_BROWSER => ROOM.1, _ => ROOM.2 };
            if p.holds() > room { p.let_go(); }
        }
    }

    fn find_parts(&self) {
        let list = || unsafe {
            let list = self.web.as_ref().ok_or(Error::from(E_POINTER))?.cast::<ICoreWebView2_2>()?.Environment()?.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
            let mut n = 0;
            list.Count(&mut n)?;
            (0..n).map(|i| {
                let (p, mut id, mut kind) = (list.GetValueAtIndex(i)?, 0, COREWEBVIEW2_PROCESS_KIND_RENDERER);
                p.ProcessId(&mut id)?;
                p.Kind(&mut kind)?;
                Ok(OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, id as u32).map(|handle| Part { handle, kind }).ok()) // one that has just ended is no longer there
            }).collect::<Result<Vec<_>>>()
        };
        *self.parts.borrow_mut() = (Some(Instant::now()), list().unwrap_or_default().into_iter().flatten().collect());
    }

    fn shown(&self) -> bool { unsafe { IsWindowVisible(self.host) }.as_bool() }

    /// Shows or hides the real page, for signing in, ads and anything only the site can answer.
    pub fn show(&self, on: bool) {
        if let Some(c) = &self.ctl {
            let mut rc = RECT { left: 0, top: 0, right: self.diet.size.0, bottom: self.diet.size.1 };
            if on { let _ = unsafe { GetClientRect(self.host, &mut rc) }; }
            let _ = unsafe { c.SetBounds(rc) };
        }
        self.rest.set(if on || !self.paused.get() { None } else { Some(Instant::now() + REST) });
        unsafe {
            let _ = ShowWindow(self.host, if on { SW_SHOWNORMAL } else { SW_HIDE });
            if on { let _ = SetForegroundWindow(self.host); }
        }
        if on { self.front(true); }
    }

    pub fn close(&mut self) {
        CTL.set(None);
        if let Some(c) = self.ctl.take() { let _ = unsafe { c.Close() }; }
        let _ = unsafe { DestroyWindow(self.host) };
    }
}

/// What has come in, one by one.
pub fn inbox() -> Option<Msg> { INBOX.with(|q| q.borrow_mut().pop_front()) }

pub fn say(m: Msg) { INBOX.with(|q| q.borrow_mut().push_back(m)) }

fn set_up(host: HWND, ctl: &ICoreWebView2Controller, env: &ICoreWebView2Environment, diet: &Diet) -> Result<ICoreWebView2> {
    unsafe {
        ctl.SetBounds(RECT { left: 0, top: 0, right: diet.size.0, bottom: diet.size.1 })?;
        ctl.SetIsVisible(true)?; // media only starts on a page that has been on screen once; settle() sends it to the background
        CTL.set(Some(ctl.clone()));
        let web = ctl.CoreWebView2()?;
        let s = web.Settings()?;
        s.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
        s.SetIsStatusBarEnabled(false)?;
        web.AddScriptToExecuteOnDocumentCreated(*wide(include_str!("bridge.js")).as_ref().as_pcwstr(), None)?;
        let mut token = 0;
        if !diet.pictures {
            // refused only while the page is hidden: signing in may need its pictures
            let env = env.clone();
            for kind in [COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT] { web.AddWebResourceRequestedFilter(w!("*"), kind)?; }
            web.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args && !IsWindowVisible(host).as_bool() {
                    a.SetResponse(&env.CreateWebResourceResponse(None, 403, w!("Not needed"), w!(""))?)?;
                }
                Ok(())
            })), &mut token)?;
        }
        web.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            // only the music page may talk to the app, not a sign-in page or a frame
            let mut src = PWSTR::null();
            args.Source(&mut src)?;
            if !take_pwstr(src).starts_with(HOME) { return Ok(()) }
            let mut s = PWSTR::null();
            args.WebMessageAsJson(&mut s)?;
            say(Msg::Said(take_pwstr(s)));
            Ok(())
        })), &mut token)?;
        web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |web, args| {
            let (mut ok, mut why) = (BOOL(1), COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN);
            if let Some(a) = args { a.IsSuccess(&mut ok)?; a.WebErrorStatus(&mut why)?; }
            if why != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED { say(Msg::Arrived(ok.as_bool())); }
            // no address bar here, so the title says whose page this is
            let mut src = PWSTR::null();
            if let Some(w) = web { w.Source(&mut src)?; }
            let host_name = take_pwstr(src).split('/').nth(2).unwrap_or("").to_string();
            SetWindowTextW(host, &HSTRING::from(format!("{host_name}  -  RustTube")))
        })), &mut token)?;
        let hung: Cell<Option<Instant>> = Cell::new(None);
        web.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
            if let Some(a) = args { a.ProcessFailedKind(&mut kind)?; }
            match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => say(Msg::Lost { all: true }),
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => say(Msg::Lost { all: false }),
                // told again and again while the page hangs: once can be a busy moment, twice in half a minute is not
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => if hung.replace(Some(Instant::now())).is_some_and(|t| t.elapsed().as_secs() < 30) { hung.set(None); say(Msg::Lost { all: false }) },
                _ => {} // helpers for sound, network and graphics come back by themselves
            }
            Ok(())
        })), &mut token)?;
        Ok(web)
    }
}
