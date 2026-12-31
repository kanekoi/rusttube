//! A plain HTTPS GET through Windows' own WinHTTP, for cover pictures and lyrics. Carries no cookies and no account data.
use windows::{Win32::Networking::WinHttp::*, core::*};

struct H(*mut core::ffi::c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() { let _ = unsafe { WinHttpCloseHandle(self.0) }; }
    }
}
fn handle(h: *mut core::ffi::c_void) -> Result<H> { if h.is_null() { Err(Error::from_thread()) } else { Ok(H(h)) } }

/// One per thread: keeps connections open between requests.
pub struct Http(H);

impl Http {
    pub fn new() -> Result<Http> {
        unsafe {
            let s = handle(WinHttpOpen(w!("Afterglow/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(s.0, 8_000, 8_000, 8_000, 15_000)?;
            Ok(Http(s))
        }
    }

    /// Status and body, at most `limit` bytes of it.
    pub fn get(&self, url: &str, limit: usize) -> Result<(u32, Vec<u8>)> {
        let bad = || Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG);
        let rest = url.strip_prefix("https://").ok_or_else(bad)?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        unsafe {
            let c = handle(WinHttpConnect(self.0.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
            let r = handle(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(format!("/{path}")), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
            WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
            let (mut status, mut size) = (0u32, 4u32);
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&mut status as *mut u32).cast()), &mut size, std::ptr::null_mut())?;
            let (mut out, mut buf) = (Vec::new(), vec![0u8; 32 * 1024]);
            loop {
                let mut n = 0;
                WinHttpReadData(r.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)?;
                if n == 0 { break }
                out.extend_from_slice(&buf[..n as usize]);
                if out.len() > limit { return Err(Error::new(windows::Win32::Foundation::E_FAIL, "answer too large")) }
            }
            Ok((status, out))
        }
    }
}

/// Percent-encodes a query value.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[test]
fn query_values_are_encoded() {
    assert_eq!(enc("Zdob și Zdub & co"), "Zdob%20%C8%99i%20Zdub%20%26%20co");
}
