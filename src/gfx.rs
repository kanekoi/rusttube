//! Drawing: one Direct2D context on a flip-model swap chain, with cached text, icons and masks. All sizes are in DIPs.
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *}, Direct3D::*, Direct3D11::*, DirectWrite::*,
            Dxgi::{Common::*, *}, Imaging::*,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::HiDpi::GetDpiForWindow,
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

const FONT: &[u8] = include_bytes!("../assets/Onest.ttf");

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
    pub fn r(self) -> f32 { self.x + self.w }
    pub fn b(self) -> f32 { self.y + self.h }
    pub fn cx(self) -> f32 { self.x + self.w / 2.0 }
    pub fn cy(self) -> f32 { self.y + self.h / 2.0 }
    pub fn pad(self, d: f32) -> R { R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
    pub fn pad2(self, dx: f32, dy: f32) -> R { R::new(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy) }
    pub fn off(self, dx: f32, dy: f32) -> R { R::new(self.x + dx, self.y + dy, self.w, self.h) }
    pub fn has(self, p: (f32, f32)) -> bool { p.0 >= self.x && p.0 < self.r() && p.1 >= self.y && p.1 < self.b() }
    pub fn and(self, o: R) -> R {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        R::new(x, y, (self.r().min(o.r()) - x).max(0.0), (self.b().min(o.b()) - y).max(0.0))
    }
    pub fn mix(self, o: R, t: f32) -> R { R::new(mix(self.x, o.x, t), mix(self.y, o.y, t), mix(self.w, o.w, t), mix(self.h, o.h, t)) }
    /// Scaled about its centre.
    pub fn zoom(self, k: f32) -> R { R::new(self.cx() - self.w * k / 2.0, self.cy() - self.h * k / 2.0, self.w * k, self.h * k) }
    /// A square of side `s` centred in it.
    pub fn mid(self, s: f32) -> R { R::new(self.cx() - s / 2.0, self.cy() - s / 2.0, s, s) }
    fn d2d(self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.r(), bottom: self.b() } }
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C(pub f32, pub f32, pub f32, pub f32);

/// What is written and drawn on the window's own ground: white, or what the theme that is on writes with.
pub const WHITE: C = C(1.0, 1.0, 1.0, 1.0);
/// What is written on the accent colour: nearly black, or white if that colour is dark.
pub const COAL: C = C(0.0501, 0.04, 0.06, 1.0);
/// White in every theme: on pictures and on dark things.
pub const SNOW: C = C(1.0, 1.0, 0.999, 1.0);
pub const BLACK: C = C(0.0, 0.0, 0.0, 1.0);

thread_local!(static ROLES: std::cell::Cell<(C, C)> = const { std::cell::Cell::new((WHITE, COAL)) });
/// What `WHITE` and `COAL` stand for from now on.
pub fn wear(ink: C, on_accent: C) { ROLES.set((ink, on_accent)); }

impl C {
    /// The same colour at `a` times its opacity.
    pub fn a(self, a: f32) -> C { C(self.0, self.1, self.2, self.3 * a) }
    fn real(self) -> C {
        let is = |c: C| (self.0, self.1, self.2) == (c.0, c.1, c.2);
        let (ink, on) = ROLES.get();
        let c = if is(WHITE) { ink } else if is(COAL) { on } else { return self };
        C(c.0, c.1, c.2, self.3)
    }
    /// How bright it looks, 0 to 1.
    pub fn shine(self) -> f32 {
        let ch = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * ch(self.0) + 0.7152 * ch(self.1) + 0.0722 * ch(self.2)
    }
    /// What can be read on it.
    pub fn on_it(self) -> C { if self.shine() > 0.25 { C(0.05, 0.04, 0.06, 1.0) } else { SNOW } }
    pub fn mix(self, o: C, t: f32) -> C { let (s, o) = (self.real(), o.real()); s.blend(o, t) }
    fn blend(self, o: C, t: f32) -> C { C(mix(self.0, o.0, t), mix(self.1, o.1, t), mix(self.2, o.2, t), mix(self.3, o.3, t)) }
    fn d2d(self) -> D2D1_COLOR_F { D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 } }
    pub fn key(self) -> u32 { [self.0, self.1, self.2, self.3].iter().fold(0, |k, v| k << 8 | (v.clamp(0.0, 1.0) * 255.0) as u32) }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align { Left, Center, Right }

/// A text style: size, weight, tracking in thousandths of the size, line height as a multiple of it, most lines, alignment.
#[derive(Clone, Copy)]
pub struct T { pub size: f32, pub wt: u16, pub track: f32, pub lh: f32, pub lines: u8, pub align: Align }

pub const fn t(size: f32, wt: u16) -> T {
    // large type is set tighter, small type a touch looser
    let track = if size >= 30.0 { -26.0 } else if size >= 20.0 { -16.0 } else if size >= 15.0 { -6.0 } else { 2.0 };
    T { size, wt, track, lh: if size >= 24.0 { 1.12 } else { 1.32 }, lines: 1, align: Align::Left }
}
impl T {
    pub const fn center(mut self) -> T { self.align = Align::Center; self }
    pub const fn right(mut self) -> T { self.align = Align::Right; self }
    pub const fn lines(mut self, n: u8) -> T { self.lines = n; self }
}

/// A picture on the graphics card with its own brush, so it can be drawn with round corners without a layer.
pub struct Tex { pub w: f32, pub h: f32, bmp: ID2D1Bitmap1, brush: ID2D1BitmapBrush1 }

struct Laid { layout: IDWriteTextLayout, w: f32, h: f32, seen: u64 }

/// Everything that dies with the graphics device.
struct Dev {
    d3d: ID3D11Device,
    dc: ID2D1DeviceContext,
    /// None only while the device is being made anew.
    swap: Option<IDXGISwapChain1>,
    brush: ID2D1SolidColorBrush,
    noise: ID2D1BitmapBrush1,
    mask: ID2D1Bitmap1,
    stops: HashMap<(u32, u32), ID2D1GradientStopCollection>,
    target: Option<ID2D1Bitmap1>,
    /// The soft background, put together very small.
    soft: Option<ID2D1Bitmap1>,
}

pub struct Gfx {
    hwnd: HWND,
    factory: ID2D1Factory1,
    dw: IDWriteFactory5,
    fonts: IDWriteFontCollection1,
    dev: Dev,
    formats: HashMap<(u32, u16), IDWriteTextFormat>,
    layouts: HashMap<u64, Laid>,
    icons: HashMap<usize, ID2D1PathGeometry1>,
    pub scale: f32,
    /// The listener's own choice on top of the screen's scale.
    pub zoom: f32,
    pub w: f32,
    pub h: f32,
    frame: u64,
    clips: u32,
}

const MASK: usize = 96; // the soft square that every shadow is cut from
const MASK_IN: f32 = 24.0; // where the solid shape starts
const MASK_SIGMA: f32 = 9.0;

fn bitmap(dc: &ID2D1DeviceContext, w: u32, h: u32, px: &[u8]) -> Result<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0, dpiY: 96.0, ..Default::default()
    };
    debug_assert!(px.len() >= (w * h * 4) as usize);
    unsafe { dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr().cast()), w * 4, &props) }
}

fn bitmap_brush(dc: &ID2D1DeviceContext, b: &ID2D1Bitmap1, extend: D2D1_EXTEND_MODE) -> Result<ID2D1BitmapBrush1> {
    let p = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: extend, extendModeY: extend, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
    unsafe { dc.CreateBitmapBrush(b, Some(&p), None) }
}

impl Dev {
    fn new(factory: &ID2D1Factory1, hwnd: HWND) -> Result<Dev> {
        unsafe {
            let make = |kind| {
                let mut d = None;
                D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, None)
                    .map(|_| d.unwrap())
            };
            let d3d: ID3D11Device = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
            let dxgi: IDXGIDevice1 = d3d.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let dc = factory.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dx: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let swap = dx.CreateSwapChainForHwnd(&d3d, hwnd, &desc, None, None)?;
            dx.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            let brush = dc.CreateSolidColorBrush(&WHITE.d2d(), None)?;

            // faint grain: without it a smooth dark gradient shows bands on an 8-bit screen
            let mut seed = 1u32;
            let grain: Vec<u8> = (0..128 * 128).flat_map(|_| {
                seed = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
                let w = ((seed >> ((seed >> 28) + 4)) ^ seed).wrapping_mul(277_803_737);
                let r = (w >> 22) ^ w;
                let a = (r >> 24) as u8 % 6;
                if r & 1 == 0 { [a, a, a, a] } else { [0, 0, 0, a] }
            }).collect();
            let noise = bitmap_brush(&dc, &bitmap(&dc, 128, 128, &grain)?, D2D1_EXTEND_MODE_WRAP)?;

            let erf = |x: f32| x.signum() * (1.0 - 1.0 / (1.0 + 0.278393 * x.abs() + 0.230389 * x * x + 0.000972 * x.abs().powi(3) + 0.078108 * x.powi(4)).powi(4));
            let edge = |p: f32| {
                let k = MASK_SIGMA * std::f32::consts::SQRT_2;
                (erf((p - MASK_IN) / k) - erf((p - (MASK as f32 - MASK_IN)) / k)) / 2.0
            };
            let soft: Vec<u8> = (0..MASK * MASK).flat_map(|i| {
                let v = (edge((i % MASK) as f32 + 0.5) * edge((i / MASK) as f32 + 0.5) * 255.0) as u8;
                [v; 4]
            }).collect();
            let mask = bitmap(&dc, MASK as u32, MASK as u32, &soft)?;
            Ok(Dev { d3d, dc, swap: Some(swap), brush, noise, mask, stops: HashMap::new(), target: None, soft: None })
        }
    }
}

impl Gfx {
    pub fn new(hwnd: HWND) -> Result<Gfx> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = dw.CreateInMemoryFontFileLoader()?;
            dw.RegisterFontFileLoader(&loader)?;
            let file = loader.CreateInMemoryFontFileReference(&dw, FONT.as_ptr().cast(), FONT.len() as u32, None)?;
            let set: IDWriteFontSetBuilder1 = dw.CreateFontSetBuilder()?;
            set.AddFontFile(&file)?;
            let fonts = dw.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
            let dev = Dev::new(&factory, hwnd)?;
            let mut g = Gfx {
                hwnd, factory, dw, fonts, dev, formats: HashMap::new(), layouts: HashMap::new(), icons: HashMap::new(),
                scale: 1.0, zoom: 1.0, w: 0.0, h: 0.0, frame: 0, clips: 0,
            };
            g.resize()?;
            Ok(g)
        }
    }

    /// Fits the buffers to the window. Call after WM_SIZE and WM_DPICHANGED.
    pub fn resize(&mut self) -> Result<()> {
        unsafe {
            let mut rc = RECT::default();
            windows::Win32::UI::WindowsAndMessaging::GetClientRect(self.hwnd, &mut rc)?;
            let (pw, ph) = (rc.right.max(1) as u32, rc.bottom.max(1) as u32);
            self.scale = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0 * self.zoom;
            (self.w, self.h) = (pw as f32 / self.scale, ph as f32 / self.scale);
            self.dev.dc.SetTarget(None);
            (self.dev.target, self.dev.soft) = (None, None);
            let Some(swap) = &self.dev.swap else { return Ok(()) };
            swap.ResizeBuffers(0, pw, ph, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            let surface: IDXGISurface = swap.GetBuffer(0)?;
            let dpi = 96.0 * self.scale;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: dpi, dpiY: dpi, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default()
            };
            let bmp = self.dev.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.dev.dc.SetTarget(&bmp);
            self.dev.dc.SetDpi(dpi, dpi);
            self.dev.target = Some(bmp);
            Ok(())
        }
    }

    pub fn begin(&mut self) {
        self.frame += 1;
        unsafe { self.dev.dc.BeginDraw() }
    }

    /// Shows the frame. Err: the graphics device was lost and rebuilt, so every `Tex` has to be made again.
    pub fn end(&mut self, shot: Option<&str>, wait: bool) -> Result<()> {
        unsafe {
            debug_assert_eq!(self.clips, 0, "unbalanced clip");
            let mut done = self.dev.dc.EndDraw(None, None);
            if let (Some(path), Ok(())) = (shot, &done) { let _ = self.save(path); }
            if done.is_ok() { done = self.dev.swap.as_ref().map_or(Err(E_POINTER.into()), |s| s.Present(wait as u32, DXGI_PRESENT(0)).ok()); }
            if self.frame % 120 == 0 {
                let old = self.frame - 120;
                self.layouts.retain(|_, l| l.seen > old);
            }
            if done.is_err() { self.let_go(); }
            done
        }
    }

    /// True when there is something to draw on. After the graphics driver was reset this makes everything anew; call it again a
    /// moment later if that fails.
    pub fn ready(&mut self) -> bool { self.dev.swap.is_some() || self.rebuild().is_ok() }

    /// The device is lost. Windows allows one swap chain of this kind per window, so the old one has to be gone completely, and not only
    /// unused, before there can be a new one.
    fn let_go(&mut self) {
        unsafe {
            self.dev.dc.SetTarget(None);
            (self.dev.target, self.dev.soft, self.dev.swap) = (None, None, None);
            if let Ok(c) = self.dev.d3d.GetImmediateContext() { c.ClearState(); c.Flush(); }
        }
    }

    fn rebuild(&mut self) -> Result<()> {
        self.dev = Dev::new(&self.factory, self.hwnd)?;
        self.resize().inspect_err(|_| self.dev.swap = None)
    }

    /// Writes the current frame as a PNG (developer pictures and tests).
    fn save(&self, path: &str) -> Result<()> {
        unsafe {
            let Some(target) = &self.dev.target else { return Ok(()) };
            let size = target.GetPixelSize();
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: target.GetPixelFormat(), dpiX: 96.0, dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default()
            };
            let copy = self.dev.dc.CreateBitmap(size, None, 0, &props)?;
            copy.CopyFromBitmap(None, target, None)?;
            let map = copy.Map(D2D1_MAP_OPTIONS_READ)?;
            let bytes = std::slice::from_raw_parts(map.bits, (map.pitch * size.height) as usize);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            frame.SetSize(size.width, size.height)?;
            let mut fmt = GUID_WICPixelFormat32bppBGR;
            frame.SetPixelFormat(&mut fmt)?;
            let src = wic.CreateBitmapFromMemory(size.width, size.height, &GUID_WICPixelFormat32bppBGR, map.pitch, bytes)?;
            frame.WriteSource(&src, std::ptr::null())?;
            frame.Commit()?;
            enc.Commit()?;
            copy.Unmap()
        }
    }

    // ---------- shapes ----------

    fn ink(&self, c: C) -> &ID2D1SolidColorBrush {
        unsafe { self.dev.brush.SetColor(&c.real().d2d()) };
        &self.dev.brush
    }

    pub fn fill(&self, r: R, rad: f32, c: C) {
        if c.3 <= 0.002 || r.w <= 0.0 || r.h <= 0.0 { return }
        unsafe {
            if rad <= 0.0 { self.dev.dc.FillRectangle(&r.d2d(), self.ink(c)) } else { self.dev.dc.FillRoundedRectangle(&rr(r, rad), self.ink(c)) }
        }
    }

    pub fn stroke(&self, r: R, rad: f32, c: C, w: f32) {
        if c.3 <= 0.002 { return }
        unsafe { self.dev.dc.DrawRoundedRectangle(&rr(r.pad(w / 2.0), rad), self.ink(c), w, None) }
    }

    fn ramp(&mut self, a: C, b: C, from: (f32, f32), to: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        let (a, b) = (a.real(), b.real());
        let dc = &self.dev.dc;
        if self.dev.stops.len() > 400 { self.dev.stops.clear(); }
        let stops = match self.dev.stops.entry((a.key(), b.key())) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let s = [D2D1_GRADIENT_STOP { position: 0.0, color: a.d2d() }, D2D1_GRADIENT_STOP { position: 1.0, color: b.d2d() }];
                e.insert(unsafe { dc.CreateGradientStopCollection(&s, D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED) }.ok()?.into())
            }
        };
        let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: from.0, Y: from.1 }, endPoint: Vector2 { X: to.0, Y: to.1 } };
        unsafe { dc.CreateLinearGradientBrush(&p, None, &*stops) }.ok()
    }

    /// A fill that runs from `a` at the top (or left) to `b`.
    pub fn grad(&mut self, r: R, rad: f32, a: C, b: C, across: bool) {
        let to = if across { (r.r(), r.y) } else { (r.x, r.b()) };
        if let Some(br) = self.ramp(a, b, (r.x, r.y), to) { unsafe { self.dev.dc.FillRoundedRectangle(&rr(r, rad), &br) } }
    }

    /// A sheet of glass: a light fill with an edge that catches light at the top.
    pub fn glass(&mut self, r: R, rad: f32, strength: f32) {
        self.fill(r, rad, WHITE.a(0.055 * strength));
        if let Some(br) = self.ramp(WHITE.a(0.20 * strength), WHITE.a(0.04 * strength), (r.x, r.y), (r.x, r.b())) {
            unsafe { self.dev.dc.DrawRoundedRectangle(&rr(r.pad(0.5), rad), &br, 1.0, None) }
        }
    }

    /// A soft shadow (or, with a bright colour, a glow) of a rounded box.
    pub fn shadow(&self, r: R, blur: f32, c: C) {
        // on a light ground a shadow as dark as on a dark one would be a smudge
        let c = if (c.0, c.1, c.2) == (0.0, 0.0, 0.0) && WHITE.real().shine() < 0.5 { c.a(0.32) } else { c };
        if c.3 <= 0.002 { return }
        let k = (blur / MASK_SIGMA / 2.0).min((r.w.min(r.h) / (MASK as f32 - 2.0 * MASK_IN)).max(0.05));
        let (m, half) = (MASK_IN * k, MASK as f32 / 2.0);
        let o = R::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m);
        let q = (half * k).min(o.w / 2.0).min(o.h / 2.0);
        let (xs, ys) = ([o.x, o.x + q, o.r() - q, o.r()], [o.y, o.y + q, o.b() - q, o.b()]);
        let s = [0.0, half - 0.5, half + 0.5, MASK as f32];
        unsafe {
            let dc = &self.dev.dc;
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            let br = self.ink(c);
            for j in 0..3 {
                for i in 0..3 {
                    let d = D2D_RECT_F { left: xs[i], top: ys[j], right: xs[i + 1], bottom: ys[j + 1] };
                    let f = D2D_RECT_F { left: s[i], top: s[j], right: s[i + 1], bottom: s[j + 1] };
                    if d.right > d.left && d.bottom > d.top { dc.FillOpacityMask(&self.dev.mask, br, Some(&d), Some(&f)); }
                }
            }
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn grain(&self, r: R) {
        unsafe { self.dev.dc.FillRectangle(&r.d2d(), &self.dev.noise) }
    }

    pub fn clip(&mut self, r: R) {
        self.clips += 1;
        unsafe { self.dev.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
    }
    pub fn unclip(&mut self) {
        self.clips -= 1;
        unsafe { self.dev.dc.PopAxisAlignedClip() }
    }

    // ---------- pictures ----------

    /// Premultiplied BGRA pixels, onto the graphics card.
    pub fn tex(&self, w: u32, h: u32, px: &[u8]) -> Result<Tex> {
        let bmp = bitmap(&self.dev.dc, w, h, px)?;
        let brush = bitmap_brush(&self.dev.dc, &bmp, D2D1_EXTEND_MODE_CLAMP)?;
        Ok(Tex { w: w as f32, h: h as f32, bmp, brush })
    }

    /// The picture filling `r`, cropped to its shape, with round corners.
    pub fn image(&self, x: &Tex, r: R, rad: f32, alpha: f32) { self.image_at(x, r, rad, alpha, 0.5) }

    /// The same, showing the part `focus` of the way down when the picture is taller than the box (faces are near the top).
    pub fn image_at(&self, x: &Tex, r: R, rad: f32, alpha: f32, focus: f32) {
        if alpha <= 0.002 || r.w <= 0.0 { return }
        let k = (r.w / x.w).max(r.h / x.h);
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: r.cx() - x.w * k / 2.0, M32: r.y + (r.h - x.h * k) * focus };
        unsafe {
            x.brush.SetTransform(&m);
            x.brush.SetOpacity(alpha);
            self.dev.dc.FillRoundedRectangle(&rr(r, rad), &x.brush);
        }
    }

    /// A tiny picture stretched far beyond its size: the cheap way to a very soft blur.
    pub fn wash(&self, x: &Tex, r: R, alpha: f32) { self.stretch(x, r, alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC) }

    /// The light around a cover. Many of them are drawn in every frame while a page scrolls, and nobody sees a finer filter in them.
    pub fn glow(&self, x: &Tex, r: R, alpha: f32) { self.stretch(x, r, alpha, D2D1_INTERPOLATION_MODE_LINEAR) }

    fn stretch(&self, x: &Tex, r: R, alpha: f32, how: D2D1_INTERPOLATION_MODE) {
        if alpha > 0.002 { unsafe { self.dev.dc.DrawBitmap(&x.bmp, Some(&r.d2d()), alpha, how, None, None) } }
    }

    /// The same, turned by `deg` about the middle of `r`.
    pub fn wash_turned(&self, x: &Tex, r: R, deg: f32, alpha: f32) {
        unsafe { self.dev.dc.SetTransform(&Matrix3x2::rotation_around(deg, Vector2 { X: r.cx(), Y: r.cy() })) };
        self.wash(x, r, alpha);
        unsafe { self.dev.dc.SetTransform(&Matrix3x2::identity()) };
    }

    /// Something as large as the window and very soft is put together at an eighth of its size, and only when it changes: drawn in full, its
    /// layers kept the graphics card half busy. Not inside a clip. Sixteen bits a colour, because stretching would show the steps of eight.
    pub fn make_soft(&mut self, draw: impl FnOnce(&mut Gfx)) -> Result<()> {
        unsafe {
            let px = |v: f32| ((v * self.scale / 8.0).ceil() as u32).max(2);
            let (w, h) = (px(self.w), px(self.h));
            if self.dev.soft.is_none() {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_R16G16B16A16_FLOAT, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default()
                };
                self.dev.soft = Some(self.dev.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props)?);
            }
            if let Some(b) = &self.dev.soft { self.dev.dc.SetTarget(b); }
            self.dev.dc.SetDpi(96.0 * w as f32 / self.w, 96.0 * h as f32 / self.h);
            draw(self);
            if let Some(b) = &self.dev.target { self.dev.dc.SetTarget(b); }
            self.dev.dc.SetDpi(96.0 * self.scale, 96.0 * self.scale);
            Ok(())
        }
    }

    pub fn has_soft(&self) -> bool { self.dev.soft.is_some() }

    /// What `make_soft` made, over the whole window and whatever is there already.
    pub fn soft(&self, alpha: f32) {
        if let Some(b) = &self.dev.soft { unsafe { self.dev.dc.DrawBitmap(b, Some(&R::new(0.0, 0.0, self.w, self.h).d2d()), alpha, D2D1_INTERPOLATION_MODE_LINEAR, None, None) } }
    }

    // ---------- text ----------

    fn lay(&mut self, s: &str, width: f32, st: T) -> Option<u64> {
        let mut h = DefaultHasher::new();
        (s, st.size.to_bits(), st.wt, st.track.to_bits(), st.lh.to_bits(), st.lines, st.align, (width * 2.0) as i32).hash(&mut h);
        let key = h.finish();
        if let Some(l) = self.layouts.get_mut(&key) {
            l.seen = self.frame;
            return Some(key);
        }
        unsafe {
            let fk = (st.size.to_bits(), st.wt);
            if !self.formats.contains_key(&fk) {
                let f = self.dw.CreateTextFormat(w!("Onest"), &self.fonts, DWRITE_FONT_WEIGHT(st.wt as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, st.size, w!("")).ok()?;
                self.formats.insert(fk, f);
            }
            let f = &self.formats[&fk];
            let text: Vec<u16> = s.encode_utf16().collect();
            let lh = st.size * st.lh;
            let layout = self.dw.CreateTextLayout(&text, f, width.max(0.0), lh * st.lines as f32 + 0.5).ok()?;
            let one: IDWriteTextLayout1 = layout.cast().ok()?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: text.len() as u32 };
            let _ = one.SetCharacterSpacing(0.0, st.size * st.track / 1000.0, 0.0, all);
            let _ = layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, lh, lh * 0.5 + st.size * 0.355);
            let _ = layout.SetWordWrapping(if st.lines > 1 { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            let _ = layout.SetTextAlignment(match st.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            if let Ok(dots) = self.dw.CreateEllipsisTrimmingSign(f) {
                let _ = layout.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots);
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).ok()?;
            self.layouts.insert(key, Laid { layout, w: m.widthIncludingTrailingWhitespace.min(width), h: m.height.min(lh * st.lines as f32), seen: self.frame });
        }
        Some(key)
    }

    /// Width and height the text takes inside `width`.
    pub fn measure(&mut self, s: &str, width: f32, st: T) -> (f32, f32) {
        self.lay(s, width, st).map_or((0.0, 0.0), |k| (self.layouts[&k].w, self.layouts[&k].h))
    }

    /// One line is centred in the height of `r`; several start at its top. Returns the height used.
    pub fn text(&mut self, s: &str, r: R, st: T, c: C) -> f32 {
        if s.is_empty() || r.w <= 1.0 { return 0.0 }
        let Some(k) = self.lay(s, r.w, st) else { return 0.0 };
        let l = &self.layouts[&k];
        let y = if st.lines == 1 { r.y + (r.h - l.h) / 2.0 } else { r.y };
        if c.3 > 0.002 {
            unsafe { self.dev.dc.DrawTextLayout(Vector2 { X: r.x, Y: y }, &l.layout, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
        }
        l.h
    }

    /// Text scaled about its left middle, for lyrics that grow without being laid out again.
    pub fn text_scaled(&mut self, s: &str, r: R, st: T, c: C, k: f32) {
        let at = Vector2 { X: r.x, Y: r.cy() };
        unsafe { self.dev.dc.SetTransform(&Matrix3x2::scale_around(k, k, at)) };
        self.text(s, r, st, c);
        unsafe { self.dev.dc.SetTransform(&Matrix3x2::identity()) };
    }

    /// x of the caret before UTF-16 position `pos` of a single line.
    pub fn caret_x(&mut self, s: &str, width: f32, st: T, pos: u32) -> f32 {
        let Some(k) = self.lay(s, width, st) else { return 0.0 };
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        unsafe { let _ = self.layouts[&k].layout.HitTestTextPosition(pos, false, &mut x, &mut y, &mut m); }
        x
    }

    /// The UTF-16 position nearest to `x` in a single line.
    pub fn caret_at(&mut self, s: &str, width: f32, st: T, x: f32) -> u32 {
        let Some(k) = self.lay(s, width, st) else { return 0 };
        let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe { let _ = self.layouts[&k].layout.HitTestPoint(x, 4.0, &mut trail, &mut inside, &mut m); }
        m.textPosition + if trail.as_bool() { m.length } else { 0 }
    }

    // ---------- icons ----------

    /// An icon from `icons.rs`, centred in `r` at `size`.
    pub fn icon(&mut self, path: &'static str, r: R, size: f32, c: C) {
        if c.3 <= 0.002 { return }
        let key = path.as_ptr() as usize;
        if !self.icons.contains_key(&key) {
            let Ok(g) = self.geometry(path) else { return };
            self.icons.insert(key, g);
        }
        let k = size / 256.0;
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: r.cx() - size / 2.0, M32: r.cy() - size / 2.0 };
        unsafe {
            self.dev.dc.SetTransform(&m);
            self.dev.dc.FillGeometry(&self.icons[&key], self.ink(c), None);
            self.dev.dc.SetTransform(&Matrix3x2::identity());
        }
    }

    /// SVG path data to a Direct2D shape.
    fn geometry(&self, d: &str) -> Result<ID2D1PathGeometry1> {
        unsafe {
            let geo = self.factory.CreatePathGeometry()?;
            let sink = geo.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
            let mut open = false;
            for (cmd, a) in path_segments(d) {
                match cmd {
                    b'M' => {
                        if open { sink.EndFigure(D2D1_FIGURE_END_OPEN); }
                        sink.BeginFigure(v(a[0], a[1]), D2D1_FIGURE_BEGIN_FILLED);
                        open = true;
                    }
                    b'L' => sink.AddLine(v(a[0], a[1])),
                    b'C' => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(a[0], a[1]), point2: v(a[2], a[3]), point3: v(a[4], a[5]) }),
                    b'A' => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: v(a[5], a[6]),
                        size: D2D_SIZE_F { width: a[0], height: a[1] },
                        rotationAngle: a[2],
                        sweepDirection: if a[4] != 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if a[3] != 0.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    }),
                    _ => if std::mem::take(&mut open) { sink.EndFigure(D2D1_FIGURE_END_CLOSED); },
                }
            }
            if open { sink.EndFigure(D2D1_FIGURE_END_OPEN); }
            sink.Close()?;
            Ok(geo)
        }
    }
}

fn rr(r: R, rad: f32) -> D2D1_ROUNDED_RECT {
    let k = rad.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: k, radiusY: k }
}

/// Path data as absolute M, L, C, A and Z steps. Covers what the bundled icons use: M L H V C S A Z in both cases.
fn path_segments(d: &str) -> Vec<(u8, [f32; 7])> {
    let b = d.as_bytes();
    let (mut i, mut out) = (0, Vec::new());
    let (mut x, mut y, mut sx, mut sy, mut cx, mut cy) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut cmd = b'Z';
    let skip = |i: &mut usize| while *i < b.len() && matches!(b[*i], b' ' | b',' | b'\n' | b'\t') { *i += 1 };
    let num = |i: &mut usize| -> f32 {
        skip(i);
        let s = *i;
        if *i < b.len() && matches!(b[*i], b'-' | b'+') { *i += 1; }
        let mut dot = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !dot) || matches!(b[*i], b'e' | b'E')) {
            dot |= b[*i] == b'.';
            let exp = matches!(b[*i], b'e' | b'E');
            *i += 1;
            if exp && *i < b.len() && matches!(b[*i], b'-' | b'+') { *i += 1; }
        }
        d[s..*i].parse().unwrap_or(0.0)
    };
    // arc flags may be written without separators: "a8,8,0,01-8,8"
    let flag = |i: &mut usize| -> f32 {
        skip(i);
        let v = if b.get(*i) == Some(&b'1') { 1.0 } else { 0.0 };
        *i += 1;
        v
    };
    loop {
        skip(&mut i);
        if i >= b.len() { return out }
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
        } else if cmd == b'M' || cmd == b'm' {
            cmd = if cmd == b'M' { b'L' } else { b'l' }; // further pairs after a move are lines
        } else if matches!(cmd, b'Z' | b'z') {
            return out; // numbers with no command: not path data
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        let mut a = [0.0f32; 7];
        match cmd.to_ascii_uppercase() {
            b'M' => {
                (x, y) = (ox + num(&mut i), oy + num(&mut i));
                (sx, sy, cx, cy) = (x, y, x, y);
                (a[0], a[1]) = (x, y);
                out.push((b'M', a));
            }
            c @ (b'L' | b'H' | b'V') => {
                if c != b'V' { x = ox + num(&mut i); }
                if c != b'H' { y = oy + num(&mut i); }
                (cx, cy) = (x, y);
                (a[0], a[1]) = (x, y);
                out.push((b'L', a));
            }
            c @ (b'C' | b'S') => {
                if c == b'C' { (a[0], a[1]) = (ox + num(&mut i), oy + num(&mut i)); } else { (a[0], a[1]) = (2.0 * x - cx, 2.0 * y - cy); }
                (a[2], a[3]) = (ox + num(&mut i), oy + num(&mut i));
                (a[4], a[5]) = (ox + num(&mut i), oy + num(&mut i));
                (cx, cy, x, y) = (a[2], a[3], a[4], a[5]);
                out.push((b'C', a));
            }
            b'A' => {
                (a[0], a[1], a[2]) = (num(&mut i), num(&mut i), num(&mut i));
                (a[3], a[4]) = (flag(&mut i), flag(&mut i));
                (a[5], a[6]) = (ox + num(&mut i), oy + num(&mut i));
                (x, y) = (a[5], a[6]);
                (cx, cy) = (x, y);
                out.push((b'A', a));
            }
            _ => {
                (x, y, cx, cy) = (sx, sy, sx, sy);
                out.push((b'Z', a));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_become_absolute_steps() {
        let s = path_segments("M10,20h5v-5l-5,5Z");
        assert_eq!(s.iter().map(|x| x.0).collect::<Vec<_>>(), b"MLLLZ");
        assert_eq!((s[1].1[0], s[1].1[1]), (15.0, 20.0));
        assert_eq!((s[2].1[0], s[2].1[1]), (15.0, 15.0));
        assert_eq!((s[3].1[0], s[3].1[1]), (10.0, 20.0));
    }

    #[test]
    fn packed_numbers_and_arc_flags() {
        let s = path_segments("M1.5.5a8,8,0,01-8,8,12,12,0,0,0,1-1");
        assert_eq!((s[0].1[0], s[0].1[1]), (1.5, 0.5));
        assert_eq!(s[1].1, [8.0, 8.0, 0.0, 0.0, 1.0, -6.5, 8.5]);
        assert_eq!(s[2].1, [12.0, 12.0, 0.0, 0.0, 0.0, -5.5, 7.5]);
    }

    #[test]
    fn every_bundled_icon_stays_on_its_grid() {
        for (name, d) in include_str!("icons.rs").lines().filter_map(|l| l.strip_prefix("pub const ")?.split_once(": &str = \"")) {
            let segs = path_segments(d.trim_end_matches("\";"));
            assert!(segs.len() > 2, "{name}");
            for (c, a) in segs {
                let ends: &[f32] = match c { b'M' | b'L' => &a[..2], b'C' => &a[4..6], b'A' => &a[5..7], _ => &[] };
                assert!(ends.iter().all(|v| (-1.0..=257.0).contains(v)), "{name}: {c} {a:?}");
            }
        }
    }
}
