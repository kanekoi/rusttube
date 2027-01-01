//! The parts of music videos without music, as marked by the people of SponsorBlock. Only the first four digits of a hash of the video's id are
//! asked for; thousands of videos share them, and the right one is picked here.
use crate::http::{Http, enc};
use serde_json::Value;

#[link(name = "bcrypt")]
unsafe extern "system" { fn BCryptHash(kind: isize, key: *const u8, key_len: u32, data: *const u8, len: u32, out: *mut u8, out_len: u32) -> i32; }

fn sha256(data: &[u8]) -> [u8; 32] {
    const SHA256: isize = 0x41; // Windows' ready-made handle for it
    let mut out = [0; 32];
    unsafe { BCryptHash(SHA256, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    out
}

/// From and to, in seconds and in order. None if nothing is marked or the service cannot be reached.
pub fn parts(video: &str) -> Option<Vec<(f32, f32)>> {
    let h = sha256(video.as_bytes());
    let (status, body) = Http::new().ok()?.get(&format!("https://sponsor.ajax.app/api/skipSegments/{:02x}{:02x}?categories={}", h[0], h[1], enc("[\"music_offtopic\"]")), 4 << 20).ok()?;
    if status != 200 { return None }
    read(&serde_json::from_slice(&body).ok()?, video)
}

fn read(v: &Value, video: &str) -> Option<Vec<(f32, f32)>> {
    let own = v.as_array()?.iter().find(|e| e["videoID"] == video)?;
    let mut p: Vec<(f32, f32)> = own["segments"].as_array()?.iter().filter_map(|s| Some((s["segment"][0].as_f64()? as f32, s["segment"][1].as_f64()? as f32))).filter(|p| p.1 - p.0 > 1.0).collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    (!p.is_empty()).then_some(p)
}

#[test]
fn only_the_parts_of_this_video_count() {
    assert_eq!(sha256(b"abc")[..4], [0xba, 0x78, 0x16, 0xbf]);
    let v = serde_json::json!([{"videoID": "other", "segments": [{"segment": [1, 9]}]}, {"videoID": "mine", "segments": [{"segment": [200.5, 230.0]}, {"segment": [0, 12.25]}, {"segment": [50, 50.5]}]}]);
    assert_eq!(read(&v, "mine"), Some(vec![(0.0, 12.25), (200.5, 230.0)]));
    assert_eq!(read(&v, "none"), None);
}
