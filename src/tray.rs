//! The icon next to the clock, its menu, and where the small player goes.
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW},
        UI::{HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi}, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

fn data(hwnd: HWND, call: u32) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uCallbackMessage: call, uFlags: NIF_MESSAGE | NIF_SHOWTIP, ..Default::default() };
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    d
}

/// A line of the menu that only says something.
pub const ONLY_TEXT: usize = 99;

/// Puts the icon there; false if there is no taskbar yet. Again after the taskbar was restarted: it forgets its icons.
pub fn add(hwnd: HWND, call: u32) -> bool {
    unsafe {
        let mut d = data(hwnd, call);
        let side = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
        if let Ok(i) = GetModuleHandleW(None).and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, side, side, LR_DEFAULTCOLOR)) { d.hIcon = HICON(i.0); d.uFlags |= NIF_ICON; }
        // a taskbar that still has it refuses a second one
        let done = (Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool()) && Shell_NotifyIconW(NIM_SETVERSION, &d).as_bool();
        if !d.hIcon.is_invalid() { let _ = DestroyIcon(d.hIcon); }
        done
    }
}

/// The text shown when the mouse rests on the icon.
pub fn tip(hwnd: HWND, text: &str) {
    let mut d = data(hwnd, 0);
    d.uFlags = NIF_TIP | NIF_SHOWTIP;
    let mut n = 0;
    let fits = text.chars().take_while(|c| { n += c.len_utf16(); n < 128 }).collect::<String>(); // never half a character
    for (to, c) in d.szTip.iter_mut().zip(fits.encode_utf16()) { *to = c; }
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

pub fn remove(hwnd: HWND) { let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(hwnd, 0)) }; }

/// Shows the menu at the mouse and returns the number of what was chosen. An empty text draws a line.
pub fn menu(hwnd: HWND, items: &[(usize, &str)], light: bool) -> usize {
    unsafe {
        // Windows has dark menus but no documented way to ask for them: ordinal 135 of uxtheme, 2 = dark and 3 = light whatever the system says
        if let Ok(m) = LoadLibraryW(w!("uxtheme.dll")) && let Some(f) = GetProcAddress(m, PCSTR(135 as _)) {
            let prefer: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            prefer(if light { 3 } else { 2 });
        }
        let Ok(m) = CreatePopupMenu() else { return 0 };
        for (n, text) in items {
            let _ = if text.is_empty() { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, if *n == ONLY_TEXT { MF_STRING | MF_GRAYED } else { MF_STRING }, *n, &HSTRING::from(*text)) };
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd); // without this the menu stays open when something else is clicked
        let got = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, p.x, p.y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        got.0 as usize
    }
}

/// Where a box of `w` x `h` goes so that it sits at the icon (or at `click`, where the mouse was).
pub fn spot(hwnd: HWND, click: Option<POINT>, w: i32, h: i32, gap: i32) -> (i32, i32) {
    unsafe {
        let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
        let at = click.or_else(|| Shell_NotifyIconGetRect(&id).ok().map(|r| POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }));
        let screen = MonitorFromPoint(at.unwrap_or_default(), if at.is_some() { MONITOR_DEFAULTTONEAREST } else { MONITOR_DEFAULTTOPRIMARY });
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(screen, &mut m);
        beside(at.unwrap_or(POINT { x: m.rcWork.right, y: m.rcWork.bottom }), m.rcWork, w, h, gap)
    }
}

fn beside(at: POINT, work: RECT, w: i32, h: i32, gap: i32) -> (i32, i32) {
    let far = (work.right - w - gap).max(work.left + gap);
    let y = if at.y > (work.top + work.bottom) / 2 { work.bottom - h - gap } else { work.top + gap };
    ((at.x - w / 2).clamp(work.left + gap, far), y)
}

#[test]
fn the_small_player_stays_on_the_screen() {
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
    assert_eq!(beside(POINT { x: 1700, y: 1056 }, work, 400, 160, 12), (1500, 860), "above the icon");
    assert_eq!(beside(POINT { x: 1900, y: 1056 }, work, 400, 160, 12), (1508, 860), "not past the right edge");
    assert_eq!(beside(POINT { x: 960, y: 10 }, RECT { top: 40, ..work }, 400, 160, 12), (760, 52), "below a bar at the top");
}
