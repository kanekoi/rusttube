//! The screens. Everything is drawn here from `model` data; what the user asks for goes out through `out`.
use crate::{gfx::*, icons::*, model::*, pic::{PLAIN, Pic, Pics}, ui::*};
use std::{collections::HashMap, rc::Rc};

#[derive(Clone, PartialEq, Debug)]
pub enum Status { Starting, SignedOut, Blocked, Down(String), Ready }

#[derive(Clone, Copy, PartialEq)]
pub enum WinAct { Min, Max, Close }

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Side { Lyrics, Queue }

pub struct App {
    pub ui: Ui,
    pub pics: Pics,
    pub player: Player,
    pub status: Status,
    pub out: Vec<Do>,
    pub pages: HashMap<Go, Load<Rc<Page>>>,
    pub hints: Vec<String>,
    pub lyrics: Lyrics,
    pub act: Option<WinAct>,
    pub maximized: bool,
    pub active: bool,
    pub open: bool,
    /// The site asks whether anyone is still listening.
    pub still: bool,
    go: Go,
    back: Vec<Go>,
    ahead: Vec<Go>,
    side: Side,
    find: Edit,
    asked: String,
    lyrics_for: String,
    follow: f64,
    wash: Option<Rc<Pic>>,
    wash_was: Option<Rc<Pic>>,
    wash_at: f64,
    note: Option<(String, f64)>,
    seek: Option<f32>,
    /// Where the maximize button is, for Windows' snap layouts.
    pub max_at: R,
}

const TOP: f32 = 64.0;
const FIND: Id = 7;
const PAGE: Id = 9;

struct Tint { accent: C, deep: C }

impl App {
    pub fn new(ui: Ui, pics: Pics) -> App {
        App {
            ui, pics, player: Player::default(), status: Status::Starting, out: vec![], pages: HashMap::new(), hints: vec![], lyrics: Lyrics::Unknown, act: None,
            maximized: false, active: true, open: false, still: false, go: Go::Home, back: vec![], ahead: vec![], side: Side::Lyrics, find: Edit::default(), asked: String::new(),
            lyrics_for: String::new(), follow: 0.0, wash: None, wash_was: None, wash_at: 0.0, note: None, seek: None, max_at: R::default(),
        }
    }

    pub fn say(&mut self, text: &str) { self.note = Some((text.into(), self.ui.time)); }

    pub fn visit(&mut self, go: Go) {
        if go != self.go {
            self.back.push(std::mem::replace(&mut self.go, go));
            self.ahead.clear();
        }
        self.open = false;
        self.arrive();
    }

    fn arrive(&mut self) {
        self.ui.scroll_to(PAGE, 0.0, true);
        self.ui.place(id("arrive"), 0.0);
        self.want(self.go.clone());
    }

    fn want(&mut self, go: Go) {
        if !matches!(self.pages.get(&go), Some(Load::Ready(_) | Load::Wait)) {
            self.pages.insert(go.clone(), Load::Wait);
            self.out.push(Do::Open(go));
        }
    }

    fn step(&mut self, forward: bool) {
        let (from, to) = if forward { (&mut self.ahead, &mut self.back) } else { (&mut self.back, &mut self.ahead) };
        if let Some(g) = from.pop() {
            to.push(std::mem::replace(&mut self.go, g));
            self.arrive();
        }
    }

    /// A song by its id, if any page or the queue shows it.
    pub fn known(&self, id: &str) -> Option<Track> {
        let here = |t: &&Track| t.id == id;
        self.player.queue.iter().find(here).or_else(|| self.pages.values().find_map(|p| match p {
            Load::Ready(p) => p.tracks.iter().chain(p.shelves.iter().flat_map(|s| if let Row::Tracks(t) = &s.row { t.as_slice() } else { &[] })).find(here),
            _ => None,
        })).cloned()
    }

    pub fn wants_hints(&self, q: &str) -> bool { self.ui.focus == FIND && self.asked == q }

    /// Everything the page side needs once it is ready.
    pub fn ready(&mut self) {
        self.status = Status::Ready;
        self.pages.retain(|_, p| matches!(p, Load::Ready(_)));
        self.want(self.go.clone());
        self.want(Go::Library);
    }

    fn play_card(&mut self, c: &Card) {
        self.out.push(Do::Play { video: c.video.clone(), list: c.list.clone(), shuffle: false });
    }

    // ---------- the frame ----------

    pub fn draw(&mut self) {
        self.keys();
        let (w, h) = (self.ui.g.w, self.ui.g.h);
        let all = R::new(0.0, 0.0, w, h);
        let art = self.player.track.as_ref().map_or(String::new(), |t| t.art.clone());
        let pic = self.pics.get(&self.ui, &art, 300.0);
        if let Some(p) = &pic && !self.wash.as_ref().is_some_and(|x| Rc::ptr_eq(x, p)) {
            let same = self.wash.as_ref().is_some_and(|x| x.look == p.look); // the same cover in another size
            if !same { (self.wash_was, self.wash_at) = (self.wash.take(), self.ui.time); }
            self.wash = Some(p.clone());
        }
        let look = self.wash.as_ref().map_or(PLAIN, |p| p.look);
        let ch = |ui: &mut Ui, k: &str, c: C| C(ui.ease(id((k, 0)), c.0, 0.7), ui.ease(id((k, 1)), c.1, 0.7), ui.ease(id((k, 2)), c.2, 0.7), 1.0);
        let tint = Tint { accent: ch(&mut self.ui, "accent", look.accent), deep: ch(&mut self.ui, "deep", look.deep) };
        let up = self.ui.spring(id("open"), (self.open && self.player.track.is_some()) as u8 as f32, 0.44, 1.0);

        self.backdrop(all, up);
        if up < 0.99 {
            let rail = if w >= 1160.0 { 232.0 } else { 80.0 };
            self.page(R::new(rail, 0.0, w - rail, h), &tint);
            self.backdrop_part(R::new(rail, 0.0, w - rail, TOP), all, up);
            self.rail(R::new(0.0, 0.0, rail, h), all, up, &tint);
            self.top(R::new(rail, 0.0, w - rail, TOP), &tint);
        }
        let dock = self.dock_rect(all);
        if self.player.track.is_some() {
            self.now(all, dock, up, &tint);
        }
        self.hints_box(all, &tint);
        self.notice(all, &tint);
        self.caption(w);
    }

    fn keys(&mut self) {
        let typing = self.ui.focus == FIND;
        for p in self.ui.keys.clone() {
            match (p.key, typing) {
                (Key::Char('k' | 'f'), _) if p.ctrl => { self.open = false; self.ui.focus = FIND; self.find.all(); }
                (Key::Esc, true) => { self.ui.focus = 0; self.hints.clear(); }
                (Key::Esc, false) => self.open = false,
                (Key::Enter, true) => self.search(None),
                (Key::Char('a'), true) if p.ctrl => self.find.all(),
                (Key::Char(c @ ('c' | 'x')), true) if p.ctrl => {
                    let r = self.find.range();
                    if !r.is_empty() { crate::clip::set(&self.find.s[r]); if c == 'x' { self.find.put(""); } }
                }
                (Key::Char('v'), true) if p.ctrl => if let Some(t) = crate::clip::get() { self.find.put(&t); },
                (Key::Type(c), true) => self.find.put(c.encode_utf8(&mut [0; 4])),
                (_, true) => { self.find.key(p); }
                (Key::Left | Key::Right, false) if p.alt => self.step(p.key == Key::Right),
                (Key::Space, false) => self.out.push(Do::Toggle),
                (Key::Left | Key::Right, false) if p.ctrl => self.out.push(if p.key == Key::Right { Do::Next } else { Do::Prev }),
                (Key::Left | Key::Right, false) => { let t = self.player.now() + if p.key == Key::Right { 5.0 } else { -5.0 }; self.seek_to(t); }
                (Key::Up | Key::Down, false) if p.ctrl => self.set_volume(self.player.volume + if p.key == Key::Up { 0.05 } else { -0.05 }),
                (Key::Up | Key::Down, false) => self.ui.scroll_by(PAGE, if p.key == Key::Down { 90.0 } else { -90.0 }),
                (Key::PageUp | Key::PageDown, false) => { let d = self.ui.g.h * 0.8; self.ui.scroll_by(PAGE, if p.key == Key::PageDown { d } else { -d }); }
                _ => {}
            }
        }
        if typing {
            if self.find.s != self.asked {
                self.asked = self.find.s.clone();
                if self.asked.trim().is_empty() { self.hints.clear(); } else { self.out.push(Do::Suggest(self.asked.clone())); }
            }
            self.ui.moving |= (self.ui.time * 1.06).fract() < 0.02; // the caret blinks from the idle timer, not from here
        }
    }

    fn search(&mut self, text: Option<String>) {
        if let Some(t) = text { self.find.set(&t); }
        let q = self.find.s.trim().to_string();
        if q.is_empty() { return }
        (self.asked, self.ui.focus) = (self.find.s.clone(), 0);
        self.hints.clear();
        self.visit(Go::Search(q));
    }

    fn seek_to(&mut self, t: f32) {
        let t = t.clamp(0.0, self.player.secs);
        (self.player.pos, self.player.seen) = (t, std::time::Instant::now());
        self.out.push(Do::Seek(t));
    }

    fn set_volume(&mut self, v: f32) {
        self.player.volume = v.clamp(0.0, 1.0);
        self.out.push(Do::Volume(self.player.volume));
    }

    // ---------- background ----------

    fn backdrop(&mut self, all: R, up: f32) {
        self.ui.g.fill(all, 0.0, C(0.035, 0.034, 0.045, 1.0));
        let t = ((self.ui.time - self.wash_at) / 1.1).clamp(0.0, 1.0) as f32;
        if t < 1.0 { self.ui.moving = true; } else { self.wash_was = None; }
        let t = t * t * (3.0 - 2.0 * t);
        let wide = all.w.hypot(all.h) * 1.62; // still covers every corner once turned and shifted
        let r = R::new(all.cx() - wide / 2.0, all.cy() - wide / 2.0, wide, wide);
        let g = &self.ui.g;
        for (p, a) in [(self.wash_was.as_ref(), 1.0 - t), (self.wash.as_ref(), t)] {
            let Some(p) = p else { continue };
            g.wash_turned(&p.wash, r, 18.0, a);
            g.wash_turned(&p.wash, r.off(all.w * 0.22, -all.h * 0.16), 152.0, a * 0.5);
        }
        let dark = C(0.030, 0.028, 0.040, 1.0);
        self.ui.g.grad(all, 0.0, dark.a(mix(0.40, 0.18, up)), dark.a(mix(0.80, 0.62, up)), false);
        self.ui.g.grain(all);
    }

    /// The same background again, only inside `part`: a bar that hides what scrolls under it without a visible seam.
    fn backdrop_part(&mut self, part: R, all: R, up: f32) {
        self.ui.g.clip(part);
        self.backdrop(all, up);
        self.ui.g.unclip();
    }

    // ---------- window buttons ----------

    fn caption(&mut self, w: f32) {
        let max = if self.maximized { COPY_BOLD } else { SQUARE_BOLD };
        for (i, (icon, act)) in [(X_BOLD, WinAct::Close), (max, WinAct::Max), (MINUS_BOLD, WinAct::Min)].into_iter().enumerate() {
            let r = R::new(w - 46.0 * (i + 1) as f32, 0.0, 46.0, 34.0);
            if act == WinAct::Max { self.max_at = r; }
            let b = self.ui.button(id(("cap", i)), r);
            self.ui.cursor = if b.over { Cursor::Arrow } else { self.ui.cursor };
            let back = if act == WinAct::Close { C(0.86, 0.20, 0.23, 1.0) } else { WHITE.a(0.14) };
            self.ui.g.fill(r, 0.0, back.a(b.h));
            let ink = WHITE.a(if self.active { 0.82 } else { 0.42 });
            self.ui.g.icon(icon, r, 12.5, ink);
            if b.click { self.act = Some(act); }
        }
    }

    // ---------- left rail ----------

    fn rail(&mut self, r: R, all: R, up: f32, tint: &Tint) {
        self.backdrop_part(r, all, up);
        let wide = r.w > 120.0;
        self.ui.g.fill(r, 0.0, BLACK.a(0.16));
        // the mark: a lit ring with its glow
        let m = R::new(r.x + if wide { 24.0 } else { 26.0 }, 19.0, 28.0, 28.0);
        self.ui.g.shadow(m.pad(3.0), 16.0, tint.accent.a(0.75));
        self.ui.g.fill(m, 14.0, tint.accent);
        self.ui.g.fill(m.pad(9.0), 5.0, C(0.05, 0.05, 0.07, 1.0));
        if wide { self.ui.g.text("Afterglow", R::new(m.r() + 11.0, m.y, 140.0, m.h), t(17.0, 700), WHITE); }

        let mut y = 78.0;
        for (go, on, off, name) in [(Go::Home, HOUSE_FILL, HOUSE_BOLD, "Home"), (Go::Explore, COMPASS_FILL, COMPASS_BOLD, "Explore"), (Go::Library, VINYL_RECORD_FILL, VINYL_RECORD_BOLD, "Library")] {
            let b_r = R::new(r.x + 12.0, y, r.w - 24.0, if wide { 42.0 } else { 56.0 });
            let b = self.ui.button(id(("nav", name)), b_r);
            let here = self.go == go;
            let lit = self.ui.ease(id(("navon", name)), here as u8 as f32, 0.28);
            self.ui.g.fill(b_r, 13.0, WHITE.a(0.055 * b.h * (1.0 - lit)));
            if lit > 0.01 { self.ui.g.glass(b_r, 13.0, 1.5 * lit); }
            let ink = WHITE.a(0.62 + 0.2 * b.h).mix(WHITE, lit);
            let (ic, tx) = if wide { (R::new(b_r.x + 12.0, b_r.y, 22.0, b_r.h), R::new(b_r.x + 46.0, b_r.y, b_r.w - 54.0, b_r.h)) } else { (R::new(b_r.x, b_r.y + 7.0, b_r.w, 24.0), R::new(b_r.x, b_r.y + 33.0, b_r.w, 16.0)) };
            self.ui.g.icon(if here { on } else { off }, ic, 20.0, ink.mix(tint.accent, lit));
            self.ui.g.text(name, tx, if wide { t(14.0, 600) } else { t(10.5, 600).center() }, ink);
            if b.click { self.visit(go); }
            y += b_r.h + 4.0;
        }
        // the library's playlists, always one click away
        let Some(Load::Ready(lib)) = self.pages.get(&Go::Library).map(|p| match p { Load::Ready(x) => Load::Ready(x.clone()), _ => Load::Wait }) else { return };
        y += 14.0;
        self.ui.g.fill(R::new(r.x + 20.0, y, r.w - 40.0, 1.0), 0.0, WHITE.a(0.08));
        y += 14.0;
        let cards: Vec<Card> = lib.shelves.iter().flat_map(|s| match &s.row { Row::Cards(c) => c.clone(), _ => vec![] }).filter(|c| !c.id.is_empty()).collect();
        let bottom = if self.player.track.is_some() { 118.0 } else { 16.0 };
        let view = R::new(r.x, y, r.w, (r.h - y - bottom).max(0.0));
        let list = id("raillist");
        let off = self.ui.scroll(list, view, cards.len() as f32 * 52.0, false);
        for (i, c) in cards.iter().enumerate() {
            let c_r = R::new(r.x + 12.0, y + i as f32 * 52.0 - off, r.w - 24.0, 48.0);
            if c_r.b() < view.y || c_r.y > view.b() { continue }
            let b = self.ui.button(id(("lib", &c.id)), c_r);
            self.ui.g.fill(c_r, 12.0, WHITE.a(0.07 * b.h));
            let a = R::new(if wide { c_r.x + 6.0 } else { c_r.cx() - 19.0 }, c_r.y + 5.0, 38.0, 38.0);
            self.art(&c.art, a, if c.kind == Kind::Artist { 19.0 } else { 9.0 }, 1.0);
            if wide {
                self.ui.g.text(&c.title, R::new(a.r() + 11.0, c_r.y + 6.0, c_r.r() - a.r() - 18.0, 19.0), t(13.0, 600), WHITE.a(0.90));
                self.ui.g.text(&c.sub, R::new(a.r() + 11.0, c_r.y + 24.0, c_r.r() - a.r() - 18.0, 17.0), t(11.5, 400), WHITE.a(0.55));
            }
            if b.click { self.visit(Go::Page { id: c.id.clone(), params: String::new() }); }
        }
        self.ui.scroll_end(list);
    }

    // ---------- top bar ----------

    fn top(&mut self, r: R, tint: &Tint) {
        let mut x = r.x + 28.0;
        for (k, icon, on) in [("back", CARET_LEFT_BOLD, !self.back.is_empty()), ("ahead", CARET_RIGHT_BOLD, !self.ahead.is_empty())] {
            let b_r = R::new(x, 16.0, 34.0, 34.0);
            let b = if on { self.ui.button(id(k), b_r) } else { Hit::default() };
            self.ui.g.fill(b_r.zoom(1.0 - 0.06 * b.p), 17.0, WHITE.a(if on { 0.06 + 0.08 * b.h } else { 0.03 }));
            self.ui.g.icon(icon, b_r, 14.0, WHITE.a(if on { 0.88 } else { 0.25 }));
            if b.click { self.step(k == "ahead"); }
            x += 42.0;
        }
        let f = R::new(x + 6.0, 13.0, (r.r() - x - 190.0).clamp(160.0, 460.0), 40.0);
        let on = self.ui.focus == FIND;
        let lit = self.ui.ease(id("findlit"), on as u8 as f32, 0.24);
        self.ui.g.shadow(f, 22.0, tint.accent.a(0.30 * lit));
        self.ui.g.fill(f, 20.0, C(0.05, 0.05, 0.07, 0.5 + 0.3 * lit));
        self.ui.g.glass(f, 20.0, 1.1);
        self.ui.g.stroke(f, 20.0, tint.accent.a(0.65 * lit), 1.4);
        self.ui.g.icon(MAGNIFYING_GLASS_BOLD, R::new(f.x + 14.0, f.y, 18.0, f.h), 16.0, WHITE.a(0.55).mix(tint.accent, lit));
        let mut find = std::mem::take(&mut self.find);
        find.draw(&mut self.ui, FIND, R::new(f.x + 42.0, f.y, f.w - 84.0, f.h), t(14.5, 500), WHITE, tint.accent, "Songs, albums, artists");
        self.find = find;
        if !self.find.s.is_empty() {
            let c = R::new(f.r() - 36.0, f.y + 6.0, 28.0, 28.0);
            let b = self.ui.button(id("findclear"), c);
            self.ui.g.fill(c, 14.0, WHITE.a(0.10 * b.h));
            self.ui.g.icon(X_BOLD, c, 12.0, WHITE.a(0.6));
            if b.click { self.find.set(""); self.hints.clear(); self.asked.clear(); self.ui.focus = FIND; }
        }
    }

    fn hints_box(&mut self, all: R, tint: &Tint) {
        let show = self.ui.focus == FIND && !self.hints.is_empty();
        let k = self.ui.ease(id("hints"), show as u8 as f32, 0.2);
        if k < 0.01 || self.hints.is_empty() { return }
        let rail = if all.w >= 1160.0 { 232.0 } else { 80.0 };
        let r = R::new(rail + 118.0, 60.0 - 6.0 * (1.0 - k), (all.w - rail - 302.0).clamp(160.0, 460.0), self.hints.len() as f32 * 38.0 + 12.0);
        self.ui.cover(r);
        self.ui.g.shadow(r.off(0.0, 8.0), 34.0, BLACK.a(0.6 * k));
        self.ui.g.fill(r, 18.0, tint.deep.mix(C(0.07, 0.07, 0.09, 1.0), 0.55).a(k));
        self.ui.g.glass(r, 18.0, k);
        for (i, h) in self.hints.clone().into_iter().enumerate() {
            let row = R::new(r.x + 6.0, r.y + 6.0 + i as f32 * 38.0, r.w - 12.0, 38.0);
            let b = self.ui.button(id(("hint", i)), row);
            self.ui.g.fill(row, 12.0, WHITE.a(0.09 * b.h * k));
            self.ui.g.icon(MAGNIFYING_GLASS_BOLD, R::new(row.x + 10.0, row.y, 14.0, row.h), 13.0, WHITE.a(0.4 * k));
            self.ui.g.text(&h, R::new(row.x + 36.0, row.y, row.w - 46.0, row.h), t(14.0, 500), WHITE.a(0.92 * k));
            if self.ui.pressed && b.over { self.search(Some(h)); return } // on press: the field would lose the focus first
        }
    }

    // ---------- pictures ----------

    /// A cover, or a quiet placeholder until it is here.
    fn art(&mut self, url: &str, r: R, rad: f32, alpha: f32) -> Option<Rc<Pic>> {
        let p = self.pics.get(&self.ui, url, r.w);
        let a = p.as_ref().map_or(0.0, |p| p.fade(&mut self.ui)) * alpha;
        if a < 0.99 { self.ui.g.fill(r, rad, WHITE.a(0.06 * alpha)); }
        if let Some(p) = &p { self.ui.g.image(&p.full, r, rad, a); }
        p
    }

    /// The light a cover throws behind itself.
    fn halo(&mut self, url: &str, r: R, alpha: f32) {
        if alpha < 0.01 { return }
        if let Some(p) = self.pics.get(&self.ui, url, r.w) {
            let a = alpha * p.fade(&mut self.ui);
            let k = 44.0 / 24.0; // the glow picture is the cover plus its margin
            self.ui.g.wash(&p.glow, R::new(r.cx() - r.w * k / 2.0, r.cy() - r.h * k / 2.0, r.w * k, r.h * k), a);
        }
    }

    // ---------- pages ----------

    fn page(&mut self, r: R, tint: &Tint) {
        let page = match self.pages.get(&self.go) {
            Some(Load::Ready(p)) => Ok(p.clone()),
            Some(Load::Failed(e)) => Err(Some(e.clone())),
            _ => Err(None),
        };
        let pad = 34.0;
        let inner = R::new(r.x + pad, TOP, r.w - 2.0 * pad, r.h - TOP);
        let page = match page {
            Ok(p) => p,
            Err(e) => return self.waiting(inner, e, tint),
        };
        let rise = self.ui.spring(id("arrive"), 1.0, 0.5, 1.0);
        let tail = if self.player.track.is_some() { 132.0 } else { 40.0 };
        let view = R::new(r.x, TOP, r.w, r.h - TOP);
        let len = self.page_len(&page, inner.w) + tail;
        let off = self.ui.scroll(PAGE, view, len, false);
        let mut y = TOP - off + (1.0 - rise) * 26.0;
        let seen = |y: f32, h: f32| y + h > TOP - 60.0 && y < view.b() + 60.0;

        if let Some(h) = &page.head {
            let hh = self.head_len(h, inner.w);
            if seen(y, hh) { self.head(h, R::new(inner.x, y, inner.w, hh), &page, tint); }
            y += hh + 18.0;
        } else {
            let title = match &self.go { Go::Home => greeting(), Go::Explore => "Explore".into(), Go::Library => "Your library".into(), Go::Search(q) => format!("\u{201C}{q}\u{201D}"), Go::Page { .. } => String::new() };
            if !title.is_empty() {
                if seen(y, 74.0) { self.ui.g.text(&title, R::new(inner.x, y + 14.0, inner.w, 52.0), t(38.0, 800), WHITE); }
                y += 78.0;
            }
        }
        // an album or playlist is its songs; anything else on its page comes after them
        for (i, tr) in page.tracks.iter().enumerate() {
            if seen(y, 58.0) { self.track_row(i, tr, R::new(inner.x - 10.0, y, inner.w + 20.0, 56.0), page.head.as_ref(), tint); }
            y += 58.0;
        }
        if !page.tracks.is_empty() && !page.shelves.is_empty() { y += 30.0; }
        let (skip, lead) = self.lead(&page);
        if skip > 0 {
            if seen(y, lead) { self.top_hit(&page, R::new(inner.x, y, inner.w, lead), tint); }
            y += lead + 26.0;
        }
        for (i, s) in page.shelves.iter().enumerate().skip(skip) {
            let hh = shelf_len(s, self.go == Go::Library || matches!(self.go, Go::Page { .. }) && page.shelves.len() == 1, inner.w);
            if seen(y, hh) { self.shelf(i, s, R::new(inner.x, y, inner.w, hh), hh, view, tint); }
            y += hh + 26.0;
        }
        self.ui.scroll_end(PAGE);
        let (at, max) = self.ui.scroll_at(PAGE);
        if !page.next.is_empty() && max - at < 900.0 && !self.out.iter().any(|d| matches!(d, Do::More(..))) {
            let (go, next) = (self.go.clone(), page.next.clone());
            if let Some(Load::Ready(p)) = self.pages.get_mut(&go) { Rc::make_mut(p).next.clear(); } // asked for once
            self.out.push(Do::More(go, next));
        }
    }

    /// On a search page the best match and its songs share one row. How many shelves that takes in, and its height.
    fn lead(&self, p: &Page) -> (usize, f32) {
        let hit = matches!(self.go, Go::Search(_)) && p.shelves.first().is_some_and(|s| s.title == "Top result");
        if !hit { return (0, 0.0) }
        (1 + p.shelves.get(1).is_some_and(|s| matches!(s.row, Row::Tracks(_))) as usize, 306.0)
    }

    fn top_hit(&mut self, page: &Page, r: R, tint: &Tint) {
        let Some(Row::Cards(cards)) = page.shelves.first().map(|s| &s.row) else { return };
        let Some(c) = cards.first() else { return };
        let songs = page.shelves.get(1).and_then(|s| if let Row::Tracks(t) = &s.row { Some((s.title.clone(), t)) } else { None });
        let head = t(22.0, 700);
        let w = if songs.is_some() { (r.w * 0.42).clamp(300.0, 480.0) } else { r.w.min(560.0) };
        self.ui.g.text("Top result", R::new(r.x, r.y, w, 30.0), head, WHITE);
        let p = R::new(r.x, r.y + 42.0, w, 238.0);
        let b = self.ui.button(id("tophit"), p);
        let pic = self.pics.get(&self.ui, &c.art, 120.0);
        let look = pic.as_ref().map_or(tint.accent, |p| p.look.accent);
        self.ui.g.shadow(p.pad2(20.0, 0.0).off(0.0, 14.0), 50.0, look.a(0.16 + 0.14 * b.h));
        if let Some(x) = &pic { self.ui.g.image(&x.wash, p, 26.0, 1.0); } else { self.ui.g.fill(p, 26.0, WHITE.a(0.05)); }
        self.ui.g.fill(p, 26.0, BLACK.a(0.22 - 0.10 * b.h));
        self.ui.g.glass(p, 26.0, 1.2);
        let a = R::new(p.x + 24.0, p.y + 24.0, 112.0, 112.0);
        self.halo(&c.art, a.off(0.0, 5.0), 0.8);
        self.art(&c.art, a, if c.kind == Kind::Artist { 56.0 } else { 18.0 }, 1.0);
        self.ui.g.text(&c.title, R::new(p.x + 24.0, a.b() + 14.0, p.w - 112.0, 40.0), t(30.0, 800), WHITE);
        self.ui.g.text(&c.sub, R::new(p.x + 24.0, a.b() + 54.0, p.w - 112.0, 20.0), t(13.5, 500), WHITE.a(0.72));
        let mut played = false;
        if !c.list.is_empty() || !c.video.is_empty() {
            let pb_r = R::new(p.r() - 76.0, p.b() - 76.0, 54.0, 54.0);
            let pb = self.ui.button(id("topplay"), pb_r);
            let z = pb_r.zoom(1.0 + 0.06 * pb.h - 0.08 * pb.p);
            self.ui.g.shadow(z.off(0.0, 5.0), 22.0, BLACK.a(0.45));
            self.ui.g.fill(z, 27.0, look);
            self.ui.g.icon(PLAY_FILL, z.off(1.5, 0.0), 22.0, C(0.05, 0.04, 0.06, 1.0));
            if pb.click { self.play_card(c); played = true; }
        }
        if b.click && !played { if c.id.is_empty() { self.play_card(c) } else { self.visit(Go::Page { id: c.id.clone(), params: String::new() }) } }
        let Some((title, tracks)) = songs else { return };
        let q = R::new(p.r() + 30.0, r.y, r.r() - p.r() - 30.0, 0.0);
        self.ui.g.text(if title.is_empty() { "Songs" } else { &title }, R::new(q.x + 6.0, r.y, q.w, 30.0), head, WHITE);
        for (i, tr) in tracks.iter().take(4).enumerate() { self.quick(tr, R::new(q.x, p.y - 2.0 + i as f32 * 61.0, q.w, 58.0), id(("topsong", i)), tint); }
    }

    fn page_len(&self, p: &Page, w: f32) -> f32 {
        let head = p.head.as_ref().map_or(if matches!(self.go, Go::Page { .. }) { 0.0 } else { 78.0 }, |h| self.head_len(h, w) + 18.0);
        let grid = self.go == Go::Library || matches!(self.go, Go::Page { .. }) && p.shelves.len() == 1;
        let (skip, lead) = self.lead(p);
        head + if skip > 0 { lead + 26.0 } else { 0.0 } + p.shelves.iter().skip(skip).map(|s| shelf_len(s, grid, w) + 26.0).sum::<f32>() + p.tracks.len() as f32 * 58.0 + 30.0
    }

    /// Nothing to show yet: soft shapes where covers will be, or what went wrong and a way out.
    fn waiting(&mut self, r: R, failed: Option<String>, tint: &Tint) {
        let (title, text, button) = match (&self.status, failed) {
            (Status::SignedOut, _) => ("Sign in to hear your music", "Afterglow plays through the official YouTube Music site with your own account. The sign-in page is Google's; this app never sees your password.".to_string(), Some("Sign in with Google")),
            (Status::Blocked, _) => ("YouTube Music isn't available here", "The site says it isn't available in your area for this account. A Premium membership lifts that.".to_string(), Some("Open the site")),
            (Status::Down(e), _) => ("The player didn't start", e.clone(), Some("Try again")),
            (_, Some(e)) => ("This page didn't load", e, Some("Try again")),
            _ => {
                let pulse = 0.5 + 0.5 * ((self.ui.time * 2.6).sin() as f32);
                self.ui.later(0.05);
                let cell = 176.0;
                for row in 0..3 {
                    let y = r.y + 34.0 + row as f32 * 272.0;
                    self.ui.g.fill(R::new(r.x, y, 180.0, 18.0), 9.0, WHITE.a(0.05 + 0.03 * pulse));
                    for i in 0..(r.w / (cell + 18.0)) as usize + 1 {
                        self.ui.g.fill(R::new(r.x + i as f32 * (cell + 18.0), y + 36.0, cell, cell), 16.0, WHITE.a((0.035 + 0.025 * pulse) * (1.0 - 0.1 * i as f32).max(0.0)));
                    }
                }
                return;
            }
        };
        let m = R::new(r.cx() - 230.0, r.cy() - 130.0, 460.0, 260.0);
        self.ui.g.shadow(R::new(m.cx() - 40.0, m.y, 80.0, 80.0), 60.0, tint.accent.a(0.5));
        self.ui.g.icon(MUSIC_NOTES_FILL, R::new(m.x, m.y, m.w, 80.0), 52.0, tint.accent);
        self.ui.g.text(title, R::new(m.x, m.y + 92.0, m.w, 36.0), t(25.0, 700).center(), WHITE);
        self.ui.g.text(&text, R::new(m.x + 20.0, m.y + 134.0, m.w - 40.0, 70.0), t(14.0, 400).center().lines(3), WHITE.a(0.66));
        if let Some(label) = button && self.pill(id(("waitbtn", label)), R::new(m.cx() - 105.0, m.y + 212.0, 210.0, 46.0), label, None, true, tint) {
            match label {
                "Sign in with Google" | "Open the site" => self.out.push(Do::ShowSite(true)),
                _ => { self.pages.remove(&self.go.clone()); self.want(self.go.clone()); }
            }
        }
    }

    /// A button with words on it; `strong` for the one thing to do here.
    fn pill(&mut self, i: Id, r: R, label: &str, icon: Option<&'static str>, strong: bool, tint: &Tint) -> bool {
        let b = self.ui.button(i, r);
        let z = r.zoom(1.0 + 0.02 * b.h - 0.05 * b.p);
        let ink = if strong { C(0.05, 0.04, 0.06, 1.0) } else { WHITE };
        if strong {
            self.ui.g.shadow(z.off(0.0, 6.0), 26.0, tint.accent.a(0.35 + 0.25 * b.h));
            self.ui.g.fill(z, z.h / 2.0, tint.accent.mix(WHITE, 0.12 * b.h));
        } else {
            self.ui.g.fill(z, z.h / 2.0, WHITE.a(0.05 * b.h));
            self.ui.g.glass(z, z.h / 2.0, 1.4);
        }
        let st = t(14.5, 700);
        let tw = self.ui.g.measure(label, z.w, st).0;
        let iw = if icon.is_some() { 26.0 } else { 0.0 };
        let x = z.cx() - (tw + iw) / 2.0;
        if let Some(ic) = icon { self.ui.g.icon(ic, R::new(x, z.y, 18.0, z.h), 17.0, ink); }
        self.ui.g.text(label, R::new(x + iw, z.y, tw + 4.0, z.h), st, ink);
        b.click
    }

    fn head_len(&self, h: &Head, w: f32) -> f32 { if h.kind == Kind::Artist { (w * 0.36).clamp(280.0, 400.0) } else { 282.0 } }

    fn head(&mut self, h: &Head, r: R, page: &Page, tint: &Tint) {
        let look = self.pics.get(&self.ui, &h.art, 230.0).map_or(tint.accent, |p| p.look.accent);
        let own = Tint { accent: look, deep: tint.deep };
        let (tx, tw, ty);
        if h.kind == Kind::Artist {
            let pic = R::new(r.x, r.y + 8.0, r.w, r.h - 8.0);
            self.halo(&h.art, pic.pad(20.0), 0.5);
            let photo = self.pics.get(&self.ui, &h.art, pic.w);
            self.ui.g.fill(pic, 26.0, WHITE.a(0.05));
            if let Some(p) = &photo { let a = p.fade(&mut self.ui); self.ui.g.image_at(&p.full, pic, 26.0, a, 0.16); }
            self.ui.g.grad(pic, 26.0, BLACK.a(0.05), BLACK.a(0.82), false);
            (tx, tw, ty) = (pic.x + 34.0, pic.w - 68.0, pic.b() - 198.0);
        } else {
            let a = R::new(r.x, r.y + 22.0, 230.0, 230.0);
            self.halo(&h.art, a, 0.85);
            self.art(&h.art, a, 20.0, 1.0);
            (tx, tw, ty) = (a.r() + 34.0, r.r() - a.r() - 34.0, a.y + 14.0);
            self.ui.g.text(if h.kind == Kind::Album { "ALBUM" } else { "PLAYLIST" }, R::new(tx, ty, tw, 16.0), T { track: 90.0, ..t(11.5, 700) }, look);
        }
        let big = if h.title.chars().count() > 26 { t(34.0, 800) } else { t(48.0, 800) };
        self.ui.g.text(&h.title, R::new(tx, ty + 22.0, tw, 58.0), big, WHITE);
        let mut line = h.by.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ");
        if !h.facts.is_empty() { if !line.is_empty() { line += "  \u{2022}  "; } line += &h.facts; }
        self.ui.g.text(&line, R::new(tx, ty + 84.0, tw, 22.0), t(14.0, 500), WHITE.a(0.74));
        let y = ty + 122.0;
        let play = !h.list.is_empty() || !h.video.is_empty() || !page.tracks.is_empty();
        if play && self.pill(id("headplay"), R::new(tx, y, 122.0, 46.0), "Play", Some(PLAY_FILL), true, &own) {
            let first = page.tracks.first();
            self.out.push(Do::Play { video: if h.video.is_empty() { first.map_or(String::new(), |t| t.id.clone()) } else { h.video.clone() }, list: if h.list.is_empty() { first.map_or(String::new(), |t| t.list.clone()) } else { h.list.clone() }, shuffle: false });
        }
        if play && h.kind != Kind::Artist && self.pill(id("headshuffle"), R::new(tx + 134.0, y, 126.0, 46.0), "Shuffle", Some(SHUFFLE_BOLD), false, &own) {
            self.out.push(Do::Play { video: String::new(), list: h.list.clone(), shuffle: true });
        }
    }

    // ---------- shelves ----------

    fn shelf(&mut self, n: usize, s: &Shelf, r: R, hh: f32, view: R, tint: &Tint) {
        let mut y = r.y;
        if !s.title.is_empty() {
            if !s.over.is_empty() { self.ui.g.text(&s.over.to_uppercase(), R::new(r.x, y + 1.0, r.w - 200.0, 14.0), T { track: 80.0, ..t(10.5, 700) }, tint.accent.a(0.9)); }
            self.ui.g.text(&s.title, R::new(r.x, y + 15.0, r.w - 210.0, 30.0), t(22.0, 700), WHITE);
            y += 56.0;
        }
        let grid = hh > 330.0 && matches!(s.row, Row::Cards(_));
        let key = id(("shelf", &self.go, n));
        let (at, max) = self.ui.scroll_at(key);
        if !grid && max > 1.0 {
            for (i, icon, on, d) in [(0, CARET_LEFT_BOLD, at > 1.0, -1.0), (1, CARET_RIGHT_BOLD, at < max - 1.0, 1.0)] {
                let b_r = R::new(r.r() - 74.0 + i as f32 * 40.0, r.y + 14.0, 34.0, 34.0);
                let b = if on { self.ui.button(id((key, i)), b_r) } else { Hit::default() };
                self.ui.g.fill(b_r.zoom(1.0 - 0.06 * b.p), 17.0, WHITE.a(if on { 0.07 + 0.08 * b.h } else { 0.03 }));
                self.ui.g.icon(icon, b_r, 13.0, WHITE.a(if on { 0.9 } else { 0.25 }));
                if b.click { self.ui.scroll_by(key, d * (r.w - 120.0)); }
            }
        }
        match &s.row {
            Row::Cards(cards) if grid => {
                let (cols, cell) = grid_of(r.w);
                for (i, c) in cards.iter().enumerate() {
                    let c_r = R::new(r.x + (i % cols) as f32 * (cell + 20.0), y + (i / cols) as f32 * (cell + 76.0), cell, cell);
                    if c_r.b() + 60.0 > view.y && c_r.y < view.b() { self.card(c, c_r, id((key, i)), tint); }
                }
            }
            Row::Cards(cards) => {
                let cell = CELL;
                // the strip runs past the text column on both sides, so covers leave under the window's edge
                let strip = R::new(view.x, y - 26.0, view.w, cell + 100.0);
                let off = self.ui.scroll(key, strip, r.x - view.x + cards.len() as f32 * (cell + 20.0) + 14.0, true);
                for (i, c) in cards.iter().enumerate() {
                    let c_r = R::new(r.x + i as f32 * (cell + 20.0) - off, y, cell, cell);
                    if c_r.r() > strip.x - 40.0 && c_r.x < strip.r() + 40.0 { self.card(c, c_r, id((key, i)), tint); }
                }
                self.ui.scroll_end(key);
            }
            Row::Tracks(tracks) => {
                let cw = ((r.w + 20.0) / (r.w / 340.0).floor().max(1.0) - 20.0).min(460.0);
                let strip = R::new(view.x, y - 4.0, view.w, 4.0 * 62.0 + 8.0);
                let off = self.ui.scroll(key, strip, r.x - view.x + tracks.len().div_ceil(4) as f32 * (cw + 20.0) + 14.0, true);
                for (i, tr) in tracks.iter().enumerate() {
                    let t_r = R::new(r.x + (i / 4) as f32 * (cw + 20.0) - off, y + (i % 4) as f32 * 62.0, cw, 58.0);
                    if t_r.r() > strip.x && t_r.x < strip.r() { self.quick(tr, t_r, id((key, i)), tint); }
                }
                self.ui.scroll_end(key);
            }
        }
    }

    fn card(&mut self, c: &Card, r: R, key: Id, tint: &Tint) {
        let whole = R::new(r.x, r.y, r.w, r.h + 52.0);
        let b = self.ui.button(key, whole);
        let round = c.kind == Kind::Artist;
        let z = r.zoom(1.0 + 0.028 * b.h - 0.03 * b.p);
        let rad = if round { z.w / 2.0 } else { 16.0 };
        self.halo(&c.art, z.off(0.0, 7.0), 0.30 + 0.55 * b.h);
        let pic = self.art(&c.art, z, rad, 1.0);
        self.ui.g.stroke(z, rad, WHITE.a(0.07 + 0.08 * b.h), 1.0);
        let playable = !c.list.is_empty() || !c.video.is_empty();
        if playable {
            // the play button arrives with a little bounce, in the cover's own colour
            let k = self.ui.spring(id((key, "pb")), b.over as u8 as f32, 0.30, 0.72);
            if k > 0.02 {
                let p = R::new(z.r() - 56.0, z.b() - 56.0 + 10.0 * (1.0 - k), 44.0, 44.0);
                let pb = self.ui.button(id((key, "play")), p);
                let col = pic.map_or(tint.accent, |p| p.look.accent);
                let pz = p.zoom((0.7 + 0.3 * k) * (1.0 + 0.06 * pb.h - 0.08 * pb.p));
                self.ui.g.shadow(pz.off(0.0, 4.0), 18.0, BLACK.a(0.5 * k.min(1.0)));
                self.ui.g.fill(pz, pz.w / 2.0, col.a(k.min(1.0)));
                self.ui.g.icon(PLAY_FILL, pz.off(1.0, 0.0), 18.0, C(0.05, 0.04, 0.06, k.min(1.0)));
                if pb.click { return self.play_card(c); }
            }
        }
        let (tx, al) = (R::new(r.x + 1.0, r.y + r.h + 11.0, r.w - 2.0, 20.0), if round { Align::Center } else { Align::Left });
        self.ui.g.text(&c.title, tx, T { align: al, ..t(14.0, 600) }, WHITE.a(0.95));
        self.ui.g.text(&c.sub, tx.off(0.0, 20.0), T { align: al, ..t(12.5, 400) }, WHITE.a(0.58));
        if b.click {
            if c.id.is_empty() { self.play_card(c) } else { self.visit(Go::Page { id: c.id.clone(), params: String::new() }) }
        }
    }

    fn is_on(&self, tr: &Track) -> bool { self.player.track.as_ref().is_some_and(|p| p.id == tr.id || !p.title.is_empty() && p.title == tr.title && p.by() == tr.by()) }

    /// Three bars that dance while the song plays and rest while it is paused.
    fn bars(&mut self, r: R, c: C) {
        let play = self.ui.ease(id("bars"), self.player.playing as u8 as f32, 0.3);
        if self.player.playing { self.ui.later(0.15); }
        for i in 0..3 {
            let wave = (self.ui.time * [7.3, 9.1, 6.2][i] + [0.0, 1.7, 3.1][i]).sin() as f32 * 0.5 + 0.5;
            let h = r.h * mix(0.22, 0.30 + 0.70 * wave, play);
            self.ui.g.fill(R::new(r.x + i as f32 * r.w * 0.38, r.b() - h, r.w * 0.24, h), 1.4, c);
        }
    }

    fn quick(&mut self, tr: &Track, r: R, key: Id, tint: &Tint) {
        let b = self.ui.button(key, r);
        let on = self.is_on(tr);
        self.ui.g.fill(r, 14.0, WHITE.a(0.075 * b.h + if on { 0.05 } else { 0.0 }));
        let a = R::new(r.x + 6.0, r.y + 5.0, 48.0, 48.0);
        self.art(&tr.art, a, 10.0, 1.0);
        self.over_art(a, 10.0, on, b.h, tint);
        let tx = R::new(a.r() + 13.0, r.y + 9.0, r.r() - a.r() - 24.0, 20.0);
        self.ui.g.text(&tr.title, tx, t(14.0, 600), if on { tint.accent } else { WHITE.a(0.95) });
        self.ui.g.text(&tr.by(), tx.off(0.0, 20.0), t(12.5, 400), WHITE.a(0.58));
        if b.click { if on { self.out.push(Do::Toggle) } else { self.out.push(Do::Play { video: tr.id.clone(), list: tr.list.clone(), shuffle: false }) } }
    }

    fn over_art(&mut self, a: R, rad: f32, on: bool, hover: f32, tint: &Tint) {
        let shade = if on { 0.55f32 } else { 0.0 }.max(0.55 * hover);
        self.ui.g.fill(a, rad, BLACK.a(shade));
        if hover > 0.02 {
            self.ui.g.icon(if on && self.player.playing { PAUSE_FILL } else { PLAY_FILL }, a, 19.0, WHITE.a(hover));
        }
        if on && hover < 0.98 { self.bars(a.mid(18.0), tint.accent.a(1.0 - hover)); }
    }

    fn track_row(&mut self, i: usize, tr: &Track, r: R, head: Option<&Head>, tint: &Tint) {
        let b = self.ui.button(id(("row", &self.go, i)), r);
        let on = self.is_on(tr);
        self.ui.g.fill(r, 14.0, WHITE.a(0.075 * b.h + if on { 0.05 } else { 0.0 }));
        let album = head.is_some_and(|h| h.kind == Kind::Album);
        let lead = R::new(r.x + 10.0, r.y + 6.0, 44.0, 44.0);
        if album {
            if on { self.bars(lead.mid(18.0), tint.accent.a(1.0 - b.h)); } else { self.ui.g.text(&(i + 1).to_string(), lead, t(14.0, 500).center(), WHITE.a(0.5 * (1.0 - b.h))); }
            self.ui.g.icon(if on && self.player.playing { PAUSE_FILL } else { PLAY_FILL }, lead, 17.0, WHITE.a(b.h));
        } else {
            self.art(&tr.art, lead, 9.0, 1.0);
            self.over_art(lead, 9.0, on, b.h, tint);
        }
        let right = r.r() - 70.0;
        let show_album = !album && !tr.album.name.is_empty() && r.w > 720.0;
        let mid = if show_album { r.x + (r.w - 80.0) * 0.62 } else { right };
        let tx = R::new(lead.r() + 14.0, r.y + 8.0, mid - lead.r() - 30.0, 20.0);
        self.ui.g.text(&tr.title, tx, t(14.5, 600), if on { tint.accent } else { WHITE.a(0.95) });
        self.ui.g.text(&tr.by(), tx.off(0.0, 20.0), t(12.5, 400), WHITE.a(0.58));
        if show_album { self.ui.g.text(&tr.album.name, R::new(mid, r.y, right - mid - 16.0, r.h), t(13.0, 400), WHITE.a(0.55)); }
        if tr.secs > 0 { self.ui.g.text(&clock(tr.secs as f32), R::new(right, r.y, 54.0, r.h), t(13.0, 500).right(), WHITE.a(0.5)); }
        if b.click {
            let list = head.map(|h| h.list.clone()).filter(|l| !l.is_empty()).unwrap_or(tr.list.clone());
            if on { self.out.push(Do::Toggle) } else { self.out.push(Do::Play { video: tr.id.clone(), list, shuffle: false }) }
        }
    }

    // ---------- the player ----------

    fn dock_rect(&self, all: R) -> R {
        let rail = if all.w >= 1160.0 { 232.0 } else { 80.0 };
        let w = (all.w - rail - 48.0).min(1080.0);
        R::new(rail + (all.w - rail - w) / 2.0, all.b() - 104.0, w, 84.0)
    }

    /// One player that is either the floating bar at the bottom (`up` = 0) or the whole window (`up` = 1).
    fn now(&mut self, all: R, dock: R, up: f32, tint: &Tint) {
        let Some(tr) = self.player.track.clone() else { return };
        let shut = 1.0 - up;
        // the bar
        if up < 0.99 {
            let d = dock.off(0.0, 60.0 * up);
            self.ui.cover(d);
            let a = (1.0 - up * 1.8).max(0.0);
            self.ui.g.shadow(d.off(0.0, 12.0), 46.0, BLACK.a(0.55 * a));
            self.ui.g.shadow(d.pad2(40.0, 6.0).off(0.0, 18.0), 60.0, tint.accent.a(0.26 * a));
            self.ui.g.fill(d, 26.0, tint.deep.mix(C(0.055, 0.05, 0.07, 1.0), 0.45).a(a));
            self.ui.g.glass(d, 26.0, 1.25 * a);
            if a > 0.05 { self.bar(&tr, d, a, tint); }
        }
        // the cover travels between the two
        let wide = all.w > 900.0;
        let side = if wide { (all.h * 0.50).min(all.w * 0.34) } else { (all.h * 0.40).min(all.w - 120.0) };
        let col = if wide { R::new(all.w * 0.07, 0.0, side, all.h) } else { R::new((all.w - side) / 2.0, 0.0, side, all.h) };
        let big = R::new(col.x, (all.h - side) / 2.0 - 96.0, side, side);
        let small = R::new(dock.x + 14.0, dock.y + 14.0, 56.0, 56.0);
        let breathe = self.ui.ease(id("breathe"), if self.player.playing { 1.0 } else { 0.94 }, 0.5);
        let c = small.mix(big.zoom(mix(1.0, breathe, up)), up);
        if up > 0.01 {
            self.ui.cover(all);
            self.halo(&tr.art, c.off(0.0, 14.0 * up), 0.95 * up);
        }
        self.art(&tr.art, c, mix(13.0, 26.0, up), 1.0);
        if up > 0.01 { self.stage(&tr, all, col, big, up, tint); }
        let hit = self.ui.button(id("cover"), c);
        if shut > 0.5 { self.ui.g.fill(c, 13.0, BLACK.a(0.45 * hit.h)); self.ui.g.icon(CARET_DOWN_BOLD, c, 18.0, WHITE.a(hit.h)); }
        if hit.click { self.open = !self.open; self.need_lyrics(); }
    }

    fn need_lyrics(&mut self) {
        let Some(tr) = &self.player.track else { return };
        if self.lyrics_for != tr.id {
            (self.lyrics_for, self.lyrics) = (tr.id.clone(), Lyrics::Loading);
            self.out.push(Do::Lyrics(tr.clone()));
        }
    }

    /// Play, pause and friends, centred on `c`.
    fn transport(&mut self, c: (f32, f32), k: f32, a: f32, tint: &Tint) {
        let p = &self.player;
        let (shuffle, repeat, playing, waiting) = (p.shuffle, p.repeat, p.playing, p.waiting);
        let small = [
            ("sh", SHUFFLE_BOLD, -112.0, shuffle, Do::Shuffle), ("pr", SKIP_BACK_FILL, -60.0, false, Do::Prev), ("nx", SKIP_FORWARD_FILL, 60.0, false, Do::Next),
            ("rp", if repeat == Repeat::One { REPEAT_ONCE_BOLD } else { REPEAT_BOLD }, 112.0, repeat != Repeat::Off, Do::Repeat),
        ];
        for (n, icon, dx, on, act) in small {
            let r = R::new(c.0 + dx * k - 20.0 * k, c.1 - 20.0 * k, 40.0 * k, 40.0 * k);
            let b = self.ui.button(id(("tr", n, (k * 10.0) as i32)), r);
            self.ui.g.fill(r, r.w / 2.0, WHITE.a(0.09 * b.h * a));
            let ink = if on { tint.accent } else { WHITE.a(0.72 + 0.28 * b.h) };
            self.ui.g.icon(icon, r, (if dx.abs() > 80.0 { 17.0 } else { 20.0 }) * k * (1.0 - 0.1 * b.p), ink.a(a));
            if on { self.ui.g.fill(R::new(r.cx() - 2.0, r.b() - 5.0 * k, 4.0, 4.0), 2.0, tint.accent.a(a)); }
            if b.click { self.out.push(act); }
        }
        let r = R::new(c.0 - 25.0 * k, c.1 - 25.0 * k, 50.0 * k, 50.0 * k);
        let b = self.ui.button(id(("tr", "pp", (k * 10.0) as i32)), r);
        let z = r.zoom(1.0 + 0.05 * b.h - 0.08 * b.p);
        self.ui.g.shadow(z.off(0.0, 4.0), 24.0, tint.accent.a((0.35 + 0.3 * b.h) * a));
        self.ui.g.fill(z, z.w / 2.0, tint.accent.mix(WHITE, 0.15 * b.h).a(a));
        let dark = C(0.05, 0.04, 0.06, 1.0);
        let to = self.ui.ease(id("ppicon"), playing as u8 as f32, 0.16);
        self.ui.g.icon(PLAY_FILL, z.off(1.5 * k, 0.0), 21.0 * k * (0.7 + 0.3 * (1.0 - to)), dark.a(a * (1.0 - to)));
        self.ui.g.icon(PAUSE_FILL, z, 21.0 * k * (0.7 + 0.3 * to), dark.a(a * to));
        if waiting && playing { // loading: a dot runs round the button; 25 steps a second are enough for it
            self.ui.later(0.04);
            let ang = self.ui.time as f32 * 5.0;
            self.ui.g.fill(R::new(z.cx() + ang.cos() * (z.w / 2.0 + 5.0) - 2.5, z.cy() + ang.sin() * (z.w / 2.0 + 5.0) - 2.5, 5.0, 5.0), 2.5, tint.accent.a(a));
        }
        if b.click {
            self.player.pos = self.player.now();
            (self.player.seen, self.player.playing) = (std::time::Instant::now(), !playing); // answers at once; the page confirms
            self.out.push(Do::Toggle);
        }
    }

    /// The position line. Grows under the mouse, follows a drag exactly, and seeks on release.
    fn scrub(&mut self, name: &str, r: R, a: f32, times: bool, tint: &Tint) {
        let secs = self.player.secs.max(0.001);
        let (hit, at) = self.ui.drag(id(("scrub", name)), r.pad2(0.0, -8.0));
        if let Some(f) = at.filter(|_| secs > 1.0) {
            self.seek = Some(f);
            if self.ui.released { self.seek_to(f * secs); self.seek = None; }
        }
        let f = self.seek.unwrap_or(self.player.now() / secs).clamp(0.0, 1.0);
        let h = 4.0 + 4.0 * hit.h;
        let line = R::new(r.x, r.cy() - h / 2.0, r.w, h);
        self.ui.g.fill(line, h / 2.0, WHITE.a(0.16 * a));
        let done = R::new(line.x, line.y, (line.w * f).max(h), h);
        self.ui.g.shadow(done, 12.0, tint.accent.a(0.45 * a));
        self.ui.g.grad(done, h / 2.0, tint.accent.mix(WHITE, 0.0).a(0.75 * a), tint.accent.mix(WHITE, 0.35).a(a), true);
        let k = 13.0 * hit.h.max(0.0);
        if k > 0.5 { self.ui.g.fill(R::new(done.r() - k / 2.0, r.cy() - k / 2.0, k, k), k / 2.0, WHITE.a(a)); }
        if times {
            let st = t(12.0, 500);
            self.ui.g.text(&clock(f * secs), R::new(r.x, r.b() + 4.0, 60.0, 16.0), st, WHITE.a(0.62 * a));
            self.ui.g.text(&clock(secs), R::new(r.r() - 60.0, r.b() + 4.0, 60.0, 16.0), st.right(), WHITE.a(0.62 * a));
        }
    }

    fn round(&mut self, n: &str, icon: &'static str, r: R, on: bool, a: f32, tint: &Tint) -> bool {
        let b = self.ui.button(id(("round", n)), r);
        self.ui.g.fill(r, r.w / 2.0, WHITE.a((0.10 * b.h + if on { 0.10 } else { 0.0 }) * a));
        self.ui.g.icon(icon, r, r.w * 0.48 * (1.0 - 0.1 * b.p), if on { tint.accent.a(a) } else { WHITE.a((0.7 + 0.3 * b.h) * a) });
        b.click
    }

    /// Artist names in one line; each one with a page of its own can be clicked.
    fn names(&mut self, key: &str, links: &[Link], r: R, st: T, c: C) {
        let mut x = r.x;
        for (i, l) in links.iter().enumerate() {
            let name = if i + 1 < links.len() { format!("{}, ", l.name) } else { l.name.clone() };
            let left = r.r() - x;
            if left < 12.0 { break }
            let w = self.ui.g.measure(&name, left, st).0;
            let n_r = R::new(x, r.y, w, r.h);
            let mut ink = c;
            if !l.id.is_empty() {
                let b = self.ui.button(id(("name", key, i)), n_r);
                ink = c.mix(WHITE.a(c.3.max(0.9)), b.h);
                let under = self.ui.g.measure(&l.name, left, st).0;
                self.ui.g.fill(R::new(x, r.cy() + st.size * 0.62, under, 1.0), 0.0, ink.a(b.h));
                if b.click { self.visit(Go::Page { id: l.id.clone(), params: String::new() }); }
            }
            self.ui.g.text(&name, R::new(x, r.y, left, r.h), st, ink);
            x += w;
        }
    }

    /// The heart: filled when the song is liked. The page's own like button does the work.
    fn heart(&mut self, key: &str, tr: &Track, r: R, a: f32, tint: &Tint) {
        let on = tr.liked == Some(true);
        let k = self.ui.spring(id(("heart", key)), on as u8 as f32, 0.3, 0.6);
        let b = self.ui.button(id(("like", key)), r);
        self.ui.g.fill(r, r.w / 2.0, WHITE.a(0.10 * b.h * a));
        let size = r.w * 0.5 * (1.0 + 0.16 * (k * (1.0 - k) * 4.0).max(0.0) - 0.1 * b.p);
        self.ui.g.icon(if on { HEART_FILL } else { HEART_BOLD }, r, size, if on { tint.accent } else { WHITE.a(0.7 + 0.3 * b.h) }.a(a));
        if b.click {
            if let Some(t) = &mut self.player.track { t.liked = Some(!on); }
            self.out.push(Do::Like);
        }
    }

    fn bar(&mut self, tr: &Track, d: R, a: f32, tint: &Tint) {
        let side = (d.w * 0.5 - 170.0).max(120.0);
        let tx = R::new(d.x + 84.0, d.y + 21.0, side - 84.0, 21.0);
        if self.player.ad {
            self.ui.g.text("Ad playing", tx, t(14.5, 700), tint.accent.a(a));
            self.ui.g.text("Your music continues right after", tx.off(0.0, 21.0), t(12.5, 400), WHITE.a(0.6 * a));
        } else {
            self.ui.g.text(&tr.title, tx, t(14.5, 700), WHITE.a(a));
            self.names("bar", &tr.artists, tx.off(0.0, 21.0), t(12.5, 400), WHITE.a(0.62 * a));
            self.heart("bar", tr, R::new(tx.r() + 6.0, d.cy() - 17.0, 34.0, 34.0), a, tint);
        }
        self.transport((d.cx(), d.y + 34.0), 0.84, a, tint);
        let line = (d.w * 0.34).clamp(180.0, 380.0);
        self.scrub("bar", R::new(d.cx() - line / 2.0, d.y + 64.0, line, 8.0), a, false, tint);
        let st = t(11.5, 500);
        self.ui.g.text(&clock(self.seek.map_or(self.player.now(), |f| f * self.player.secs)), R::new(d.cx() - line / 2.0 - 50.0, d.y + 60.0, 42.0, 16.0), st.right(), WHITE.a(0.55 * a));
        self.ui.g.text(&clock(self.player.secs), R::new(d.cx() + line / 2.0 + 8.0, d.y + 60.0, 42.0, 16.0), st, WHITE.a(0.55 * a));
        let mut x = d.r() - 20.0;
        if d.w > 760.0 {
            let v = R::new(x - 92.0, d.cy() - 4.0, 92.0, 8.0);
            let (hit, at) = self.ui.drag(id("volume"), v.pad2(-4.0, -10.0));
            if let Some(f) = at && (f - self.player.volume).abs() > 0.004 { self.set_volume(f); }
            let h = 4.0 + 2.0 * hit.h;
            self.ui.g.fill(R::new(v.x, v.cy() - h / 2.0, v.w, h), h / 2.0, WHITE.a(0.16 * a));
            self.ui.g.fill(R::new(v.x, v.cy() - h / 2.0, (v.w * self.player.volume).max(h), h), h / 2.0, WHITE.mix(tint.accent, hit.h).a(0.9 * a));
            let icon = if self.player.volume < 0.01 { SPEAKER_X_FILL } else if self.player.volume < 0.5 { SPEAKER_LOW_FILL } else { SPEAKER_HIGH_FILL };
            self.ui.g.icon(icon, R::new(v.x - 32.0, d.y, 22.0, d.h), 18.0, WHITE.a(0.7 * a));
            x = v.x - 44.0;
        }
        for (n, icon, side) in [("queue", QUEUE_BOLD, Side::Queue), ("lyrics", MICROPHONE_STAGE_BOLD, Side::Lyrics)] {
            x -= 38.0;
            if self.round(n, icon, R::new(x, d.cy() - 18.0, 36.0, 36.0), false, a, tint) {
                (self.side, self.open) = (side, true);
                self.need_lyrics();
            }
        }
    }

    /// The full-window player: cover and controls on the left, lyrics or the queue on the right.
    fn stage(&mut self, tr: &Track, all: R, col: R, big: R, up: f32, tint: &Tint) {
        let a = ((up - 0.45) / 0.55).clamp(0.0, 1.0);
        if a <= 0.0 { return }
        let lift = (1.0 - up) * 30.0;
        if self.round("shut", CARET_DOWN_BOLD, R::new(24.0, 18.0, 40.0, 40.0), false, a, tint) { self.open = false; }
        let y = big.b() + 34.0 + lift;
        // a long title takes two smaller lines instead of losing its end
        let long = self.ui.g.measure(&tr.title, 4000.0, t(28.0, 800)).0 > col.w;
        let st = if long { T { lh: 1.16, ..t(23.0, 800) }.lines(2) } else { t(28.0, 800) };
        let th = if long { self.ui.g.measure(&tr.title, col.w, st).1.max(30.0) } else { 38.0 };
        self.ui.g.text(&tr.title, R::new(col.x, y, col.w, th), st, WHITE.a(a));
        let y = y + th - 38.0;
        self.names("stage", &tr.artists, R::new(col.x, y + 40.0, col.w - 52.0, 24.0), t(16.0, 500), WHITE.a(0.72 * a));
        self.heart("stage", tr, R::new(col.r() - 42.0, y + 31.0, 42.0, 42.0), a, tint);
        self.scrub("stage", R::new(col.x, y + 84.0, col.w, 10.0), a, true, tint);
        self.transport((col.cx(), y + 156.0), 1.14, a, tint);
        if all.w <= 900.0 { return }

        let right = R::new(col.r() + all.w * 0.075, 0.0, all.w * 0.93 - col.r() - all.w * 0.075, all.h);
        let mut x = right.x;
        for (name, s) in [("Lyrics", Side::Lyrics), ("Up next", Side::Queue)] {
            let w = self.ui.g.measure(name, 200.0, t(14.0, 700)).0 + 34.0;
            let r = R::new(x, 22.0, w, 36.0);
            let b = self.ui.button(id(("tab", name)), r);
            let on = self.ui.ease(id(("tabon", name)), (self.side == s) as u8 as f32, 0.25);
            if on > 0.01 { self.ui.g.glass(r, 18.0, 1.8 * on * a); }
            self.ui.g.text(name, r, t(14.0, 700).center(), WHITE.a((0.55 + 0.45 * on.max(b.h * 0.6)) * a));
            if b.click { self.side = s; }
            x += w + 8.0;
        }
        let body = R::new(right.x, 78.0, right.w, all.h - 78.0);
        match self.side { Side::Lyrics => self.lyrics(body, a, tint), Side::Queue => self.queue(body, a, tint) }
    }

    fn lyrics(&mut self, r: R, a: f32, tint: &Tint) {
        self.need_lyrics();
        let now = self.player.now();
        match self.lyrics.clone() {
            Lyrics::Unknown | Lyrics::Loading => {
                let p = 0.5 + 0.5 * (self.ui.time * 2.6).sin() as f32;
                self.ui.later(0.05);
                for i in 0..6 { self.ui.g.fill(R::new(r.x, r.y + 60.0 + i as f32 * 58.0, r.w * [0.72, 0.55, 0.80, 0.46, 0.66, 0.38][i], 24.0), 12.0, WHITE.a((0.05 + 0.03 * p) * a)); }
            }
            Lyrics::None => {
                self.ui.g.text("No lyrics for this one", R::new(r.x, r.cy() - 60.0, r.w, 40.0), t(28.0, 700), WHITE.a(0.85 * a));
                self.ui.g.text("Just listen.", R::new(r.x, r.cy() - 18.0, r.w, 24.0), t(16.0, 400), WHITE.a(0.5 * a));
            }
            Lyrics::Plain(text) => {
                let key = id("plain");
                let st = T { lh: 1.62, ..t(21.0, 600) };
                let lines: Vec<&str> = text.lines().collect();
                let step = 36.0;
                let off = self.ui.scroll(key, r, lines.len() as f32 * step + 160.0, false);
                for (i, l) in lines.iter().enumerate() {
                    let y = r.y + 24.0 + i as f32 * step - off;
                    if y < r.y - step || y > r.b() { continue }
                    let edge = ((y - r.y) / 50.0).min((r.b() - 40.0 - y) / 90.0).clamp(0.0, 1.0);
                    self.ui.g.text(l.trim(), R::new(r.x, y, r.w - 20.0, step), st, WHITE.a(0.84 * a * edge));
                }
                self.ui.scroll_end(key);
            }
            Lyrics::Timed(lines) => {
                let key = id("timed");
                let on = line_at(&lines, now + 0.12);
                let st = T { lh: 1.22, ..t(30.0, 800) }.lines(3);
                let hs: Vec<f32> = lines.iter().map(|l| if l.text.is_empty() { 34.0 } else { self.ui.g.measure(&l.text, r.w - 40.0, st).1 + 24.0 }).collect();
                let len: f32 = hs.iter().sum();
                let top = r.h * 0.34;
                let off = self.ui.scroll(key, r, len + r.h, false);
                if self.ui.wheel.1 != 0.0 { self.follow = self.ui.time + 3.5; } // scrolled by hand: leave it alone for a moment
                if self.ui.time > self.follow { let y: f32 = hs[..on.unwrap_or(0)].iter().sum(); self.ui.scroll_to(key, y, false); }
                let mut y = r.y + top - off;
                for (i, l) in lines.iter().enumerate() {
                    let h = hs[i];
                    if y + h > r.y && y < r.b() {
                        let lit = self.ui.ease(id(("line", i)), (on == Some(i)) as u8 as f32, 0.35);
                        let far = (i as f32 - on.map_or(0.0, |x| x as f32)).abs();
                        let edge = ((y - r.y) / 70.0).min((r.b() - 30.0 - y) / 120.0).clamp(0.0, 1.0);
                        let l_r = R::new(r.x, y, r.w - 40.0, h - 24.0);
                        let b = self.ui.button(id(("sing", i)), R::new(r.x - 12.0, y - 8.0, r.w - 20.0, h - 8.0));
                        let c = WHITE.a(((0.46 - 0.045 * far).max(0.16) + 0.2 * b.h).min(0.8)).mix(WHITE, lit);
                        self.ui.g.text_scaled(&l.text, l_r, st, c.a(a * edge), mix(0.955, 1.0, lit));
                        if b.click { self.seek_to(l.at); self.follow = 0.0; }
                    }
                    y += h;
                }
                self.ui.scroll_end(key);
                let _ = tint;
            }
        }
    }

    fn queue(&mut self, r: R, a: f32, tint: &Tint) {
        let key = id("queue");
        let q = std::mem::take(&mut self.player.queue);
        let off = self.ui.scroll(key, R::new(r.x - 12.0, r.y, r.w + 12.0, r.h), q.len() as f32 * 60.0 + 60.0, false);
        for (i, tr) in q.iter().enumerate() {
            let row = R::new(r.x - 8.0, r.y + 8.0 + i as f32 * 60.0 - off, r.w, 56.0);
            if row.b() < r.y || row.y > r.b() { continue }
            let edge = ((row.y - r.y + 30.0) / 40.0).min((r.b() - row.y) / 90.0).clamp(0.0, 1.0) * a;
            let b = self.ui.button(id(("q", i)), row);
            let on = i == self.player.index;
            self.ui.g.fill(row, 14.0, WHITE.a((0.08 * b.h + if on { 0.07 } else { 0.0 }) * edge));
            let art = R::new(row.x + 8.0, row.y + 6.0, 44.0, 44.0);
            self.art(&tr.art, art, 9.0, edge);
            if edge > 0.6 { self.over_art(art, 9.0, on, b.h, tint); }
            let tx = R::new(art.r() + 13.0, row.y + 8.0, row.r() - art.r() - 90.0, 20.0);
            let past = if i < self.player.index { 0.55 } else { 1.0 };
            self.ui.g.text(&tr.title, tx, t(14.5, 600), if on { tint.accent } else { WHITE.a(0.95 * past) }.a(edge));
            self.ui.g.text(&tr.by(), tx.off(0.0, 20.0), t(12.5, 400), WHITE.a(0.58 * past * edge));
            self.ui.g.text(&clock(tr.secs as f32), R::new(row.r() - 72.0, row.y, 58.0, row.h), t(13.0, 500).right(), WHITE.a(0.5 * past * edge));
            if b.click { self.out.push(if on { Do::Toggle } else { Do::QueueTo(i) }); }
        }
        self.ui.scroll_end(key);
        self.player.queue = q;
    }

    // ---------- messages ----------

    fn notice(&mut self, all: R, tint: &Tint) {
        if self.still {
            let r = R::new(all.cx() - 210.0, all.h * 0.5 - 90.0, 420.0, 180.0);
            self.ui.cover(all);
            self.ui.g.fill(all, 0.0, BLACK.a(0.5));
            self.ui.g.shadow(r.off(0.0, 14.0), 60.0, BLACK.a(0.6));
            self.ui.g.fill(r, 26.0, tint.deep.mix(C(0.07, 0.07, 0.09, 1.0), 0.4));
            self.ui.g.glass(r, 26.0, 1.4);
            self.ui.g.text("Still listening?", R::new(r.x, r.y + 28.0, r.w, 32.0), t(24.0, 800).center(), WHITE);
            self.ui.g.text("YouTube Music paused because it has been a while.", R::new(r.x + 20.0, r.y + 64.0, r.w - 40.0, 22.0), t(14.0, 400).center(), WHITE.a(0.66));
            if self.pill(id("still"), R::new(r.cx() - 80.0, r.y + 108.0, 160.0, 46.0), "Keep playing", None, true, tint) { self.still = false; self.out.push(Do::Toggle); }
        }
        let Some((text, at)) = self.note.clone() else { return };
        let age = (self.ui.time - at) as f32;
        if age > 4.0 { self.note = None; return }
        self.ui.moving = true;
        let k = (age / 0.22).min((4.0 - age) / 0.4).clamp(0.0, 1.0);
        let w = self.ui.g.measure(&text, 600.0, t(14.0, 600)).0 + 44.0;
        let r = R::new(all.cx() - w / 2.0, all.b() - 168.0 + 10.0 * (1.0 - k), w, 42.0);
        self.ui.g.shadow(r.off(0.0, 6.0), 26.0, BLACK.a(0.5 * k));
        self.ui.g.fill(r, 21.0, C(0.10, 0.10, 0.12, 0.97 * k));
        self.ui.g.glass(r, 21.0, 1.3 * k);
        self.ui.g.text(&text, r, t(14.0, 600).center(), WHITE.a(0.95 * k));
    }
}

const CELL: f32 = 178.0;

fn grid_of(w: f32) -> (usize, f32) {
    let cols = ((w + 20.0) / (CELL + 20.0)).floor().max(2.0);
    (cols as usize, (w + 20.0) / cols - 20.0)
}

fn shelf_len(s: &Shelf, grid: bool, w: f32) -> f32 {
    let head = if s.title.is_empty() { 0.0 } else { 56.0 };
    head + match &s.row {
        Row::Cards(c) if grid => { let (cols, cell) = grid_of(w); (c.len().div_ceil(cols) as f32 * (cell + 76.0)).max(332.0 - head) }
        Row::Cards(_) => CELL + 62.0,
        Row::Tracks(t) => t.len().min(4) as f32 * 62.0,
    }
}

fn greeting() -> String {
    let h = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour;
    match h { 5..=11 => "Good morning", 12..=17 => "Good afternoon", 18..=22 => "Good evening", _ => "Up late" }.into()
}
