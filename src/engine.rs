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
/// How often a page in the background gives back memory it does not use.
const TRIM: Duration = Duration::from_secs(20);

pub enum Msg { Up(ICoreWebView2Controller, ICoreWebView2), Down(String), Said(String), SiteClosed }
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
}

impl Diet {
    pub fn normal() -> Diet { Diet { args: "--disable-gpu".into(), pictures: false, awake: false, screens: false, low: true } }
    pub fn from_env() -> Diet {
        let on = |k: &str, d: bool| std::env::var(k).map_or(d, |v| v == "1");
        let n = Diet::normal();
        Diet { args: std::env::var("AG_ARGS").unwrap_or(n.args), pictures: on("AG_PICTURES", n.pictures), awake: on("AG_AWAKE", n.awake), screens: on("AG_SCREENS", n.screens), low: on("AG_LOW", n.low) }
    }
}

pub struct Engine { host: HWND, web: Option<ICoreWebView2>, ctl: Option<ICoreWebView2Controller>, next: Cell<u32>, pub muted: bool, diet: Diet, is_front: Cell<bool>, rest: Cell<Option<Instant>>, trim: Cell<Option<Instant>>, paused: Cell<bool> }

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
            let class = w!("AfterglowSite");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: inst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() });
            let host = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("YouTube Music  -  Afterglow"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1200, 860, None, None, Some(inst), None)?;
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
            Ok(Engine { host, web: None, ctl: None, next: Cell::new(1), muted, diet, is_front: Cell::new(true), rest: Cell::new(None), trim: Cell::new(None), paused: Cell::new(true) })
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

    pub fn inbox(&self) -> Option<Msg> { INBOX.with(|q| q.borrow_mut().pop_front()) }

    /// Sends a command to the page; returns the number its answer will carry.
    pub fn ask(&self, op: &str, mut args: Value) -> u32 {
        if matches!(op, "load" | "toggle" | "still") { self.front(true); }
        if op != "clock" { self.trim.set(Some(Instant::now() + Duration::from_secs(5))); }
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
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|code, json| { println!("[tool {}]", code.is_ok()); let _ = std::fs::write("shots/tool.json", json); Ok(()) }));
        if let Some(w) = &self.web { let _ = unsafe { w.CallDevToolsProtocolMethod(*wide(method).as_ref().as_pcwstr(), *wide(args).as_ref().as_pcwstr(), &done) }; }
    }

    pub fn go(&self, url: &str) {
        if let Some(w) = &self.web { let _ = unsafe { w.Navigate(*wide(url).as_ref().as_pcwstr()) }; }
    }

    /// Tells the page whether it is on screen. In the background it draws and lays out nothing, but it cannot start a song there.
    fn front(&self, on: bool) {
        if self.diet.awake || self.is_front.replace(on) == on { return }
        if let Some(c) = &self.ctl { let _ = unsafe { c.SetIsVisible(on) }; }
        if !on { self.trim.set(Some(Instant::now() + Duration::from_secs(5))); } // what starting took is only free a moment later
    }

    /// Every report of the player comes by here: once a song really runs, the page goes to the background; a song that is
    /// starting or stuck brings it back.
    pub fn heard(&self, playing: bool, waiting: bool, t: f32) {
        self.paused.set(!playing);
        self.rest.set(if playing { None } else { Some(Instant::now() + REST) });
        if playing { self.front(waiting || t < 1.5); }
    }

    /// What is done once it has been quiet for a moment: a paused page goes to rest, and after a burst of work the memory it
    /// took is given back. Returns how long until the next of these.
    pub fn rest(&self) -> Option<Duration> {
        let due = |c: &Cell<Option<Instant>>| {
            let left = c.get()?.saturating_duration_since(Instant::now());
            if left.is_zero() { c.set(None); }
            Some(left)
        };
        let (rest, trim) = (due(&self.rest), due(&self.trim));
        if rest == Some(Duration::ZERO) { self.front(false); }
        if trim == Some(Duration::ZERO) && self.diet.low && !self.is_front.get() {
            self.give_back();
            self.trim.set(Some(Instant::now() + TRIM));
        }
        [rest, trim].into_iter().flatten().filter(|d| !d.is_zero()).min()
    }

    /// Paused long enough that the page was put to rest.
    pub fn resting(&self) -> bool { self.paused.get() && !self.is_front.get() }

    /// The page is up and signed in: from now on it only has to play, so it lets go of everything else.
    pub fn settle(&self) {
        if !self.diet.screens { self.ask("slim", json!({"on": true})); }
        self.rest.set(Some(Instant::now() + REST));
    }

    /// Hands the memory nothing is using right now to Windows, the page's and our own; what is needed again comes back by itself.
    /// The engine has a "low memory" level for this too, but it also drops compiled code: the next song then cost twice the CPU.
    fn give_back(&self) {
        unsafe {
            let ids = || -> Result<Vec<u32>> {
                let list = self.web.as_ref().ok_or(Error::from(E_POINTER))?.cast::<ICoreWebView2_2>()?.Environment()?.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
                let mut n = 0;
                list.Count(&mut n)?;
                (0..n).map(|i| { let mut id = 0; list.GetValueAtIndex(i)?.ProcessId(&mut id)?; Ok(id as u32) }).collect()
            };
            for id in ids().unwrap_or_default() {
                if let Ok(p) = OpenProcess(PROCESS_SET_QUOTA, false, id) { let _ = SetProcessWorkingSetSize(p, usize::MAX, usize::MAX); let _ = CloseHandle(p); }
            }
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    /// Shows or hides the real page, for signing in, ads and anything only the site can answer.
    pub fn show(&self, on: bool) {
        unsafe {
            let _ = ShowWindow(self.host, if on { SW_SHOWNORMAL } else { SW_HIDE });
            if on { let _ = SetForegroundWindow(self.host); }
        }
    }

    pub fn close(&mut self) {
        CTL.set(None);
        if let Some(c) = self.ctl.take() { let _ = unsafe { c.Close() }; }
    }
}

fn say(m: Msg) { INBOX.with(|q| q.borrow_mut().push_back(m)) }

fn set_up(host: HWND, ctl: &ICoreWebView2Controller, env: &ICoreWebView2Environment, diet: &Diet) -> Result<ICoreWebView2> {
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(host, &mut rc)?;
        ctl.SetBounds(rc)?;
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
        web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |web, _| {
            // no address bar here, so the title says whose page this is
            let mut src = PWSTR::null();
            if let Some(w) = web { w.Source(&mut src)?; }
            let host_name = take_pwstr(src).split('/').nth(2).unwrap_or("").to_string();
            SetWindowTextW(host, &HSTRING::from(format!("{host_name}  -  Afterglow")))
        })), &mut token)?;
        web.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(|_, _| {
            say(Msg::Down("The player stopped".into()));
            Ok(())
        })), &mut token)?;
        Ok(web)
    }
}
