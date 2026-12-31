//! Developer tool: a hidden, muted WebView2 on music.youtube.com that runs the scripts dropped into probe/in.js.
//! With --signin it first shows Google's own sign-in page in a normal window and hides itself once YouTube Music opens.
//! `//capture <file>` as the first line saves a picture of the page, `//goto <url>` navigates, `//quit` ends it.
use std::{cell::{Cell, RefCell}, fs, io::Write, path::Path, rc::Rc, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::*, System::{Com::*, LibraryLoader::GetModuleHandleW}, UI::{Shell::SHCreateStreamOnFileEx, WindowsAndMessaging::*}},
    core::*,
};

const SIGN_IN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F";
/// Says whether YouTube Music opened signed in; reports nothing about the account itself.
const SIGNED_IN: &str = "typeof ytcfg!=='undefined'||/not available/i.test(document.title)?chrome.webview.postMessage({signedIn:typeof ytcfg!=='undefined'&&!!ytcfg.get('LOGGED_IN'),blocked:/not available/i.test(document.title)}):0";

thread_local!(static CONTROLLER: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) });

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SIZE => CONTROLLER.with_borrow(|c| {
                if let Some(c) = c {
                    let _ = c.SetBounds(RECT { left: 0, top: 0, right: (l.0 & 0xffff) as i32, bottom: (l.0 >> 16 & 0xffff) as i32 });
                }
            }),
            WM_CLOSE => {
                log("[sign-in window closed by the user]");
                let _ = ShowWindow(h, SW_HIDE);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn log(line: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open("probe/out.log") {
        let _ = writeln!(f, "{line}");
    }
}

fn run(web: &ICoreWebView2, js: &str) -> windows::core::Result<()> {
    unsafe { web.ExecuteScript(*CoTaskMemPWSTR::from(js).as_ref().as_pcwstr(), None) }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let signin = std::env::args().any(|a| a == "--signin");
    let url = if signin { SIGN_IN } else { "https://music.youtube.com/" };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("AfterglowProbe");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        let hwnd = if signin {
            CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Afterglow sign-in"), WS_OVERLAPPEDWINDOW, 360, 90, 1200, 860, None, None, Some(hinst), None)?
        } else {
            // Real size but never shown: the page lays itself out as on a desktop, and nothing appears on the user's screen.
            CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("probe"), WS_POPUP, 0, 0, 1280, 800, None, None, Some(hinst), None)?
        };

        let options = CoreWebView2EnvironmentOptions::default();
        options.set_additional_browser_arguments("--autoplay-policy=no-user-gesture-required".into());
        let options: ICoreWebView2EnvironmentOptions = options.into();
        // the app's own profile, so signing in once is enough
        let profile = Path::new(&std::env::var("LOCALAPPDATA")?).join("Afterglow").join("WebView");
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                let dir = CoTaskMemPWSTR::from(profile.to_string_lossy().as_ref());
                CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), *dir.as_ref().as_pcwstr(), &options, &handler).map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |code, env| { code?; let _ = tx.send(env); Ok(()) }),
        )?;
        let env = rx.recv()?.ok_or("no environment")?;
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| env.CreateCoreWebView2Controller(hwnd, &handler).map_err(webview2_com::Error::WindowsError)),
            Box::new(move |code, c| { code?; let _ = tx.send(c); Ok(()) }),
        )?;
        let controller = rx.recv()?.ok_or("no controller")?;
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc)?;
        controller.SetBounds(rc)?;
        controller.SetIsVisible(true)?;
        CONTROLLER.set(Some(controller.clone()));
        let web = controller.CoreWebView2()?;
        web.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
        let mut token = 0;
        web.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut s = PWSTR::null();
                args.WebMessageAsJson(&mut s)?;
                let s = take_pwstr(s);
                if s.contains("\"signedIn\":true") && IsWindowVisible(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                log(&s);
            }
            Ok(())
        })), &mut token)?;
        let loads = Rc::new(Cell::new(0));
        web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            loads.set(loads.get() + 1);
            let (mut ok, mut src) = (BOOL(0), PWSTR::null());
            if let Some(a) = args { a.IsSuccess(&mut ok)?; }
            let Some(sender) = sender else { return Ok(()) };
            sender.Source(&mut src)?;
            let src = take_pwstr(src);
            let host = src.split('/').nth(2).unwrap_or(""); // only the site: sign-in addresses carry tokens
            if signin {
                // the window has no address bar, so its title says whose page this is
                SetWindowTextW(hwnd, &HSTRING::from(format!("{host}  -  Sign in to YouTube Music for Afterglow")))?;
            }
            log(&format!("[loaded #{} ok={} {host}]", loads.get(), ok.as_bool()));
            if host == "music.youtube.com" { run(&sender, SIGNED_IN)?; }
            Ok(())
        })), &mut token)?;
        web.Navigate(*CoTaskMemPWSTR::from(url).as_ref().as_pcwstr())?;
        if signin {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
        }

        SetTimer(Some(hwnd), 1, 150, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.hwnd == hwnd && Path::new("probe/in.js").exists() {
                let Ok(js) = fs::read_to_string("probe/in.js") else { continue };
                let _ = fs::remove_file("probe/in.js");
                let first = js.lines().next().unwrap_or("").trim().to_string();
                if first == "//quit" {
                    break;
                } else if let Some(u) = first.strip_prefix("//goto ") {
                    web.Navigate(*CoTaskMemPWSTR::from(u).as_ref().as_pcwstr())?;
                } else if let Some(f) = first.strip_prefix("//capture ") {
                    let stream = SHCreateStreamOnFileEx(&HSTRING::from(f), 0x1001, 0x80, true, None)?; // STGM_CREATE | STGM_WRITE
                    let (name, keep) = (f.to_string(), stream.clone());
                    web.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &CapturePreviewCompletedHandler::create(Box::new(move |r| {
                        let _ = keep.Commit(STGC_DEFAULT);
                        log(&format!("[captured {name} {}]", r.is_ok()));
                        Ok(())
                    })))?;
                } else {
                    run(&web, &format!("(async()=>{{try{{const r=await(async()=>{{{js}\n}})();chrome.webview.postMessage({{ok:true,r}})}}catch(e){{chrome.webview.postMessage({{ok:false,e:String(e&&e.stack||e)}})}}}})()"))?;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        controller.Close()?;
    }
    log("[probe ended]");
    Ok(())
}
