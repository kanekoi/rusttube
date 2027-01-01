//! Cover pictures: fetched and decoded on worker threads, kept on disk, and turned into the colours the window glows with.
use crate::{gfx::*, http::Http};
use std::{cell::OnceCell, collections::HashMap, fs, path::PathBuf, rc::Rc, sync::{Arc, Condvar, Mutex, mpsc}, time::Instant};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Imaging::*,
        System::Com::*,
        UI::WindowsAndMessaging::PostMessageW,
    },
};

/// Colours taken from a cover: `accent` is light enough to use for controls on a dark window, `deep` tints surfaces.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub accent: C, pub deep: C }

pub const PLAIN: Look = Look { accent: C(0.95, 0.80, 0.66, 1.0), deep: C(0.13, 0.11, 0.14, 1.0) };

pub struct Pic { pub full: Tex, pub look: Look, born: f64, soft: [(Pixels, OnceCell<Option<Tex>>); 2] }

impl Pic {
    /// The light it throws, and the window's background made from it. Few covers ever need them: only those take up room for them.
    pub fn glow(&self, g: &Gfx) -> Option<&Tex> { self.soft(0, g) }
    pub fn wash(&self, g: &Gfx) -> Option<&Tex> { self.soft(1, g) }
    fn soft(&self, i: usize, g: &Gfx) -> Option<&Tex> { let (p, tex) = &self.soft[i]; tex.get_or_init(|| g.tex(p.w, p.h, &p.px).ok()).as_ref() }

    /// 0 to 1 over the first moments after it arrived, so covers fade in instead of popping.
    pub fn fade(&self, ui: &mut crate::ui::Ui) -> f32 {
        let a = ((ui.time - self.born) / 0.28).clamp(0.0, 1.0) as f32;
        if a < 1.0 { ui.moving = true; }
        if ui.calm { 1.0 } else { a * a * (3.0 - 2.0 * a) }
    }
}

struct Pixels { w: u32, h: u32, px: Vec<u8> }
struct Done { key: (String, u32), out: Option<(Pixels, Pixels, Pixels, Look)> }
type Jobs = Arc<(Mutex<Vec<(String, u32)>>, Condvar)>;

enum Slot { Waiting, Ready(Rc<Pic>), Failed(Instant) }

impl Slot {
    /// What it really takes: the graphics card rounds every picture up, small ones most.
    fn bytes(&self) -> usize { if let Slot::Ready(p) = self { (p.full.w * p.full.h * 5.2) as usize + (64 << 10) } else { 0 } }
}

pub struct Pics { map: HashMap<(String, u32), (Slot, f64)>, jobs: Jobs, done: mpsc::Receiver<Done> }

/// The sizes asked for: few enough that the same cover is not fetched again for every slightly different box, and close enough together that none
/// takes much more memory than what is seen of it.
const SIZES: [u32; 10] = [72, 96, 128, 170, 226, 300, 400, 530, 700, 1080];
/// How much is kept on the graphics card: a window full and what was seen just before. On a laptop that is ordinary memory, and it counts as the
/// app's own. What went comes back from the disk.
const ROOM: usize = 12 << 20;

/// Still under the app's first name: it holds the sign-in, and there is nothing to gain from moving that.
pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Afterglow")
}

/// Writes one of the app's small files. A crash or a full disk in the middle leaves the old one as it was.
pub fn keep(name: &str, v: &serde_json::Value) -> bool { write(&data_dir().join(name), v.to_string().as_bytes()) }

fn write(file: &std::path::Path, bytes: &[u8]) -> bool {
    let new = file.with_extension("new");
    if let Some(dir) = file.parent() { let _ = fs::create_dir_all(dir); }
    let done = fs::write(&new, bytes).and_then(|()| fs::rename(&new, file)).is_ok();
    if !done { let _ = fs::remove_file(new); }
    done
}

/// The same picture at about `px` pixels: Google's picture addresses carry the size at the end.
pub fn sized(url: &str, px: u32) -> String {
    if url.contains("googleusercontent.com") || url.contains("ggpht.com") {
        let cut = url.rfind('=').filter(|i| url[i + 1..].starts_with(['w', 's', 'h'])).unwrap_or(url.len());
        // an artist's picture is wide: cut to a square it would lose half a face
        let side = |k: char| url[cut..].split(['=', '-']).find_map(|p| p.strip_prefix(k)?.parse::<u32>().ok());
        if let (Some(w), Some(h)) = (side('w'), side('h')) && h > 0 && w * 2 > h * 3 { return format!("{}=w{}-h{px}-p-l90-rj", &url[..cut], px * w / h) }
        return format!("{}=w{px}-h{px}-l90-rj", &url[..cut]);
    }
    url.to_string()
}

impl Pics {
    pub fn new(hwnd: HWND, wake: u32) -> Pics {
        let jobs: Jobs = Default::default();
        let (tx, done) = mpsc::channel();
        let target = hwnd.0 as isize;
        for _ in 0..3 {
            let (jobs, tx) = (jobs.clone(), tx.clone());
            std::thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let http = Http::new();
                loop {
                    let key = {
                        let mut q = jobs.0.lock().unwrap();
                        loop {
                            match q.pop() { Some(j) => break j, None => q = jobs.1.wait(q).unwrap() } // newest first: what is on screen now
                        }
                    };
                    let out = http.as_ref().ok().and_then(|h| load(h, &sized(&key.0, key.1), key.1));
                    if tx.send(Done { key, out }).is_err() { return }
                    let _ = unsafe { PostMessageW(Some(HWND(target as _)), wake, WPARAM(0), LPARAM(0)) };
                }
            });
        }
        Pics { map: HashMap::new(), jobs, done }
    }

    /// The picture if it is here; asks for it otherwise. `side` is the box in DIPs.
    pub fn get(&mut self, ui: &crate::ui::Ui, url: &str, side: f32) -> Option<Rc<Pic>> {
        if url.is_empty() { return None }
        let want = (side * ui.g.scale) as u32;
        let size = SIZES.into_iter().find(|s| *s * 26 / 25 >= want).unwrap_or(1080);
        let key = (url.to_string(), size);
        // a picture that did not come is asked for again after a while: the connection may have been gone for a moment
        if matches!(self.map.get(&key), Some((Slot::Failed(at), _)) if at.elapsed().as_secs() > 20) { self.map.remove(&key); }
        let slot = self.map.entry(key).or_insert_with_key(|k| {
            self.jobs.0.lock().unwrap().push(k.clone());
            self.jobs.1.notify_one();
            (Slot::Waiting, ui.time)
        });
        slot.1 = ui.time;
        if let Slot::Ready(p) = &slot.0 { return Some(p.clone()) }
        // meanwhile any other size of it is better than nothing
        SIZES.into_iter().rev().find_map(|s| match self.map.get(&(url.to_string(), s)) { Some((Slot::Ready(p), _)) => Some(p.clone()), _ => None })
    }

    /// Takes in what the workers finished. True when something new can be drawn.
    pub fn pump(&mut self, ui: &crate::ui::Ui) -> bool {
        let mut new = false;
        while let Ok(d) = self.done.try_recv() {
            // the same cover in another size only gets sharper: fading it in would look like a blink
            let sharper = SIZES.iter().any(|s| matches!(self.map.get(&(d.key.0.clone(), *s)), Some((Slot::Ready(_), _))));
            let slot = d.out.and_then(|(f, g, w, look)| {
                Some(Slot::Ready(Rc::new(Pic { full: ui.g.tex(f.w, f.h, &f.px).ok()?, look, born: if ui.time < 1.0 || sharper { -1.0 } else { ui.time }, soft: [g, w].map(|p| (p, OnceCell::new())) }))) // at the start they are simply there
            }).unwrap_or_else(|| Slot::Failed(Instant::now()));
            self.map.insert(d.key, (slot, ui.time));
            new = true;
        }
        let mut total: usize = self.map.values().map(|v| v.0.bytes()).sum();
        if total > ROOM {
            let mut old: Vec<_> = self.map.iter().filter(|(_, v)| v.0.bytes() > 0 && v.1 < ui.time - 1.0).map(|(k, v)| (v.1, v.0.bytes(), k.clone())).collect();
            old.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, bytes, key) in old {
                if total <= ROOM * 3 / 4 { break }
                self.map.remove(&key);
                total -= bytes;
            }
        }
        new
    }

    /// After the graphics device was rebuilt: everything has to be uploaded again.
    pub fn forget(&mut self) { self.map.clear(); }
}

fn load(http: &Http, url: &str, size: u32) -> Option<(Pixels, Pixels, Pixels, Look)> {
    let video = url.contains("ytimg.com/");
    let dir = data_dir().join("art");
    let name = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let file = dir.join(format!("{name:016x}"));
    if let Some(p) = fs::read(&file).ok().and_then(|b| decode(&b, size)) { return Some(finish(if video { trim(p) } else { p })) }
    let (status, bytes) = http.get(url, 12 << 20).ok()?;
    if status != 200 { return None }
    let p = decode(&bytes, size)?;
    write(&file, &bytes);
    Some(finish(if video { trim(p) } else { p }))
}

/// Keeps the picture folder under `limit` bytes, oldest files first. Runs once at start, on its own thread.
pub fn tidy(limit: u64) {
    let Ok(dir) = fs::read_dir(data_dir().join("art")) else { return };
    let mut files: Vec<_> = dir.flatten().filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?, m.len(), e.path())) }).collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= limit { break }
        if fs::remove_file(path).is_ok() { total -= len; }
    }
}

/// Any picture Windows can read, scaled so its shorter side is about `side`, as premultiplied BGRA.
fn decode(bytes: &[u8], side: u32) -> Option<Pixels> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let s = wic.CreateStream().ok()?;
        s.InitializeFromMemory(bytes).ok()?;
        let frame = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 12_000 || h > 12_000 { return None }
        let k = (side as f32 / w.min(h) as f32).min(1.0);
        let (tw, th) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (tw * th * 4) as usize];
        conv.CopyPixels(std::ptr::null(), tw * 4, &mut px).ok()?;
        Some(Pixels { w: tw, h: th, px })
    }
}

const N: usize = 24; // covers are boiled down to N x N before any colour work

/// Video thumbnails often carry black bars around the real cover; cuts them off when they are really black all along.
fn trim(p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let dark = |x: usize, y: usize| { let i = (y * w + x) * 4; p.px[i..i + 3].iter().all(|v| *v < 20) };
    let row = |y: usize| (0..w).step_by((w / 48).max(1)).all(|x| dark(x, y));
    let col = |x: usize| (0..h).step_by((h / 48).max(1)).all(|y| dark(x, y));
    let (t, b) = ((0..h * 2 / 5).take_while(|y| row(*y)).count(), (0..h * 2 / 5).take_while(|y| row(h - 1 - y)).count());
    let (l, r) = ((0..w * 2 / 5).take_while(|x| col(*x)).count(), (0..w * 2 / 5).take_while(|x| col(w - 1 - x)).count());
    // the same on both sides, or it is part of the picture
    let (v, s) = (if t.abs_diff(b) <= h / 40 { t.max(b) } else { 0 }, if l.abs_diff(r) <= w / 40 { l.max(r) } else { 0 });
    if v + s == 0 || v >= h * 2 / 5 || s >= w * 2 / 5 { return p } // no bars, or a picture that is dark all over
    let (nw, nh) = (w - 2 * s, h - 2 * v);
    let px = (v..v + nh).flat_map(|y| p.px[(y * w + s) * 4..(y * w + s + nw) * 4].iter().copied()).collect();
    Pixels { w: nw as u32, h: nh as u32, px }
}

fn finish(p: Pixels) -> (Pixels, Pixels, Pixels, Look) {
    let small = shrink(&p);
    let look = look_of(&small);
    (p, glow(&small), wash(&small), look)
}

/// The middle square of the picture as N x N averages, linear order B G R, 0..1.
fn shrink(p: &Pixels) -> Vec<[f32; 3]> {
    let side = p.w.min(p.h) as usize;
    let (ox, oy) = ((p.w as usize - side) / 2, (p.h as usize - side) / 2);
    (0..N * N).map(|i| {
        let span = |k: usize| (k * side / N, ((k + 1) * side / N).max(k * side / N + 1).min(side));
        let ((x0, x1), (y0, y1)) = (span(i % N), span(i / N));
        let (mut sum, mut n) = ([0f32; 3], 0f32);
        for y in (y0..y1).step_by(((y1 - y0) / 6).max(1)) {
            for x in (x0..x1).step_by(((x1 - x0) / 6).max(1)) {
                let at = ((y + oy) * p.w as usize + x + ox) * 4;
                for c in 0..3 { sum[c] += p.px[at + c] as f32 / 255.0; }
                n += 1.0;
            }
        }
        sum.map(|v| v / n.max(1.0))
    }).collect()
}

fn blur(src: &[[f32; 4]], n: usize, radius: usize) -> Vec<[f32; 4]> {
    let pass = |src: &[[f32; 4]], across: bool| -> Vec<[f32; 4]> {
        (0..n * n).map(|i| {
            let (x, y) = (i % n, i / n);
            let mut sum = [0f32; 4];
            for d in 0..=2 * radius {
                let go = |v: usize| (v + d).saturating_sub(radius).min(n - 1);
                let at = if across { y * n + go(x) } else { go(y) * n + x };
                for c in 0..4 { sum[c] += src[at][c]; }
            }
            sum.map(|v| v / (2 * radius + 1) as f32)
        }).collect()
    };
    (0..2).fold(src.to_vec(), |s, _| pass(&pass(&s, true), false))
}

fn pack(src: &[[f32; 4]], n: usize) -> Pixels {
    Pixels { w: n as u32, h: n as u32, px: src.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect() }
}

/// The light a cover throws on what lies behind it: its own colours, soft, fading to nothing at the rim.
fn glow(small: &[[f32; 3]]) -> Pixels {
    const M: usize = 10;
    const S: usize = N + 2 * M;
    let mut a = vec![[0f32; 4]; S * S];
    for y in 0..N {
        for x in 0..N {
            let lab = to_lab(small[y * N + x]);
            let c = from_lab([lab[0].max(0.34), lab[1] * 1.25, lab[2] * 1.25]); // dark covers still glow a little
            a[(y + M) * S + x + M] = [c[0], c[1], c[2], 1.0];
        }
    }
    pack(&blur(&a, S, 4), S)
}

/// The window's background: the cover as pure soft colour, kept dark enough for white text to stay readable on it.
fn wash(small: &[[f32; 3]]) -> Pixels {
    let a: Vec<[f32; 4]> = small.iter().map(|p| {
        let l = to_lab(*p);
        let light = 0.16 + 0.34 * l[0].clamp(0.0, 1.0); // even a white cover ends at a calm mid tone
        let c = from_lab([light, l[1] * 1.5, l[2] * 1.5]);
        [c[0], c[1], c[2], 1.0]
    }).collect();
    pack(&blur(&a, N, 3), N)
}

/// The strongest colour of the cover, not the most common one: usually what people remember of it.
fn look_of(small: &[[f32; 3]]) -> Look {
    let mut bins = [[0f32; 4]; 18];
    for p in small {
        let [l, a, b] = to_lab(*p);
        let chroma = (a * a + b * b).sqrt();
        let weight = chroma.powf(1.6) * (1.0 - ((l - 0.62) / 0.62).powi(2)).max(0.05);
        let bin = ((b.atan2(a) / std::f32::consts::TAU + 1.0).fract() * 18.0) as usize % 18;
        for (s, v) in bins[bin].iter_mut().zip([a * weight, b * weight, l * weight, weight]) { *s += v; }
    }
    // neighbours count half, so a colour on the border of two bins is not split in two
    let score = |i: usize| bins[i][3] + 0.5 * (bins[(i + 1) % 18][3] + bins[(i + 17) % 18][3]);
    let best = (0..18).max_by(|x, y| score(*x).total_cmp(&score(*y))).unwrap_or(0);
    let w = bins[best][3];
    if w < 0.02 { return Look { accent: C(0.93, 0.92, 0.90, 1.0), deep: C(0.12, 0.12, 0.13, 1.0) } } // a grey cover
    let (a, b) = (bins[best][0] / w, bins[best][1] / w);
    let chroma = (a * a + b * b).sqrt().max(1e-4);
    let rgb = |l: f32, c: f32| { let k = c / chroma; let p = from_lab([l, a * k, b * k]); C(p[2], p[1], p[0], 1.0) };
    Look { accent: rgb(0.82, chroma.clamp(0.06, 0.135)), deep: rgb(0.25, chroma.clamp(0.02, 0.06)) }
}

fn to_lab(bgr: [f32; 3]) -> [f32; 3] {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let (b, g, r) = (lin(bgr[0]), lin(bgr[1]), lin(bgr[2]));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

fn from_lab(p: [f32; 3]) -> [f32; 3] {
    let l = (p[0] + 0.396_337_78 * p[1] + 0.215_803_76 * p[2]).powi(3);
    let m = (p[0] - 0.105_561_346 * p[1] - 0.063_854_17 * p[2]).powi(3);
    let s = (p[0] - 0.089_484_18 * p[1] - 1.291_485_5 * p[2]).powi(3);
    let out = |v: f32| { let v = v.clamp(0.0, 1.0); if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } };
    [out(-0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s), out(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s), out(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(c: C) -> f32 {
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
    }

    #[test]
    fn colours_survive_the_round_trip() {
        for c in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.2, 0.5, 0.9], [0.9, 0.1, 0.3]] {
            let d = from_lab(to_lab(c));
            assert!(c.iter().zip(d).all(|(a, b)| (a - b).abs() < 0.004), "{c:?} {d:?}");
        }
    }

    #[test]
    fn white_text_stays_readable_on_any_cover() {
        for c in [[1.0, 1.0, 1.0], [0.0, 1.0, 1.0], [0.2, 1.0, 0.2], [1.0, 1.0, 0.0], [0.0, 0.0, 0.0]] {
            let p = wash(&vec![c; N * N]);
            let c = C(p.px[2] as f32 / 255.0, p.px[1] as f32 / 255.0, p.px[0] as f32 / 255.0, 1.0);
            assert!(1.05 / (luma(c) + 0.05) >= 4.5, "{c:?}: {}", 1.05 / (luma(c) + 0.05));
        }
    }

    #[test]
    fn accents_are_light_enough_for_dark_icons() {
        for c in [[0.9, 0.1, 0.1], [0.1, 0.1, 0.8], [0.05, 0.05, 0.05], [0.5, 0.5, 0.5]] {
            let a = look_of(&vec![c; N * N]).accent;
            assert!((luma(a) + 0.05) / 0.055 >= 7.0, "{a:?}");
        }
    }

    #[test]
    fn google_pictures_are_asked_for_in_the_needed_size() {
        assert_eq!(sized("https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", 340), "https://lh3.googleusercontent.com/abc=w340-h340-l90-rj");
        assert_eq!(sized("https://i.ytimg.com/vi/x/hqdefault.jpg", 340), "https://i.ytimg.com/vi/x/hqdefault.jpg");
    }
}

#[cfg(test)]
mod trim_tests {
    use super::*;

    fn picture(w: usize, h: usize, bar_x: usize, bar_y: usize) -> Pixels {
        let px = (0..w * h).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            if x < bar_x || x >= w - bar_x || y < bar_y || y >= h - bar_y { [0, 0, 0, 255] } else { [200, 90, 40, 255] }
        }).collect();
        Pixels { w: w as u32, h: h as u32, px }
    }

    #[test]
    fn black_bars_go_and_dark_covers_stay() {
        let p = trim(picture(480, 360, 0, 45));
        assert_eq!((p.w, p.h, p.px.len()), (480, 270, 480 * 270 * 4));
        let p = trim(picture(300, 300, 20, 20));
        assert_eq!((p.w, p.h), (260, 260));
        let p = trim(picture(200, 200, 0, 0));
        assert_eq!((p.w, p.h), (200, 200));
        let p = trim(picture(200, 200, 100, 100)); // all black: nothing sensible to keep, so it is left alone
        assert_eq!((p.w, p.h), (200, 200));
    }
}
