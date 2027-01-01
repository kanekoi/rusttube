//! Developer tool: a bare page in the same engine, without the app, driven by lines on standard input, to try switches and habits out and see what
//! each process takes. Its profile is its own and signed out. usage: page "<switches>" < steps
//! page map <process id>: what a running process has in memory, by blocks.
//! Steps: go <url> | wait <ms> | size <w> <h> | show <0|1> | js <script> | trim <kinds or all> | trims <s,s,s> (after every js) | watch <label> | sum
use std::{cell::RefCell, collections::{BTreeMap, VecDeque}, io::BufRead, rc::Rc, time::{Duration, Instant}};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{Error, Result};
use windows::{Win32::{Foundation::*, System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*}, UI::WindowsAndMessaging::*}, core::*};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, to: *mut u8, len: u32, need: *mut u32) -> i32;
    fn NtQueryInformationProcess(p: HANDLE, class: u32, to: *mut u8, len: u32, need: *mut u32) -> i32;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Region { base: usize, block: usize, first: u32, part: u16, size: usize, state: u32, protect: u32, kind: u32 }
#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualQueryEx(p: HANDLE, at: usize, to: *mut Region, len: usize) -> usize;
    fn K32QueryWorkingSetEx(p: HANDLE, pages: *mut [usize; 2], len: u32) -> i32;
}

/// Which parts of a process are in memory and its own: the largest blocks first, with how large they were reserved and how much is in use.
fn map(pid: usize) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid as u32) else { println!("   no access"); return };
        let (mut at, mut r, mut sums) = (0usize, Region::default(), BTreeMap::<(usize, u32), (f32, f32, usize)>::new());
        while VirtualQueryEx(p, at, &mut r, size_of::<Region>()) != 0 {
            if r.state == 0x1000 && r.kind == 0x20000 {
                for chunk in (0..r.size / 4096).collect::<Vec<_>>().chunks(4096) {
                    let mut pages: Vec<[usize; 2]> = chunk.iter().map(|i| [r.base + i * 4096, 0]).collect();
                    K32QueryWorkingSetEx(p, pages.as_mut_ptr(), (pages.len() * 16) as u32);
                    let here = pages.iter().filter(|x| x[1] & 1 != 0 && x[1] >> 15 & 1 == 0).count(); // in memory and not shared
                    let s = sums.entry((r.block, r.protect)).or_default();
                    s.0 += here as f32 / 256.0; s.1 += pages.len() as f32 / 256.0; s.2 += 1;
                }
            }
            at = r.base + r.size;
        }
        let mut all: Vec<_> = sums.into_iter().filter(|s| s.1.0 > 0.4).collect();
        all.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        println!("   private memory in use: {:.1} MB", all.iter().map(|a| a.1.0).sum::<f32>());
        for ((block, protect), (here, size, n)) in all.iter().take(16) { println!("   {here:6.1} of {size:6.1} MB  block {block:12x}  protection {protect:x}  {n} pieces"); }
        let _ = CloseHandle(p);
    }
}

/// pid -> (parent, private bytes in memory, processor time in ms)
fn all() -> BTreeMap<usize, (usize, f32, f64)> {
    thread_local!(static ROOM: RefCell<Vec<u64>> = RefCell::new(vec![0; 1 << 20]));
    ROOM.with_borrow_mut(|b| unsafe {
        let (p, mut need, mut out) = (b.as_mut_ptr().cast::<u8>(), 0, BTreeMap::new());
        if NtQuerySystemInformation(5, p, 8 << 20, &mut need) != 0 { return out }
        let mut at = p;
        loop {
            let num = |o: usize| at.add(o).cast::<i64>().read_unaligned();
            out.insert(num(80) as usize, (num(88) as usize, num(8) as f32 / 1048576.0, (num(40) + num(48)) as f64 / 1e4));
            match at.cast::<u32>().read_unaligned() { 0 => return out, n => at = at.add(n as usize) }
        }
    })
}

fn kind(pid: usize) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) else { return "?".into() };
        let (mut b, mut need) = (vec![0u64; 8192], 0);
        let got = NtQueryInformationProcess(p, 60, b.as_mut_ptr().cast(), 65536, &mut need);
        let _ = CloseHandle(p);
        if got != 0 { return "?".into() }
        let len = b.as_ptr().cast::<u16>().read() as usize / 2;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(b.as_ptr().cast::<u8>().add(16).cast::<u16>(), len));
        let after = |k: &str| text.split(k).nth(1).map(|s| s.split([' ', '"']).next().unwrap_or("").to_string());
        after("--utility-sub-type=").map(|s| s.split('.').next().unwrap_or("").into()).or(after("--type=")).unwrap_or("browser".into())
    }
}

fn wide(s: &str) -> CoTaskMemPWSTR<'_> { CoTaskMemPWSTR::from(s) }

fn main() -> Result<()> {
    let args = std::env::args().nth(1).unwrap_or_default();
    if args == "map" { map(std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(0)); return Ok(()) } // of any process
    let steps: VecDeque<String> = std::io::stdin().lock().lines().map_while(std::result::Result::ok).filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: w!("PageLab"), ..Default::default() });
        let host = CreateWindowExW(WINDOW_EX_STYLE(0), w!("PageLab"), w!("lab"), WS_OVERLAPPEDWINDOW, 0, 0, 1200, 860, None, None, Some(inst), None)?;
        type Got = Rc<RefCell<Option<(ICoreWebView2Controller, ICoreWebView2)>>>;
        let got: Got = Default::default();
        let options = CoreWebView2EnvironmentOptions::default();
        options.set_additional_browser_arguments(format!("--autoplay-policy=no-user-gesture-required {args}"));
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let to = got.clone();
        let made = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |_, env| {
            let to = to.clone();
            let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |code, ctl| {
                let Some(c) = ctl else { println!("no page: {code:?}"); return Ok(()) };
                let w = c.CoreWebView2()?;
                w.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
                *to.borrow_mut() = Some((c, w));
                Ok(())
            }));
            env.ok_or(Error::from(E_POINTER))?.CreateCoreWebView2Controller(host, &done)
        }));
        let dir = std::env::temp_dir().join("rusttube-page-lab");
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), *wide(&dir.to_string_lossy()).as_ref().as_pcwstr(), &options, &made)?;
        let (mut steps, mut until, born) = (steps, Instant::now(), Instant::now());
        let most = std::env::var("PAGE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(55); // never left running by mistake
        let (mut names, mut seen, mut label, mut was, mut tick): (BTreeMap<usize, String>, Vec<(f32, BTreeMap<String, f32>)>, Option<(String, Instant, f64)>, f64, Instant) = (Default::default(), vec![], None, 0.0, Instant::now());
        let (mut trims, mut due): (Vec<f32>, VecDeque<Instant>) = (vec![], VecDeque::new());
        let trim = |names: &BTreeMap<usize, String>, which: &str| for (id, n) in names {
            if which != "all" && !which.split(',').any(|w| n.starts_with(w)) { continue }
            if let Ok(p) = OpenProcess(PROCESS_SET_QUOTA, false, *id as u32) { let _ = SetProcessWorkingSetSize(p, usize::MAX, usize::MAX); let _ = CloseHandle(p); }
        };
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            let now = Instant::now();
            if due.front().is_some_and(|d| *d <= now) { due.pop_front(); trim(&names, "all"); }
            if now >= tick {
                tick += Duration::from_millis(200);
                let a = all();
                // the engine may still be there from a run before: it says itself which process it is
                let mut root = 0;
                if let Some((_, w)) = got.borrow().as_ref() { let _ = w.BrowserProcessId(&mut root); }
                let mut ids: Vec<usize> = a.contains_key(&(root as usize)).then_some(root as usize).into_iter().collect();
                loop { let n = ids.len(); for (id, p) in &a { if !ids.contains(id) && ids.contains(&p.0) { ids.push(*id); } } if ids.len() == n { break } }
                let (mut sum, mut ms, mut each) = (0.0, 0.0, BTreeMap::new());
                names.retain(|id, _| ids.contains(id));
                for id in &ids {
                    let n = names.entry(*id).or_insert_with(|| kind(*id)).clone();
                    let (_, mb, t) = a[id];
                    sum += mb; ms += t; *each.entry(n).or_insert(0.0) += mb;
                }
                was = ms;
                if label.is_some() { seen.push((sum, each)); }
            }
            let ready = got.borrow().clone();
            if let Some((c, w)) = ready && now >= until && let Some(s) = steps.pop_front() {
                let (what, rest) = s.split_once(' ').unwrap_or((&s, ""));
                match what {
                    "go" => w.Navigate(*wide(rest).as_ref().as_pcwstr())?,
                    "wait" => until = now + Duration::from_millis(rest.parse().unwrap_or(0)),
                    "size" => { let (a, b) = rest.split_once(' ').unwrap(); c.SetBounds(RECT { left: 0, top: 0, right: a.parse().unwrap(), bottom: b.parse().unwrap() })? }
                    "show" => c.SetIsVisible(rest == "1")?,
                    "js" => {
                        let done = ExecuteScriptCompletedHandler::create(Box::new(|_, r| { println!("   js: {}", r.chars().take(300).collect::<String>()); Ok(()) }));
                        w.ExecuteScript(*wide(rest).as_ref().as_pcwstr(), &done)?;
                        due = trims.iter().scan(0.0, |t, s| { *t += s; Some(now + Duration::from_secs_f32(*t)) }).collect();
                    }
                    // trace on ... trace off <file>: what the page's engine does, in Chrome's own format
                    "trace" => if rest == "on" {
                        let got = DevToolsProtocolEventReceivedEventHandler::create(Box::new(|_, a| {
                            let mut s = PWSTR::null();
                            if let Some(a) = a { a.ParameterObjectAsJson(&mut s)?; }
                            use std::io::Write;
                            let _ = std::fs::OpenOptions::new().append(true).create(true).open("shots/lab/trace.part").and_then(|mut f| writeln!(f, "{}", take_pwstr(s)));
                            Ok(())
                        }));
                        let _ = std::fs::remove_file("shots/lab/trace.part");
                        w.GetDevToolsProtocolEventReceiver(w!("Tracing.dataCollected"))?.add_DevToolsProtocolEventReceived(&got, &mut 0)?;
                        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|c, r| { println!("   tracing: {c:?} {r}"); Ok(()) }));
                        w.CallDevToolsProtocolMethod(w!("Tracing.start"), w!("{\"transferMode\":\"ReportEvents\",\"traceConfig\":{\"includedCategories\":[\"v8\",\"v8.gc\",\"disabled-by-default-v8.gc\",\"devtools.timeline\",\"blink_gc\",\"disabled-by-default-v8.compile\",\"toplevel\"]}}"), &done)?;
                    } else {
                        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                        w.CallDevToolsProtocolMethod(w!("Tracing.end"), w!("{}"), &done)?;
                    },
                    "map" => if let Some((id, _)) = all().into_iter().filter(|(id, _)| names.get(id).is_some_and(|n| n.starts_with("renderer"))).max_by(|a, b| a.1.1.total_cmp(&b.1.1)) { println!("   {rest}"); map(id) },
                    "trim" => trim(&names, rest),
                    "trims" => trims = rest.split(',').filter_map(|s| s.parse().ok()).collect(),
                    "watch" => { label = Some((rest.into(), now, was)); seen.clear(); }
                    "sum" => if let Some((name, t0, ms0)) = label.take() && !seen.is_empty() {
                        let top = seen.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                        let secs = t0.elapsed().as_secs_f64();
                        let mut parts: Vec<_> = top.1.iter().collect();
                        parts.sort_by(|a, b| b.1.total_cmp(a.1));
                        println!("{name}: highest {:.0} MB, average {:.0}, last {:.0}; processor {:.0} ms in {secs:.1} s", top.0, seen.iter().map(|s| s.0).sum::<f32>() / seen.len() as f32, seen.last().unwrap().0, was - ms0);
                        println!("   at the highest: {}", parts.iter().map(|(k, v)| format!("{k} {v:.1}")).collect::<Vec<_>>().join(", "));
                        println!("   per second: {}", seen.chunks(5).map(|c| format!("{:.0}", c.iter().map(|s| s.0).fold(0.0, f32::max))).collect::<Vec<_>>().join(" "));
                    },
                    _ => println!("? {s}"),
                }
                continue;
            }
            if steps.is_empty() && now >= until || born.elapsed().as_secs() > most { if let Some((c, _)) = got.borrow_mut().take() { let _ = c.Close(); } return Ok(()) }
            MsgWaitForMultipleObjectsEx(None, 20, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}
