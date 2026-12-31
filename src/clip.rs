//! Text on the Windows clipboard.
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT},
};

pub fn get() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() { return None }
            let most = GlobalSize(g) / 2;
            let len = (0..most).take_while(|i| *p.add(*i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(g);
            Some(s)
        });
        let _ = CloseClipboard();
        text
    }
}

pub fn set(s: &str) {
    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) else { return };
        let p = GlobalLock(g) as *mut u16;
        if p.is_null() { let _ = GlobalFree(Some(g)); return }
        std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
        let _ = GlobalUnlock(g);
        let taken = OpenClipboard(None).is_ok() && {
            let ok = EmptyClipboard().is_ok() && SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(g.0))).is_ok();
            let _ = CloseClipboard();
            ok
        };
        if !taken { let _ = GlobalFree(Some(g)); } // the clipboard owns it only after a successful set
    }
}
