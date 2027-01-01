//! The screens. Everything is drawn here from `model` data; what the user asks for goes out through `out`.
use crate::{gfx::*, icons::*, model::*, pic::{PLAIN, Pic, Pics}, settings::{ACCENTS, BANDS, PRESETS, Settings}, ui::*, winrust::Look};
use std::{collections::{HashMap, HashSet}, rc::Rc, time::{Duration, Instant}};

#[derive(Clone, PartialEq, Debug)]
pub enum Status { Starting, SignedOut, Blocked, Down(String), Ready }

#[derive(Clone, Copy, PartialEq)]
pub enum WinAct {
    Min, Max, Close,
    /// The whole window instead of the small player.
    Full,
    /// The small player, only to show what was sent.
    Peek,
}

/// What a line of a menu does.
#[derive(Clone)]
enum Pick { Do(Do), Ask(&'static str, &'static str, String, About), Visit(Go), Copy(String), Sub(Vec<Entry>), /** Back to the menu this one came from. */ Up(Vec<Entry>) }

#[derive(Clone)]
struct Entry { icon: &'static str, text: String, pick: Pick, on: bool }

fn entry(icon: &'static str, text: impl Into<String>, pick: Pick) -> Entry { Entry { icon, text: text.into(), pick, on: false } }

/// A question with one line of text as its answer.
struct Ask { title: &'static str, button: &'static str, edit: Edit, about: About }
#[derive(Clone)]
enum About { /** A new playlist, with this song in it unless it is empty. */ NewList(String), Rename(String) }

struct Menu { at: (f32, f32), list: Vec<Entry>, born: f64, /** The song whose playlists are on their way. */ waits: String }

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
    /// Where the listener was before, and how far down.
    back: Vec<(Go, f32)>,
    ahead: Vec<(Go, f32)>,
    side: Side,
    find: Edit,
    asked: String,
    /// When to ask for suggestions: a moment after the last key.
    hints_at: Option<Instant>,
    /// Which line of an open menu or of the suggestions the keyboard is on, counted from 1, and whether Enter was pressed on it.
    pick: usize,
    take: bool,
    /// The song `lyrics` belongs to, or will once they are here.
    pub lyrics_for: String,
    follow: f64,
    wash: Option<Rc<Pic>>,
    wash_was: Option<Rc<Pic>>,
    wash_at: f64,
    /// What the soft background was last made from.
    soft: (usize, usize, f32, f32, u32),
    note: Option<(String, Instant)>,
    /// What the button under the mouse does, and since when the mouse is there.
    tip: Option<(String, R)>,
    tip_at: Option<(String, Instant)>,
    /// The song that was on in the last frame.
    was_on: String,
    /// The song the queue was last scrolled to.
    centred: Option<usize>,
    /// How loud it was before it was switched off.
    loud: f32,
    /// A right click beside an open menu closes it and counts once more for what is under it, this many frames later.
    right_in: u8,
    /// How long the settings page turned out.
    settings_len: f32,
    seek: Option<f32>,
    /// Where the maximize button is, for Windows' snap layouts.
    pub max_at: R,
    /// Drawn as the small player at the tray.
    pub mini: bool,
    pub settings: Settings,
    /// The colours of the owner's desktop if the app wears them, and whether there is a WinRust at all.
    pub look: Option<Look>,
    pub desk: bool,
    pub sleep: Sleep,
    menu: Option<Menu>,
    /// A song of the queue being taken somewhere else: where it came from, and how far down in the row the mouse holds it.
    carried: Option<(usize, f32)>,
    /// A newer version of the page on screen. It waits for the next visit, so nothing moves away under the mouse.
    fresh: Option<(Go, Rc<Page>)>,
    /// The rests of pages that are on their way, and which pages have to wait because that failed.
    asked_more: HashSet<(Go, String)>,
    hold: HashMap<Go, Instant>,
    /// The find box of a long list: its text, and which rows fit it (kept with the text and the length it was worked out for).
    sift: Edit,
    /// In a narrow window: lyrics or queue instead of the cover.
    list_over: bool,
    sifted: (String, usize, Vec<usize>),
    ask: Option<Ask>,
}

const TOP: f32 = 64.0;
/// How far the large player has come when its own words and buttons begin to show; until then the page below is still going.
const STAGE_FROM: f32 = 0.45;
const FIND: Id = 7;
const PAGE: Id = 9;
const SIFT: Id = 11;
const ASK: Id = 13;
/// The parts of the library.
const TABS: [(&str, &str); 5] = [("Playlists", "FEmusic_liked_playlists"), ("Songs", "FEmusic_liked_videos"), ("Albums", "FEmusic_liked_albums"), ("Artists", "FEmusic_library_corpus_track_artists"), ("Uploads", "FEmusic_library_privately_owned_tracks")];

#[derive(Clone, Copy)]
struct Tint { accent: C, /** What lies on the window: the bar, a menu. */ panel: C, /** What is typed into. */ well: C }

impl App {
    pub fn new(ui: Ui, pics: Pics, settings: Settings) -> App {
        App {
            ui, pics, player: Player::default(), status: Status::Starting, out: vec![], pages: HashMap::new(), hints: vec![], lyrics: Lyrics::Unknown, act: None,
            maximized: false, active: true, open: false, still: false, go: Go::Home, back: vec![], ahead: vec![], side: Side::Lyrics, find: Edit::default(), asked: String::new(), hints_at: None, pick: 0, take: false,
            lyrics_for: String::new(), follow: 0.0, wash: None, wash_was: None, wash_at: 0.0, soft: Default::default(), note: None, tip: None, tip_at: None, was_on: String::new(), centred: None, loud: 0.6, right_in: 0, settings_len: 1700.0, seek: None, max_at: R::default(),
            mini: false, settings, look: None, desk: false, sleep: Sleep::Off, menu: None, carried: None, fresh: None, asked_more: HashSet::new(), hold: HashMap::new(), sift: Edit::default(), list_over: false, sifted: Default::default(), ask: None,
        }
    }

    pub fn say(&mut self, text: &str) { self.note = Some((text.into(), Instant::now())); }

    /// Something lies on top that has to be answered or closed first.
    pub fn modal(&self) -> bool { self.menu.is_some() || self.ask.is_some() || self.still }

    pub fn visit(&mut self, go: Go) {
        if go != self.go {
            let at = self.ui.scroll_at(PAGE).0;
            self.back.push((std::mem::replace(&mut self.go, go), at));
            self.ahead.clear();
        }
        self.open = false;
        self.arrive();
    }

    /// The covers and colours belong to a graphics device that is gone.
    pub fn forget(&mut self) { (self.wash, self.wash_was) = (None, None); self.pics.forget(); }

    /// Nobody, or somebody else, is signed in now.
    pub fn leave(&mut self) {
        self.pages.clear();
        self.hints.clear();
        (self.fresh, self.menu, self.lyrics, self.open) = (None, None, Lyrics::Unknown, false);
        self.lyrics_for.clear();
    }

    /// Answers that were on their way will not come any more: nothing may go on waiting for them.
    pub fn stop_waiting(&mut self) {
        if matches!(self.lyrics, Lyrics::Loading) { (self.lyrics, self.lyrics_for) = (Lyrics::Unknown, String::new()); }
        if self.menu.as_ref().is_some_and(|m| !m.waits.is_empty()) { self.menu = None; }
    }

    /// A page has come, or its error.
    pub fn arrived(&mut self, go: Go, page: Load<Rc<Page>>) {
        // a day of wandering about: pages further back are fetched again when they are wanted
        if self.pages.len() > 24 { let here = self.go.clone(); self.pages.retain(|g, _| matches!(g, Go::Home | Go::Library) || *g == here || *g == go); }
        if matches!(self.pages.get(&go), Some(Load::Ready(_))) {
            let Load::Ready(p) = page else { return }; // what is there is better than an error
            let looked_at = go == self.go && !self.mini && (self.ui.mouse.0 >= 0.0 || self.ui.scroll_at(PAGE).0 > 1.0);
            if looked_at { self.fresh = Some((go, p)); } else { self.pages.insert(go, Load::Ready(p)); }
        } else { self.pages.insert(go, page); }
    }

    /// More rows of a page, or word that they did not come.
    pub fn arrived_more(&mut self, go: Go, mark: String, more: Option<Page>) {
        let Some(more) = more else { self.hold.insert(go.clone(), Instant::now() + Duration::from_secs(5)); self.asked_more.remove(&(go, mark)); return };
        // only if the page still ends where it did when this was asked for
        if let Some(Load::Ready(p)) = self.pages.get_mut(&go) && p.next == mark {
            let p = Rc::make_mut(p);
            // the rest of a grid belongs to that grid
            for s in more.shelves {
                match (p.shelves.last_mut().map(|l| &mut l.row), s.row) {
                    (Some(Row::Cards(have)), Row::Cards(new)) if s.title.is_empty() => have.extend(new),
                    (_, row) => p.shelves.push(Shelf { row, ..s }),
                }
            }
            p.tracks.extend(more.tracks);
            (p.next, p.rows_go_on) = (more.next, more.rows_go_on);
        }
        self.asked_more.remove(&(go, mark));
    }

    /// A song was taken out of the playlist on screen.
    pub fn taken_out(&mut self, t: &Track) {
        if let Some(Load::Ready(p)) = self.pages.get_mut(&self.go) { Rc::make_mut(p).tracks.retain(|x| x.id != t.id || x.entry != t.entry); }
        self.sifted = Default::default();
    }

    /// The heart of a song has changed: everywhere it is shown.
    pub fn liked(&mut self, id: &str, on: bool) {
        let set = |t: &mut Track| if t.id == id { t.liked = Some(on); };
        let p = &mut self.player;
        p.track.iter_mut().chain(&mut p.queue).chain(&mut p.plain).for_each(set);
        for p in self.pages.values_mut() {
            if let Load::Ready(p) = p {
                let p = Rc::make_mut(p);
                p.tracks.iter_mut().chain(p.shelves.iter_mut().flat_map(|s| if let Row::Tracks(t) = &mut s.row { t.as_mut_slice() } else { &mut [] })).for_each(set);
            }
        }
    }

    fn arrive(&mut self) {
        self.ui.scroll_to(PAGE, 0.0, true);
        self.ui.place(id("arrive"), 0.0);
        self.sift.set("");
        if let Some((go, p)) = self.fresh.take() { self.pages.insert(go, Load::Ready(p)); }
        self.want(self.go.clone());
    }

    fn want(&mut self, go: Go) {
        if go != Go::Settings && !matches!(self.pages.get(&go), Some(Load::Ready(_) | Load::Wait)) {
            self.pages.insert(go.clone(), Load::Wait);
            self.out.push(Do::Open(go));
        }
    }

    fn step(&mut self, forward: bool) {
        let (from, to) = if forward { (&mut self.ahead, &mut self.back) } else { (&mut self.back, &mut self.ahead) };
        if let Some((g, down)) = from.pop() {
            let at = self.ui.scroll_at(PAGE).0;
            to.push((std::mem::replace(&mut self.go, g), at));
            (self.open, self.menu) = (false, None);
            self.arrive();
            self.ui.scroll_to(PAGE, down, true);
            let q = if let Go::Search { q, .. } = &self.go { q.clone() } else { String::new() };
            self.find.set(&q);
            (self.asked, self.ui.focus) = (q, 0);
            self.hints.clear();
        }
    }

    /// A song by its id, if any page or the queue shows it.
    pub fn known(&self, id: &str) -> Option<Track> {
        let here = |t: &&Track| t.id == id;
        self.player.queue.iter().find(here).or_else(|| self.pages.values().find_map(|p| match p {
            Load::Ready(p) => p.tracks.iter().chain(p.shelves.iter().flat_map(|s| if let Row::Tracks(t) = &s.row { t.as_slice() } else { &[] })).find(here),
            _ => None,
        })).cloned().or_else(|| self.pages.values().find_map(|p| match p {
            Load::Ready(p) => p.shelves.iter().flat_map(|s| if let Row::Cards(c) = &s.row { c.as_slice() } else { &[] }).find(|c| c.kind == Kind::Song && c.video == id).map(song_of),
            _ => None,
        }))
    }

    pub fn wants_hints(&self, q: &str) -> bool { self.ui.focus == FIND && self.asked == q }

    /// Everything the page side needs once it is ready.
    pub fn ready(&mut self) {
        self.status = Status::Ready;
        self.pages.retain(|_, p| matches!(p, Load::Ready(_)));
        self.asked_more.clear();
        self.want(self.go.clone());
        // the pages kept from last time are on screen already; this brings them up to date
        for go in [Go::Home, Go::Library] { if !self.out.contains(&Do::Open(go.clone())) { self.out.push(Do::Open(go)); } }
    }

    fn play_card(&mut self, c: &Card) {
        self.out.push(Do::Play { video: c.video.clone(), list: c.list.clone(), shuffle: false });
    }

    // ---------- the frame ----------

    pub fn draw(&mut self) {
        self.tip = None;
        if !self.ui.down { self.seek = None; } // let go, here or somewhere else
        if self.right_in > 0 { self.right_in -= 1; self.ui.moving = true; if self.right_in == 0 { self.ui.right = true; } }
        self.keys();
        if let Some(t) = self.hints_at {
            let left = t.saturating_duration_since(Instant::now()).as_secs_f32();
            if left > 0.0 { self.ui.wake_in(left); } else { self.hints_at = None; self.out.push(Do::Suggest(self.asked.clone())); }
        }
        let (w, h) = (self.ui.g.w, self.ui.g.h);
        let all = R::new(0.0, 0.0, w, h);
        let art = self.player.track.as_ref().map_or(String::new(), |t| t.art.clone());
        let on = self.player.track.as_ref().map_or(String::new(), |t| t.id.clone());
        if on != self.was_on {
            // another song: nothing of the old one goes on
            (self.was_on, self.seek, self.follow) = (on, None, 0.0);
            self.ui.scroll_to(id("plain"), 0.0, true);
            if art.is_empty() && self.wash.is_some() { (self.wash_was, self.wash_at) = (self.wash.take(), self.ui.time); }
            if self.mini { self.note = None; }
        }
        let pic = self.pics.get(&self.ui, &art, 56.0); // the dock's own size: more is not needed for soft colours
        if let Some(p) = &pic && !self.wash.as_ref().is_some_and(|x| Rc::ptr_eq(x, p)) {
            let same = self.wash.as_ref().is_some_and(|x| x.look == p.look); // the same cover in another size
            if !same { (self.wash_was, self.wash_at) = (self.wash.take(), self.ui.time); }
            self.wash = Some(p.clone());
        }
        let look = self.wash.as_ref().map_or(PLAIN, |p| p.look);
        let ch = |ui: &mut Ui, k: &str, c: C| C(ui.drift(id((k, 0)), c.0, 0.7), ui.drift(id((k, 1)), c.1, 0.7), ui.drift(id((k, 2)), c.2, 0.7), 1.0);
        let accent = if self.settings.accent > 0 { chosen(self.settings.accent, self.light()) } else { self.look.map_or(look.accent, |l| l.accent) };
        let panel = self.look.map_or(look.deep.mix(C(0.07, 0.07, 0.09, 1.0), 0.5), |l| l.card);
        let well = match self.look { Some(l) if l.light => SNOW, Some(l) => l.bg.mix(BLACK, 0.35), None => C(0.05, 0.05, 0.07, 1.0) };
        let tint = Tint { accent: ch(&mut self.ui, "accent", accent), panel: ch(&mut self.ui, "panel", panel), well };
        wear(self.look.map_or(SNOW, |l| l.text), tint.accent.on_it());
        let up = self.ui.spring(id("open"), (self.open && self.player.track.is_some()) as u8 as f32, 0.44, 1.0);

        self.make_backdrop(all, if self.mini { 0.3 } else { up });
        self.backdrop();
        if self.mini { return self.small(all, &tint) }
        // the large player comes over the page: first the background closes over that, and only then there are words on it
        let closed = (up / STAGE_FROM).clamp(0.0, 1.0);
        if closed < 1.0 {
            let rail = if w >= 1160.0 { 232.0 } else { 80.0 };
            self.page(R::new(rail, 0.0, w - rail, h), &tint);
            self.backdrop_part(R::new(rail, 0.0, w - rail, TOP));
            self.rail(R::new(0.0, 0.0, rail, h), &tint);
            self.top(R::new(rail, 0.0, w - rail, TOP), &tint);
            if closed > 0.0 { self.ui.g.soft(closed); }
        }
        let dock = self.dock_rect(all);
        if self.player.track.is_some() {
            self.now(all, dock, up, &tint);
        }
        self.hints_box(all, &tint);
        self.notice(all, &tint);
        self.menu_box(all, &tint);
        self.ask_box(all, &tint);
        self.caption(w);
        self.tip_box(all);
    }

    /// Words for a button that has only an icon, once the mouse has rested on it for a moment.
    fn tip_box(&mut self, all: R) {
        let Some((text, r)) = self.tip.take().filter(|_| !self.ui.down && self.menu.is_none()) else { self.tip_at = None; return };
        if self.tip_at.as_ref().is_none_or(|t| t.0 != text) { self.tip_at = Some((text.clone(), Instant::now())); }
        let age = self.tip_at.as_ref().map_or(0.0, |t| t.1.elapsed().as_secs_f32());
        if age < 0.45 { return self.ui.wake_in(0.46 - age) }
        let k = if self.ui.calm { 1.0 } else { ((age - 0.45) / 0.12).min(1.0) };
        if k < 1.0 { self.ui.moving = true; }
        let st = t(12.5, 600);
        let w = self.ui.g.measure(&text, 260.0, st).0 + 22.0;
        let b = if r.r() < 84.0 && r.w > 40.0 { R::new(r.r() + 8.0, r.cy() - 14.0, w, 28.0) } else { R::new((r.cx() - w / 2.0).clamp(6.0, (all.w - w - 6.0).max(6.0)), if r.y > all.h * 0.4 { r.y - 36.0 } else { r.b() + 8.0 }, w, 28.0) };
        self.ui.g.shadow(b.off(0.0, 3.0), 14.0, BLACK.a(0.5 * k));
        self.ui.g.fill(b, 9.0, C(0.12, 0.12, 0.14, 0.97 * k));
        self.ui.g.text(&text, b, st.center(), SNOW.a(0.92 * k));
    }

    /// The colour of a button that belongs to a cover: the cover's own, unless a theme is on.
    fn lit(&self, pic: Option<&Rc<Pic>>, tint: &Tint) -> C { pic.filter(|_| self.look.is_none() && self.settings.accent == 0).map_or(tint.accent, |p| p.look.accent) }

    fn light(&self) -> bool { self.look.is_some_and(|l| l.light) }

    /// The text field that has the keyboard.
    fn field(&mut self) -> Option<&mut Edit> {
        match self.ui.focus { FIND => Some(&mut self.find), SIFT => Some(&mut self.sift), ASK => self.ask.as_mut().map(|a| &mut a.edit), _ => None }
    }

    fn keys(&mut self) {
        for p in self.ui.keys.clone() {
            let typing = self.field().is_some();
            let lines = if let Some(m) = &self.menu { m.list.len() } else if self.ui.focus == FIND { self.hints.len() } else { 0 };
            let walk = match p.key { Key::Down => Some(self.pick % lines.max(1) + 1), Key::Up => Some(if self.pick < 2 { lines } else { self.pick - 1 }), _ => None }.filter(|_| lines > 0);
            match (p.key, typing) {
                (Key::Char('k' | 'f'), _) if p.ctrl && !self.mini => { (self.open, self.menu, self.ask, self.still) = (false, None, None, false); self.ui.focus = FIND; self.find.all(); }
                // what lies on top takes the keys
                (Key::Esc, _) if self.menu.is_some() => self.menu = None,
                (Key::Enter | Key::Space, _) if self.menu.is_some() => self.take = self.pick > 0,
                (_, _) if self.menu.is_some() => if let Some(n) = walk { self.pick = n; },
                (Key::Esc, _) if self.ask.is_some() => (self.ask, self.ui.focus) = (None, 0),
                (_, false) if self.ask.is_some() => {}
                (Key::Esc, _) if self.still => self.still = false,
                (Key::Enter | Key::Space, _) if self.still => self.keep_playing(),
                (_, _) if self.still => {}
                (Key::Left | Key::Right, _) if p.alt => if !self.mini { self.step(p.key == Key::Right) },
                (Key::Again, _) => { let go = self.go.clone(); if go != Go::Settings { self.pages.remove(&go); self.want(go); } }
                (Key::Esc, _) if self.mini => self.act = Some(WinAct::Close),
                (Key::Esc, true) => { if self.ui.focus == SIFT { self.sift.set(""); } self.ui.focus = 0; self.hints.clear(); }
                (Key::Esc, false) => self.open = false,
                (Key::Up | Key::Down, true) if walk.is_some() => self.pick = walk.unwrap_or(0),
                (Key::Enter, true) => match self.ui.focus { FIND => { let h = self.hints.get(self.pick.wrapping_sub(1)).cloned(); self.search(h) } ASK => self.ask_done(), _ => {} },
                (k, true) => {
                    let paste = if k == Key::Char('v') && p.ctrl { crate::clip::get() } else { None };
                    let Some(f) = self.field() else { continue };
                    match k {
                        Key::Char('a') if p.ctrl => f.all(),
                        Key::Char(c @ ('c' | 'x')) if p.ctrl => {
                            let r = f.range();
                            if !r.is_empty() { crate::clip::set(&f.s[r]); if c == 'x' { f.put(""); } }
                        }
                        Key::Char('v') => if let Some(t) = paste { f.put(&t); },
                        Key::Type(c) => f.put(c.encode_utf8(&mut [0; 4])),
                        _ => { f.key(p); }
                    }
                }
                (Key::Space, false) => self.out.push(Do::Toggle),
                (Key::Left | Key::Right, false) if p.ctrl => self.out.push(if p.key == Key::Right { Do::Next } else { Do::Prev }),
                (Key::Left | Key::Right, false) => { let t = self.player.now() + if p.key == Key::Right { 5.0 } else { -5.0 }; self.seek_to(t); }
                (Key::Up | Key::Down, false) if p.ctrl || self.mini => {
                    self.set_volume(((self.player.volume + if p.key == Key::Up { 0.05 } else { -0.05 }) * 20.0).round() / 20.0);
                    self.say(&format!("Volume {:.0} %", self.player.volume * 100.0));
                }
                (Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End, false) if !self.mini => {
                    // whatever fills the window: the page, the lyrics or the queue
                    let list = match (self.open, self.side, &self.lyrics) { (false, ..) => PAGE, (_, Side::Queue, _) => id("queue"), (_, _, Lyrics::Timed(_)) => id("timed"), _ => id("plain") };
                    self.follow = self.ui.clock + 3.5;
                    let far = self.ui.g.h * 0.8;
                    self.ui.scroll_by(list, match p.key { Key::Up => -90.0, Key::Down => 90.0, Key::PageUp => -far, Key::PageDown => far, Key::Home => -1e7, _ => 1e7 });
                }
                _ => {}
            }
        }
        if self.ui.focus == FIND && self.find.s != self.asked {
            (self.asked, self.pick) = (self.find.s.clone(), 0);
            if self.asked.trim().is_empty() { self.hints.clear(); self.hints_at = None; } else { self.hints_at = Some(Instant::now() + Duration::from_millis(130)); }
        }
    }

    /// The answer to "Still listening?".
    fn keep_playing(&mut self) {
        self.still = false;
        if !self.player.playing { self.out.push(Do::Toggle); }
    }

    fn search(&mut self, text: Option<String>) {
        if let Some(t) = text { self.find.set(&t); }
        let q = self.find.s.trim().to_string();
        if q.is_empty() { return }
        (self.asked, self.ui.focus, self.hints_at, self.pick) = (self.find.s.clone(), 0, None, 0);
        self.hints.clear();
        if let Some(l) = crate::api::link(&q) {
            self.find.set("");
            self.asked.clear();
            return match l { Ok(video) => self.out.push(Do::Play { video, list: String::new(), shuffle: false }), Err(go) => self.visit(go) };
        }
        self.visit(Go::Search { q, params: String::new() });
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

    /// The loudness: a click on the speaker switches the sound off and on, the line is dragged, and the wheel works over both.
    fn loudness(&mut self, key: &str, v: R, a: f32, tint: &Tint) {
        let speaker = R::new(v.x - 38.0, v.cy() - 15.0, 30.0, 30.0);
        let b = self.ui.button(id(("mute", key)), speaker);
        let (hit, at) = self.ui.drag(id(("volume", key)), v.pad2(-4.0, -10.0));
        let now = self.player.volume;
        if let Some(f) = at && f != now && ((f - now).abs() > 0.004 || f == 0.0 || f == 1.0) { self.set_volume(f); }
        if (hit.over || b.over) && self.ui.wheel.1 != 0.0 { self.set_volume(now - self.ui.wheel.1 / 116.0 * 0.05); }
        if b.click { if now > 0.004 { self.loud = now; self.set_volume(0.0); } else { self.set_volume(self.loud); } }
        if b.over { self.tip = Some((if now > 0.004 { "Sound off" } else { "Sound on" }.into(), speaker)); }
        let h = 4.0 + 2.0 * hit.h;
        let on = R::new(v.x, v.cy() - h / 2.0, (v.w * self.player.volume).max(h), h);
        self.ui.g.fill(R::new(v.x, on.y, v.w, h), h / 2.0, WHITE.a(0.16 * a));
        self.ui.g.fill(on, h / 2.0, WHITE.mix(tint.accent, hit.h).a(0.9 * a));
        let k = 12.0 * hit.h;
        if k > 0.5 { self.ui.g.fill(R::new(v.x + v.w * self.player.volume - k / 2.0, v.cy() - k / 2.0, k, k), k / 2.0, WHITE.a(a)); }
        let icon = if self.player.volume < 0.01 { SPEAKER_X_FILL } else if self.player.volume < 0.5 { SPEAKER_LOW_FILL } else { SPEAKER_HIGH_FILL };
        self.ui.g.fill(speaker, 15.0, WHITE.a(0.10 * b.h * a));
        self.ui.g.icon(icon, speaker, 18.0, WHITE.a((0.7 + 0.3 * b.h) * a));
    }

    // ---------- background ----------

    fn backdrop(&mut self) {
        self.ui.g.soft(1.0);
        self.ui.g.grain(R::new(0.0, 0.0, self.ui.g.w, self.ui.g.h));
    }

    /// The cover's colours, washed out over the whole window. First thing in a frame.
    fn make_backdrop(&mut self, all: R, up: f32) {
        let t = if self.ui.calm { 1.0 } else { ((self.ui.time - self.wash_at) / 1.1).clamp(0.0, 1.0) as f32 };
        if t < 1.0 { self.ui.later(1.0 / 30.0); } else { self.wash_was = None; }
        let t = t * t * (3.0 - 2.0 * t);
        // a theme brings its own ground; the cover only breathes on it
        let (ground, dark, strong) = self.look.map_or((C(0.035, 0.034, 0.045, 1.0), C(0.030, 0.028, 0.040, 1.0), 1.0), |l| (l.bg, l.bg, if l.light { 0.15 } else { 0.28 }));
        let is = (self.wash.as_ref().map_or(0, |p| Rc::as_ptr(p) as usize), self.wash_was.as_ref().map_or(0, |p| Rc::as_ptr(p) as usize), t, up, ground.key());
        if self.soft == is && self.ui.g.has_soft() { return }
        self.soft = is;
        let (old, new) = (self.wash_was.clone(), self.wash.clone());
        let _ = self.ui.g.make_soft(|g| {
        g.fill(all, 0.0, ground);
        let wide = all.w.hypot(all.h) * 1.62; // still covers every corner once turned and shifted
        let r = R::new(all.cx() - wide / 2.0, all.cy() - wide / 2.0, wide, wide);
        for (p, a) in [(old, (1.0 - t) * strong), (new, t * strong)] {
            let Some(w) = p.as_ref().and_then(|p| p.wash(g)) else { continue };
            g.wash_turned(w, r, 18.0, a);
            g.wash_turned(w, r.off(all.w * 0.22, -all.h * 0.16), 152.0, a * 0.5);
        }
        g.grad(all, 0.0, dark.a(mix(0.40, 0.18, up)), dark.a(mix(0.80, 0.62, up)), false);
        });
    }

    /// The same background again, only inside `part`: a bar that hides what scrolls under it without a visible seam.
    fn backdrop_part(&mut self, part: R) {
        self.ui.g.clip(part);
        self.backdrop();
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
            let ink = if act == WinAct::Close { ink.mix(SNOW, b.h) } else { ink };
            self.ui.g.icon(icon, r, 12.5, ink);
            if b.click { self.act = Some(act); }
        }
    }

    // ---------- left rail ----------

    fn rail(&mut self, r: R, tint: &Tint) {
        self.backdrop_part(r);
        let wide = r.w > 120.0;
        self.ui.g.fill(r, 0.0, BLACK.a(if self.light() { 0.03 } else { 0.16 }));
        // the mark: a lit ring with its glow
        let m = R::new(r.x + if wide { 24.0 } else { 26.0 }, 19.0, 28.0, 28.0);
        self.ui.g.shadow(m.pad(3.0), 16.0, tint.accent.a(0.75));
        self.ui.g.fill(m, 14.0, tint.accent);
        self.ui.g.fill(m.pad(9.0), 5.0, COAL);
        if wide { self.ui.g.text("RustTube", R::new(m.r() + 11.0, m.y, 140.0, m.h), t(17.0, 700), WHITE); }

        let mut y = 78.0;
        for (go, on, off, name) in [(Go::Home, HOUSE_FILL, HOUSE_BOLD, "Home"), (Go::Explore, COMPASS_FILL, COMPASS_BOLD, "Explore"), (Go::Library, VINYL_RECORD_FILL, VINYL_RECORD_BOLD, "Library"), (Go::History, CLOCK_COUNTER_CLOCKWISE_BOLD, CLOCK_COUNTER_CLOCKWISE_BOLD, "History")] {
            let b_r = R::new(r.x + 12.0, y, r.w - 24.0, if wide { 42.0 } else { 56.0 });
            let b = self.ui.button(id(("nav", name)), b_r);
            let here = self.go == go || go == Go::Home && matches!(&self.go, Go::Page { id, .. } if id == "FEmusic_home") || go == Go::Library && matches!(&self.go, Go::Page { id, .. } if TABS.iter().any(|t| t.1 == id));
            let lit = self.ui.ease(id(("navon", name)), here as u8 as f32, 0.28);
            self.ui.g.fill(b_r, 13.0, WHITE.a((0.055 * b.h + 0.06 * b.p) * (1.0 - lit)));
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
        let view = R::new(r.x, y, r.w, (r.h - y - 12.0).max(0.0));
        let list = id("raillist");
        let off = self.ui.scroll(list, view, cards.len() as f32 * 52.0, false);
        for (i, c) in cards.iter().enumerate() {
            let c_r = R::new(r.x + 12.0, y + i as f32 * 52.0 - off, r.w - 24.0, 48.0);
            if c_r.b() < view.y || c_r.y > view.b() { continue }
            let b = self.ui.button(id(("lib", i, &c.id)), c_r);
            let here = matches!(&self.go, Go::Page { id, .. } if *id == c.id);
            self.ui.g.fill(c_r, 12.0, WHITE.a(0.07 * b.h + 0.05 * b.p + if here { 0.08 } else { 0.0 }));
            if b.over && !wide { self.tip = Some((c.title.clone(), c_r)); }
            let a = R::new(if wide { c_r.x + 6.0 } else { c_r.cx() - 19.0 }, c_r.y + 5.0, 38.0, 38.0);
            self.art(&c.art, a, if c.kind == Kind::Artist { 19.0 } else { 9.0 }, 1.0);
            if wide {
                self.ui.g.text(&c.title, R::new(a.r() + 11.0, c_r.y + 6.0, c_r.r() - a.r() - 18.0, 19.0), t(13.0, 600), WHITE.a(0.90));
                self.ui.g.text(&c.sub, R::new(a.r() + 11.0, c_r.y + 24.0, c_r.r() - a.r() - 18.0, 17.0), t(11.5, 400), WHITE.a(0.55));
            }
            if b.click { self.visit(Go::Page { id: c.id.clone(), params: String::new() }); }
            if b.menu { self.card_menu(c); }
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
        if self.round("gear", GEAR_SIX_BOLD, R::new(r.r() - 138.0 - 46.0, 15.0, 36.0, 36.0), self.go == Go::Settings, 1.0, tint) { self.visit(Go::Settings); }
        let f = R::new(x + 6.0, 13.0, (r.r() - x - 204.0).clamp(160.0, 460.0), 40.0);
        let on = self.ui.focus == FIND;
        let lit = self.ui.ease(id("findlit"), on as u8 as f32, 0.24);
        self.ui.g.shadow(f, 22.0, tint.accent.a(0.30 * lit));
        self.ui.g.fill(f, 20.0, tint.well.a(0.5 + 0.3 * lit));
        self.ui.g.glass(f, 20.0, 1.1);
        self.ui.g.stroke(f, 20.0, tint.accent.a(0.65 * lit), 1.4);
        self.ui.g.icon(MAGNIFYING_GLASS_BOLD, R::new(f.x + 14.0, f.y, 18.0, f.h), 16.0, WHITE.a(0.55).mix(tint.accent, lit));
        // the whole pill is the field, not only its text
        if self.ui.claim(id("findpill"), f) { self.ui.cursor = Cursor::Text; if self.ui.pressed { self.ui.focus = FIND; self.find.all(); } }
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
        // the press on a line takes the focus away before the line can answer
        let show = (self.ui.focus == FIND || self.ui.pressed && self.ui.had == FIND) && !self.hints.is_empty();
        let k = self.ui.ease(id("hints"), show as u8 as f32, 0.2);
        if k < 0.01 || self.hints.is_empty() { return }
        let rail = if all.w >= 1160.0 { 232.0 } else { 80.0 };
        let r = R::new(rail + 118.0, 60.0 - 6.0 * (1.0 - k), (all.w - rail - 316.0).clamp(160.0, 460.0), self.hints.len() as f32 * 38.0 + 12.0);
        self.ui.cover(r);
        self.ui.g.shadow(r.off(0.0, 8.0), 34.0, BLACK.a(0.6 * k));
        self.ui.g.fill(r, 18.0, tint.panel.a(k));
        self.ui.g.glass(r, 18.0, k);
        for (i, h) in self.hints.clone().into_iter().enumerate() {
            let row = R::new(r.x + 6.0, r.y + 6.0 + i as f32 * 38.0, r.w - 12.0, 38.0);
            let b = self.ui.button(id(("hint", i)), row);
            self.ui.g.fill(row, 12.0, WHITE.a(0.09 * b.h.max((self.pick == i + 1) as u8 as f32) * k));
            self.ui.g.icon(MAGNIFYING_GLASS_BOLD, R::new(row.x + 10.0, row.y, 14.0, row.h), 13.0, WHITE.a(0.4 * k));
            self.ui.g.text(&h, R::new(row.x + 36.0, row.y, row.w - 46.0, row.h), t(14.0, 500), WHITE.a(0.92 * k));
            if self.ui.pressed && b.over { self.search(Some(h)); return } // on press: the field would lose the focus first
        }
    }

    // ---------- pictures ----------

    /// A cover, or a quiet placeholder until it is here.
    fn art(&mut self, url: &str, r: R, rad: f32, alpha: f32) -> Option<Rc<Pic>> { self.art_for(url, r.w, r, rad, alpha) }

    /// The same for one that is on its way to another size: made for the `side` it will have there, or every step would fetch its own.
    fn art_for(&mut self, url: &str, side: f32, r: R, rad: f32, alpha: f32) -> Option<Rc<Pic>> {
        let p = self.pics.get(&self.ui, url, side);
        let a = p.as_ref().map_or(0.0, |p| p.fade(&mut self.ui)) * alpha;
        if a < 0.99 { self.ui.g.fill(r, rad, WHITE.a(0.06 * alpha)); }
        if url.is_empty() { self.ui.g.icon(MUSIC_NOTES_FILL, r, r.w.min(r.h) * 0.36, WHITE.a(0.22 * alpha)); }
        if let Some(p) = &p { self.ui.g.image(&p.full, r, rad, a); }
        p
    }

    /// The light a cover throws behind itself.
    fn halo(&mut self, url: &str, r: R, alpha: f32) { self.halo_for(url, r.w, r, alpha) }

    fn halo_for(&mut self, url: &str, side: f32, r: R, alpha: f32) {
        if alpha < 0.01 { return }
        if let Some(p) = self.pics.get(&self.ui, url, side) {
            let a = alpha * p.fade(&mut self.ui);
            let k = 44.0 / 24.0; // the glow picture is the cover plus its margin
            if let Some(x) = p.glow(&self.ui.g) { self.ui.g.glow(x, R::new(r.cx() - r.w * k / 2.0, r.cy() - r.h * k / 2.0, r.w * k, r.h * k), a); }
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
        if self.go == Go::Settings { return self.settings_page(inner, R::new(r.x, TOP, r.w, r.h - TOP), tint) }
        let page = match page {
            Ok(p) => p,
            Err(e) => return self.waiting(inner, e, tint),
        };
        let rise = self.ui.spring(id("arrive"), 1.0, 0.5, 1.0);
        let tail = if self.player.track.is_some() { 132.0 } else { 40.0 };
        let view = R::new(r.x, TOP, r.w, r.h - TOP);
        let rows = self.fitting(&page);
        let chips = self.chips_of(&page);
        let len = self.page_len(&page, inner.w) - (page.tracks.len() - rows.len()) as f32 * 58.0 + tail;
        let off = self.ui.scroll(PAGE, view, len, false);
        let mut y = TOP - off + (1.0 - rise) * 26.0;
        let seen = |y: f32, h: f32| y + h > TOP - 60.0 && y < view.b() + 60.0;
        if matches!(self.go, Go::Search { .. }) && page.shelves.is_empty() && page.tracks.is_empty() {
            self.ui.g.icon(MUSIC_NOTES_FILL, R::new(inner.x, inner.cy() - 100.0, inner.w, 60.0), 46.0, tint.accent);
            self.ui.g.text("Nothing found", R::new(inner.x, inner.cy() - 26.0, inner.w, 34.0), t(24.0, 700).center(), WHITE);
            self.ui.g.text("Try fewer words, or another spelling.", R::new(inner.x, inner.cy() + 10.0, inner.w, 22.0), t(14.0, 400).center(), WHITE.a(0.6));
        }

        if let Some(h) = &page.head {
            let hh = self.head_len(h, inner.w);
            if seen(y, hh) {
                self.head(h, R::new(inner.x, y, inner.w, hh), &page, tint);
                // as long as it leaves rows out it has to be there
                if h.kind != Kind::Artist && page.tracks.len() > 8 && inner.w > 880.0 || !self.sift.s.is_empty() || self.ui.focus == SIFT { self.sift_box(R::new(inner.r() - 236.0, y + hh - 78.0, 236.0, 40.0), tint); }
            }
            y += hh + 18.0;
        } else {
            let title = self.title();
            if !title.is_empty() {
                if seen(y, 74.0) {
                    self.ui.g.text(&title, R::new(inner.x, y + 14.0, inner.w, 52.0), t(38.0, 800), WHITE);
                    let lists = self.go == Go::Library || matches!(&self.go, Go::Page { id, .. } if id == TABS[0].1);
                    if lists && self.pill(id("newlist"), R::new(inner.r() - 160.0, y + 20.0, 160.0, 40.0), "New playlist", Some(PLUS_BOLD), false, tint) { self.start_ask("New playlist", "Create", "", About::NewList(String::new())); }
                }
                y += 78.0;
            }
        }
        if !chips.is_empty() {
            if seen(y, CHIPS) { self.chips(&chips, R::new(inner.x, y + 2.0, inner.w, 34.0), view, tint); }
            y += CHIPS;
        }
        // an album or playlist is its songs; anything else on its page comes after them
        for i in rows {
            let tr = &page.tracks[i];
            if seen(y, 58.0) { self.track_row(i, tr, R::new(inner.x - 10.0, y, inner.w + 20.0, 56.0), &page, tint); }
            y += 58.0;
        }
        if !page.tracks.is_empty() && !page.shelves.is_empty() { y += 30.0; }
        let (skip, lead) = self.lead(&page);
        if skip > 0 {
            if seen(y, lead) { self.top_hit(&page, R::new(inner.x, y, inner.w, lead), tint); }
            y += lead + 26.0;
        }
        for (i, s) in page.shelves.iter().enumerate().skip(skip) {
            let hh = shelf_len(s, self.grid(&page), inner.w);
            if seen(y, hh) { self.shelf(i, s, R::new(inner.x, y, inner.w, hh), hh, view, tint); }
            y += hh + 26.0;
        }
        self.ui.scroll_end(PAGE);
        let (at, max) = self.ui.scroll_at(PAGE);
        let more = (self.go.clone(), page.next.clone());
        let wait = self.hold.get(&self.go).map_or(0.0, |t| t.saturating_duration_since(Instant::now()).as_secs_f32());
        if wait > 0.0 { self.ui.wake_in(wait); }
        else if !page.next.is_empty() && max - at < 900.0 && !self.asked_more.contains(&more) {
            self.asked_more.insert(more.clone());
            self.out.push(Do::More(more.0, more.1));
        }
    }

    /// The big words at the top of a page that has no picture of its own.
    fn title(&self) -> String {
        match &self.go {
            Go::Home => greeting(), Go::Explore => "Explore".into(), Go::Library => "Your library".into(), Go::History => "History".into(), Go::Settings => "Settings".into(),
            Go::Search { q, .. } => format!("\u{201C}{q}\u{201D}"),
            Go::Page { id, .. } => if id == "FEmusic_home" { greeting() } else if TABS.iter().any(|t| t.1 == id) { "Your library".into() } else { String::new() },
        }
    }

    /// The filters of a page; the library's are the same on all its parts.
    fn chips_of(&self, p: &Page) -> Vec<Chip> {
        let on = match &self.go { Go::Library => "", Go::Page { id, .. } if TABS.iter().any(|t| t.1 == id) => id, _ => return p.chips.clone() };
        TABS.iter().map(|(label, id)| Chip { label: label.to_string(), go: Go::Page { id: id.to_string(), params: String::new() }, on: *id == on }).collect()
    }

    /// The rows of a list that fit what is in its find box: all of them while it is empty.
    fn fitting(&mut self, p: &Page) -> Vec<usize> {
        let q = self.sift.s.trim().to_lowercase();
        if q.is_empty() { return (0..p.tracks.len()).collect() }
        if (&self.sifted.0, self.sifted.1) != (&q, p.tracks.len()) {
            let fits = |t: &Track| [&t.title, &t.by(), &t.album.name].iter().any(|s| s.to_lowercase().contains(&q));
            let rows = p.tracks.iter().enumerate().filter(|(_, t)| fits(t)).map(|(i, _)| i).collect();
            self.sifted = (q, p.tracks.len(), rows);
        }
        self.sifted.2.clone()
    }

    fn sift_box(&mut self, r: R, tint: &Tint) {
        let lit = self.ui.ease(id("siftlit"), (self.ui.focus == SIFT) as u8 as f32, 0.24);
        self.ui.g.fill(r, 20.0, tint.well.a(0.35 + 0.3 * lit));
        self.ui.g.glass(r, 20.0, 1.0);
        self.ui.g.stroke(r, 20.0, tint.accent.a(0.65 * lit), 1.4);
        self.ui.g.icon(MAGNIFYING_GLASS_BOLD, R::new(r.x + 14.0, r.y, 16.0, r.h), 14.0, WHITE.a(0.55));
        let mut e = std::mem::take(&mut self.sift);
        e.draw(&mut self.ui, SIFT, R::new(r.x + 38.0, r.y, r.w - 52.0, r.h), t(13.5, 500), WHITE, tint.accent, "Find in this list");
        self.sift = e;
    }

    /// One kind of thing only fills the page as a grid instead of a strip.
    fn grid(&self, p: &Page) -> bool {
        self.go == Go::Library || p.shelves.len() == 1 && match &self.go { Go::Page { .. } => true, Go::Search { params, .. } => !params.is_empty(), _ => false }
    }

    /// Filters above search results, moods above the home page. The one that is on turns itself off again.
    fn chips(&mut self, chips: &[Chip], r: R, view: R, tint: &Tint) {
        let st = t(13.5, 600);
        let widths: Vec<f32> = chips.iter().map(|c| self.ui.g.measure(&c.label, 300.0, st).0 + 30.0).collect();
        let key = id(("chips", &self.go));
        let len = r.x - view.x + widths.iter().map(|w| w + 8.0).sum::<f32>() + 20.0;
        let mut x = r.x - self.ui.scroll(key, R::new(view.x, r.y - 4.0, view.w, r.h + 8.0), len, true);
        for (c, w) in chips.iter().zip(widths) {
            let c_r = R::new(x, r.y, w, r.h);
            x += w + 8.0;
            if c_r.r() < view.x || c_r.x > view.r() { continue }
            let b = self.ui.button(id((key, &c.label)), c_r);
            if c.on { self.ui.g.fill(c_r, 17.0, tint.accent); } else { self.ui.g.fill(c_r, 17.0, WHITE.a(0.05 + 0.07 * b.h)); self.ui.g.stroke(c_r, 17.0, WHITE.a(0.10), 1.0); }
            self.ui.g.text(&c.label, c_r, st.center(), if c.on { COAL } else { WHITE.a(0.86) });
            if b.click {
                let off = match &c.go { Go::Search { q, .. } => Go::Search { q: q.clone(), params: String::new() }, Go::Page { id, .. } if id != "FEmusic_home" => Go::Library, _ => Go::Home };
                self.visit(if c.on { off } else { c.go.clone() });
            }
        }
        self.ui.scroll_end(key);
        let (at, max) = self.ui.scroll_at(key);
        for (on, icon, x, d) in [(at > 1.0, CARET_LEFT_BOLD, view.x + 8.0, -1.0), (at < max - 1.0, CARET_RIGHT_BOLD, view.r() - 46.0, 1.0)] {
            if !on { continue }
            let b_r = R::new(x, r.y, 34.0, 34.0);
            let b = self.ui.button(id((key, "go", d as i32)), b_r);
            self.ui.g.shadow(b_r, 20.0, BLACK.a(0.6));
            self.ui.g.fill(b_r, 17.0, tint.panel.mix(WHITE, 0.04 + 0.10 * b.h));
            self.ui.g.icon(icon, b_r, 13.0, WHITE.a(0.9));
            if b.click { self.ui.scroll_by(key, d * view.w * 0.6); }
        }
    }

    /// On a search page the best match and its songs share one row. How many shelves that takes in, and its height.
    fn lead(&self, p: &Page) -> (usize, f32) {
        let hit = matches!(&self.go, Go::Search { params, .. } if params.is_empty()) && p.shelves.first().is_some_and(|s| s.title == "Top result");
        if !hit { return (0, 0.0) }
        (1 + p.shelves.get(1).is_some_and(|s| s.title.is_empty() && matches!(s.row, Row::Tracks(_))) as usize, 306.0) // only what came with it stands beside it
    }

    fn top_hit(&mut self, page: &Page, r: R, tint: &Tint) {
        let Some(Row::Cards(cards)) = page.shelves.first().map(|s| &s.row) else { return };
        let Some(c) = cards.first() else { return };
        let songs = page.shelves.get(1).filter(|s| s.title.is_empty()).and_then(|s| if let Row::Tracks(t) = &s.row { Some((s.title.clone(), t)) } else { None });
        let head = t(22.0, 700);
        let w = if songs.is_some() { (r.w * 0.42).clamp(300.0, 480.0) } else { r.w.min(560.0) };
        self.ui.g.text("Top result", R::new(r.x, r.y, w, 30.0), head, WHITE);
        let p = R::new(r.x, r.y + 42.0, w, 238.0);
        let b = self.ui.button(id("tophit"), p);
        let pic = self.pics.get(&self.ui, &c.art, 120.0);
        let look = self.lit(pic.as_ref(), tint);
        self.ui.g.shadow(p.pad2(20.0, 0.0).off(0.0, 14.0), 50.0, look.a(0.16 + 0.14 * b.h));
        self.ui.g.fill(p, 26.0, WHITE.a(0.05));
        if let Some(x) = &pic { let a = x.fade(&mut self.ui); if let Some(w) = x.wash(&self.ui.g) { self.ui.g.image(w, p, 26.0, a); } }
        self.ui.g.fill(p, 26.0, BLACK.a(if self.light() { 0.42 } else { 0.22 } - 0.10 * b.h));
        self.ui.g.glass(p, 26.0, 1.2);
        let a = R::new(p.x + 24.0, p.y + 24.0, 112.0, 112.0);
        self.halo(&c.art, a.off(0.0, 5.0), 0.8);
        self.art(&c.art, a, if c.kind == Kind::Artist { 56.0 } else { 18.0 }, 1.0);
        let plays = !c.list.is_empty() || !c.video.is_empty();
        let room = p.w - if plays { 112.0 } else { 48.0 };
        self.ui.g.text(&c.title, R::new(p.x + 24.0, a.b() + 14.0, room, 40.0), t(30.0, 800), SNOW);
        self.ui.g.text(&c.sub, R::new(p.x + 24.0, a.b() + 54.0, room, 20.0), t(13.5, 500), SNOW.a(0.78));
        let (mut played, mut asked) = (false, b.menu);
        if plays {
            let pb_r = R::new(p.r() - 76.0, p.b() - 76.0, 54.0, 54.0);
            let pb = self.ui.button(id("topplay"), pb_r);
            let z = pb_r.zoom(1.0 + 0.06 * pb.h - 0.08 * pb.p);
            self.ui.g.shadow(z.off(0.0, 5.0), 22.0, BLACK.a(0.45));
            self.ui.g.fill(z, 27.0, look);
            self.ui.g.icon(PLAY_FILL, z.off(1.5, 0.0), 22.0, COAL);
            if pb.click { self.play_card(c); played = true; }
            asked |= pb.menu;
        }
        if b.click && !played { if c.id.is_empty() { self.play_card(c) } else { self.visit(Go::Page { id: c.id.clone(), params: String::new() }) } }
        if asked { self.card_menu(c); }
        let Some((title, tracks)) = songs else { return };
        let q = R::new(p.r() + 30.0, r.y, r.r() - p.r() - 30.0, 0.0);
        self.ui.g.text(if title.is_empty() { "Songs" } else { &title }, R::new(q.x + 6.0, r.y, q.w, 30.0), head, WHITE);
        for (i, tr) in tracks.iter().take(4).enumerate() { self.quick(tr, R::new(q.x, p.y - 2.0 + i as f32 * 61.0, q.w, 58.0), id(("topsong", i)), tint); }
    }

    fn page_len(&self, p: &Page, w: f32) -> f32 {
        let head = p.head.as_ref().map_or(if self.title().is_empty() { 0.0 } else { 78.0 }, |h| self.head_len(h, w) + 18.0) + if self.chips_of(p).is_empty() { 0.0 } else { CHIPS };
        let grid = self.grid(p);
        let (skip, lead) = self.lead(p);
        head + if skip > 0 { lead + 26.0 } else { 0.0 } + p.shelves.iter().skip(skip).map(|s| shelf_len(s, grid, w) + 26.0).sum::<f32>() + p.tracks.len() as f32 * 58.0 + 30.0
    }

    /// Nothing to show yet: soft shapes where covers will be, or what went wrong and a way out.
    fn waiting(&mut self, r: R, failed: Option<String>, tint: &Tint) {
        let (title, text, button) = match (&self.status, failed) {
            (Status::SignedOut, _) => ("Sign in to hear your music", "RustTube plays through the official YouTube Music site with your own account. The sign-in page is Google's; this app never sees your password.".to_string(), Some("Sign in with Google")),
            (Status::Blocked, _) => ("Sign in to hear your music", "YouTube Music says it isn't available here. With YouTube Premium it is: sign in with the account that has it.".to_string(), Some("Sign in with Google")),
            (Status::Down(e), _) => ("The player didn't start", e.clone(), Some("Try again")),
            (_, Some(e)) => ("This page didn't load", e, Some("Try again")),
            _ => {
                let pulse = 0.5 + 0.5 * ((self.ui.clock * 2.6).sin() as f32);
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
                "Sign in with Google" => self.out.push(Do::ShowSite(true)),
                _ => { self.pages.remove(&self.go.clone()); self.want(self.go.clone()); }
            }
        }
    }

    /// A button with words on it; `strong` for the one thing to do here.
    fn pill(&mut self, i: Id, r: R, label: &str, icon: Option<&'static str>, strong: bool, tint: &Tint) -> bool {
        let b = self.ui.button(i, r);
        let z = r.zoom(1.0 + 0.02 * b.h - 0.05 * b.p);
        let ink = if strong { COAL } else { WHITE };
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

    fn head_len(&self, h: &Head, w: f32) -> f32 { if h.is_bare() { 78.0 } else if h.kind == Kind::Artist { (w * 0.36).clamp(280.0, 400.0) } else { 282.0 } }

    fn head(&mut self, h: &Head, r: R, page: &Page, tint: &Tint) {
        if h.is_bare() { self.ui.g.text(&h.title, R::new(r.x, r.y + 14.0, r.w, 52.0), t(38.0, 800), WHITE); return }
        // one size of it for everything: colours, light and picture. An artist's photo is large
        let side = if h.kind == Kind::Artist { r.h - 8.0 } else { 230.0 };
        let pic = self.pics.get(&self.ui, &h.art, side);
        let look = self.lit(pic.as_ref(), tint);
        let own = Tint { accent: look, ..*tint };
        let ink = if h.kind == Kind::Artist { SNOW } else { WHITE }; // that one stands on a photo
        let (tx, tw, ty);
        if h.kind == Kind::Artist {
            let photo = pic;
            let pic = R::new(r.x, r.y + 8.0, r.w, side);
            self.halo_for(&h.art, side, pic.pad(20.0), 0.5);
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
        // as large as it fits; a very long name takes two lines instead of losing its end
        let st = [t(48.0, 800), t(34.0, 800), T { lh: 1.14, ..t(25.0, 800) }.lines(2)].into_iter().find(|s| s.lines > 1 || self.ui.g.measure(&h.title, 4000.0, *s).0 <= tw).unwrap_or(t(34.0, 800));
        self.ui.g.text(&h.title, R::new(tx, ty + 22.0, tw, 58.0), st, ink);
        let line = R::new(tx, ty + 84.0, tw, 22.0);
        let end = self.names("head", &h.by, line, t(14.0, 500), WHITE.a(0.74)).1;
        let facts = if h.by.is_empty() || h.facts.is_empty() { h.facts.clone() } else { format!("  \u{2022}  {}", h.facts) };
        self.ui.g.text(&facts, R::new(end, line.y, line.r() - end, line.h), t(14.0, 500), ink.a(0.74));
        let y = ty + 122.0;
        let play = !h.list.is_empty() || !h.video.is_empty() || !page.tracks.is_empty();
        if play && self.pill(id("headplay"), R::new(tx, y, 122.0, 46.0), "Play", Some(PLAY_FILL), true, &own) {
            let first = page.tracks.first();
            if h.kind != Kind::Artist && first.is_some() { return self.out.push(Do::PlayRows { tracks: page.tracks.clone(), at: 0, next: page.rest(), shuffle: false }) }
            self.out.push(Do::Play { video: if h.video.is_empty() { first.map_or(String::new(), |t| t.id.clone()) } else { h.video.clone() }, list: if h.list.is_empty() { first.map_or(String::new(), |t| t.list.clone()) } else { h.list.clone() }, shuffle: false });
        }
        if play && h.kind != Kind::Artist && self.pill(id("headshuffle"), R::new(tx + 134.0, y, 126.0, 46.0), "Shuffle", Some(SHUFFLE_BOLD), false, &own) {
            // a long list is only here in part: the site shuffles all of it
            let whole = page.rest().is_empty() && !page.tracks.is_empty() || h.list.is_empty();
            self.out.push(if whole { Do::PlayRows { tracks: page.tracks.clone(), at: 0, next: String::new(), shuffle: true } } else { Do::Play { video: String::new(), list: h.list.clone(), shuffle: true } });
        }
        if h.kind != Kind::Artist && !h.list.is_empty() && self.round("headmore", DOTS_THREE_BOLD, R::new(tx + 272.0, y, 46.0, 46.0), false, 1.0, &own) {
            self.card_menu(&Card { kind: h.kind, title: h.title.clone(), list: h.list.clone(), ..Default::default() });
            let rows = |shuffle| Pick::Do(Do::PlayRows { tracks: page.tracks.clone(), at: 0, next: page.rest(), shuffle });
            if let Some(m) = self.menu.as_mut().filter(|_| !page.tracks.is_empty()) {
                // in the order the screen shows
                for e in &mut m.list { if e.icon == PLAY_FILL { e.pick = rows(false); } else if e.icon == SHUFFLE_BOLD && page.rest().is_empty() { e.pick = rows(true); } }
            }
            if !h.own.is_empty() && let Some(m) = &mut self.menu { m.list.retain(|e| e.icon != HEART_BOLD); m.list.push(entry(PLAYLIST_BOLD, "Rename", Pick::Ask("Rename playlist", "Save", h.title.clone(), About::Rename(h.own.clone())))); }
        }
    }

    // ---------- shelves ----------

    fn shelf(&mut self, n: usize, s: &Shelf, r: R, hh: f32, view: R, tint: &Tint) {
        let mut y = r.y;
        if !s.title.is_empty() {
            if !s.over.is_empty() { self.ui.g.text(&s.over.to_uppercase(), R::new(r.x, y + 1.0, r.w - 200.0, 14.0), T { track: 80.0, ..t(10.5, 700) }, tint.accent.a(0.9)); }
            self.ui.g.text(&s.title, R::new(r.x, y + 15.0, r.w - 210.0, 30.0), t(22.0, 700), WHITE);
            if let Some(go) = &s.more {
                let all = R::new(r.r() - 164.0, r.y + 14.0, 80.0, 34.0);
                let b = self.ui.button(id(("all", &self.go, n)), all);
                self.ui.g.fill(all, 17.0, WHITE.a(0.05 + 0.08 * b.h));
                self.ui.g.text("Show all", all, t(12.5, 600).center(), WHITE.a(0.75 + 0.25 * b.h));
                if b.click { self.visit(go.clone()); return }
            }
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
                let cw = ((r.w + 20.0) / (r.w / 320.0).floor().max(1.0) - 20.0).min(460.0);
                let strip = R::new(view.x, y - 4.0, view.w, tracks.len().min(4) as f32 * 62.0 + 8.0);
                let off = self.ui.scroll(key, strip, r.x - view.x + tracks.len().div_ceil(4) as f32 * (cw + 20.0) + 14.0, true);
                for (i, tr) in tracks.iter().enumerate() {
                    let t_r = R::new(r.x + (i / 4) as f32 * (cw + 20.0) - off, y + (i % 4) as f32 * 62.0, cw, 58.0);
                    if t_r.r() > strip.x && t_r.x < strip.r() { self.quick(tr, t_r, id((key, i)), tint); }
                }
                self.ui.scroll_end(key);
            }
            Row::Tiles(tiles) => {
                let cols = tiles_of(r.w);
                let w = (r.w + 12.0) / cols as f32 - 12.0;
                for (i, c) in tiles.iter().enumerate() {
                    let c_r = R::new(r.x + (i % cols) as f32 * (w + 12.0), y + (i / cols) as f32 * TILE, w, TILE - 10.0);
                    let b = self.ui.button(id((key, i)), c_r);
                    self.ui.g.fill(c_r, 14.0, WHITE.a(0.05 + 0.07 * b.h + 0.05 * b.p));
                    self.ui.g.fill(R::new(c_r.x, c_r.y + 12.0, 3.0, c_r.h - 24.0), 1.5, tint.accent.a(0.5 + 0.5 * b.h));
                    self.ui.g.text(&c.label, c_r.pad2(18.0, 0.0), t(14.0, 600), WHITE.a(0.92));
                    if b.click { return self.visit(c.go.clone()) }
                }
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
        let (mut played, mut asked) = (false, b.menu);
        if playable {
            // the play button arrives with a little bounce, in the cover's own colour. It lies on the card, so the mouse on it still counts
            // as on the card, and its place must not depend on what the card does then: both made it flicker away under the mouse
            let lit = b.over || self.ui.hot(id((key, "play")));
            let k = self.ui.spring(id((key, "pb")), lit as u8 as f32, 0.30, 0.72);
            if k > 0.02 {
                let p = R::new(r.r() - 54.0, r.b() - 54.0 + 10.0 * (1.0 - k), 44.0, 44.0);
                let pb = self.ui.button(id((key, "play")), p);
                let col = self.lit(pic.as_ref(), tint);
                let pz = p.zoom((0.7 + 0.3 * k) * (1.0 + 0.06 * pb.h - 0.08 * pb.p));
                self.ui.g.shadow(pz.off(0.0, 4.0), 18.0, BLACK.a(0.5 * k.min(1.0)));
                self.ui.g.fill(pz, pz.w / 2.0, col.a(k.min(1.0)));
                self.ui.g.icon(PLAY_FILL, pz.off(1.0, 0.0), 18.0, COAL.a(k.min(1.0)));
                if pb.click { played = true; self.play_card(c); }
                asked |= pb.menu;
            }
        }
        let (tx, al) = (R::new(r.x + 1.0, r.y + r.h + 11.0, r.w - 2.0, 20.0), if round { Align::Center } else { Align::Left });
        self.ui.g.text(&c.title, tx, T { align: al, ..t(14.0, 600) }, WHITE.a(0.95));
        self.ui.g.text(&c.sub, tx.off(0.0, 20.0), T { align: al, ..t(12.5, 400) }, WHITE.a(0.58));
        if b.click && !played {
            if c.id.is_empty() { self.play_card(c) } else { self.visit(Go::Page { id: c.id.clone(), params: String::new() }) }
        }
        if asked { self.card_menu(c); }
    }

    /// A song's title, with the small "E" behind it if its words are explicit.
    fn song_title(&mut self, tr: &Track, r: R, st: T, c: C) {
        let room = if tr.explicit { r.w - 22.0 } else { r.w };
        self.ui.g.text(&tr.title, R::new(r.x, r.y, room, r.h), st, c);
        if !tr.explicit { return }
        let x = r.x + self.ui.g.measure(&tr.title, room, st).0.min(room) + 7.0;
        let e = R::new(x, r.cy() - 6.5, 13.0, 13.0);
        let day = self.light();
        self.ui.g.fill(e, 3.0, WHITE.a(if day { 0.5 } else { 0.30 } * c.3));
        self.ui.g.text("E", e, t(9.0, 800).center(), if day { SNOW } else { BLACK }.a(0.85 * c.3));
    }

    /// A row's own menu button, there while the mouse is on the row. Returns how visible it is and whether it was pressed.
    fn dots(&mut self, key: Id, r: R, b: &Hit) -> (f32, bool) {
        let own = id((key, "dots"));
        let k = self.ui.ease(id((key, "dotsin")), (b.over || self.ui.hot(own)) as u8 as f32, 0.15);
        if k < 0.02 { return (0.0, false) }
        let d = self.ui.button(own, r);
        self.ui.g.fill(r, r.w / 2.0, WHITE.a(0.14 * d.h * k));
        self.ui.g.icon(DOTS_THREE_BOLD, r, 18.0, WHITE.a((0.62 + 0.38 * d.h) * k));
        (k, d.click || d.menu)
    }

    fn is_on(&self, tr: &Track) -> bool { self.plays(tr) || self.player.track.as_ref().is_some_and(|p| p.id != tr.id && !p.title.is_empty() && p.title == tr.title && p.by() == tr.by()) }

    /// This very recording is on: a click on it means play or pause. Another recording of the same song is something else to play, and so is
    /// the same one at another place of a playlist.
    fn plays(&self, tr: &Track) -> bool { self.player.track.as_ref().is_some_and(|p| p.id == tr.id && (p.entry.is_empty() || tr.entry.is_empty() || p.entry == tr.entry)) }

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
        let (k, menu) = self.dots(key, R::new(r.r() - 42.0, r.cy() - 17.0, 34.0, 34.0), &b);
        let tx = R::new(a.r() + 13.0, r.y + 9.0, r.r() - a.r() - 24.0 - 36.0 * k.min(1.0), 20.0);
        self.song_title(tr, tx, t(14.0, 600), if on { tint.accent } else { WHITE.a(0.95) });
        self.ui.g.text(&tr.by(), tx.off(0.0, 20.0), t(12.5, 400), WHITE.a(0.58));
        if b.click { if self.plays(tr) { self.out.push(Do::ToggleRow) } else { self.out.push(Do::Play { video: tr.id.clone(), list: tr.list.clone(), shuffle: false }) } }
        if b.menu || menu { self.song_menu(tr, None); }
    }

    fn over_art(&mut self, a: R, rad: f32, on: bool, hover: f32, tint: &Tint) {
        let shade = if on { 0.55f32 } else { 0.0 }.max(0.55 * hover);
        self.ui.g.fill(a, rad, BLACK.a(shade));
        if hover > 0.02 {
            self.ui.g.icon(if on && self.player.playing { PAUSE_FILL } else { PLAY_FILL }, a, 19.0, SNOW.a(hover));
        }
        if on && hover < 0.98 { self.bars(a.mid(18.0), if self.light() { SNOW } else { tint.accent }.a(1.0 - hover)); }
    }

    fn track_row(&mut self, i: usize, tr: &Track, r: R, page: &Page, tint: &Tint) {
        let head = page.head.as_ref();
        let key = id(("row", &self.go, i));
        let mut b = self.ui.button(key, r);
        let on = self.is_on(tr);
        let name = format!("row{i}");
        // the names and the dots lie on the row: with the mouse on them it is still this row
        let on_it = b.over || self.ui.hot(id((key, "dots"))) || (0..=tr.artists.len()).any(|n| self.ui.hot(id(("name", name.as_str(), n)))) || self.ui.hot(id(("name", "album", i)));
        b.h = self.ui.ease(id((key, "lit")), on_it as u8 as f32, 0.18);
        let dim = if tr.gone { 0.38 } else { 1.0 };
        self.ui.g.fill(r, 14.0, WHITE.a(0.075 * b.h + 0.04 * b.p + if on { 0.05 } else { 0.0 }));
        let album = head.is_some_and(|h| h.kind == Kind::Album);
        let lead = R::new(r.x + 10.0, r.y + 6.0, 44.0, 44.0);
        if album {
            if on { self.bars(lead.mid(18.0), tint.accent.a(1.0 - b.h)); } else { self.ui.g.text(&(i + 1).to_string(), lead, t(14.0, 500).center(), WHITE.a(0.5 * (1.0 - b.h))); }
            self.ui.g.icon(if on && self.player.playing { PAUSE_FILL } else { PLAY_FILL }, lead, 17.0, WHITE.a(b.h));
        } else {
            self.art(&tr.art, lead, 9.0, dim);
            self.over_art(lead, 9.0, on, b.h, tint);
        }
        let right = r.r() - 70.0;
        let show_album = !album && !tr.album.name.is_empty() && r.w > 720.0;
        let mid = if show_album { r.x + (r.w - 80.0) * 0.62 } else { right };
        let tx = R::new(lead.r() + 14.0, r.y + 8.0, mid - lead.r() - 30.0, 20.0);
        self.song_title(tr, tx, t(14.5, 600), if on { tint.accent } else { WHITE.a(0.95 * dim) });
        let mut asked = self.names(&name, &tr.artists, tx.off(0.0, 20.0), t(12.5, 400), WHITE.a(0.58 * dim)).0;
        if show_album {
            let al = R::new(mid, r.y, right - mid - 16.0, r.h);
            let w = self.ui.g.measure(&tr.album.name, al.w, t(13.0, 400)).0;
            let hit = if tr.album.id.is_empty() { Hit::default() } else { self.ui.button(id(("name", "album", i)), R::new(al.x, al.cy() - 11.0, w, 22.0)) };
            self.ui.g.text(&tr.album.name, al, t(13.0, 400), WHITE.a((0.55 + 0.4 * hit.h) * dim));
            if hit.click { return self.visit(Go::Page { id: tr.album.id.clone(), params: String::new() }) }
            asked |= hit.menu;
        }
        let (k, menu) = self.dots(key, R::new(r.r() - 46.0, r.cy() - 17.0, 34.0, 34.0), &b);
        if tr.secs > 0 { self.ui.g.text(&clock(tr.secs as f32), R::new(right, r.y, 54.0, r.h), t(13.0, 500).right(), WHITE.a(0.5 * (1.0 - k.min(1.0)))); }
        if b.click {
            // an album or playlist goes on with the row below; a song found by searching goes on with its radio
            self.out.push(if self.plays(tr) { Do::ToggleRow } else if head.is_some() || TABS.iter().any(|t| matches!(&self.go, Go::Page { id, .. } if t.1 == id)) { Do::PlayRows { tracks: page.tracks.clone(), at: i, next: page.rest(), shuffle: false } } else { Do::Play { video: tr.id.clone(), list: tr.list.clone(), shuffle: false } });
        }
        if b.menu || menu || asked {
            self.song_menu(tr, None);
            if let Some(own) = head.map(|h| h.own.clone()).filter(|o| !o.is_empty()) && let Some(m) = &mut self.menu {
                m.list.push(entry(TRASH_BOLD, "Remove from this playlist", Pick::Do(Do::TakeOut { list: own, track: tr.clone() })));
            }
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
            self.ui.claim(id("dock"), d);
            let a = (1.0 - up * 1.8).max(0.0);
            if up > 0.01 { self.backdrop_part(d); } // while it fades, the page's rows must not show through it
            self.ui.g.shadow(d.off(0.0, 12.0), 46.0, BLACK.a(0.55 * a));
            self.ui.g.shadow(d.pad2(40.0, 6.0).off(0.0, 18.0), 60.0, tint.accent.a(0.26 * a));
            self.ui.g.fill(d, 26.0, tint.panel.a(a));
            self.ui.g.glass(d, 26.0, 1.25 * a);
            if a > 0.05 { self.bar(&tr, d, a, tint); }
            if self.ui.right && up < 0.5 && !self.modal() && d.has(self.ui.mouse) { self.now_menu(); } // anywhere on it, its buttons and names too
        }
        // the cover travels between the two
        let wide = all.w > 900.0;
        let side = if wide { (all.h * 0.50).min(all.w * 0.34) } else { (all.h * 0.40).min(all.w - 120.0) }.min(all.h - 348.0).max(120.0); // what is under it has to fit, too
        let col = if wide { R::new(all.w * 0.07, 0.0, side, all.h) } else { R::new((all.w - side) / 2.0, 0.0, side, all.h) };
        let big = R::new(col.x, (all.h - side) / 2.0 - 96.0, side, side);
        let small = R::new(dock.x + 14.0, dock.y + 14.0, 56.0, 56.0);
        let breathe = self.ui.ease(id("breathe"), if self.player.playing { 1.0 } else { 0.94 }, 0.5);
        let c = small.mix(big.zoom(mix(1.0, breathe, up)), up);
        let there = if self.open || up > 0.02 { big.w } else { small.w }; // on its way down it stays the large one
        if up > 0.01 {
            if self.open { self.ui.cover(all); } // on its way out it no longer keeps the mouse from the page
            self.halo_for(&tr.art, there, c.off(0.0, 14.0 * up), 0.95 * up);
        }
        self.art_for(&tr.art, there, c, mix(13.0, 26.0, up), 1.0);
        if up > 0.01 {
            self.ui.veil = ((up - STAGE_FROM) / (1.0 - STAGE_FROM)).clamp(0.0, 1.0);
            self.stage(&tr, all, col, big, up, tint);
            self.ui.veil = 1.0;
        }
        let hit = self.ui.button(id("cover"), c);
        if shut > 0.5 { self.ui.g.fill(c, 13.0, BLACK.a(0.45 * hit.h)); self.ui.g.icon(CARET_UP_BOLD, c, 18.0, SNOW.a(hit.h)); }
        if hit.click { self.open = !self.open; }
        if hit.menu && self.menu.is_none() { self.now_menu(); }
    }

    fn need_lyrics(&mut self) {
        let Some(tr) = &self.player.track else { return };
        if self.lyrics_for == tr.id { return }
        // a song from a cover or a link gets its name and length from the player, a moment after it has started: both tell which recording it is
        let vague = tr.secs == 0 || tr.title.is_empty() || tr.title == crate::api::UNNAMED;
        if vague && self.player.playing && self.player.now() < 5.0 { (self.lyrics, self.lyrics_for) = (Lyrics::Unknown, String::new()); return }
        (self.lyrics_for, self.lyrics) = (tr.id.clone(), Lyrics::Loading);
        self.out.push(Do::Lyrics(tr.clone()));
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
            if b.over { self.tip = Some((match n { "sh" => if on { "Shuffle is on" } else { "Shuffle" }, "pr" => "Previous", "nx" => "Next", _ => match repeat { Repeat::Off => "Repeat", Repeat::All => "Repeats the list", Repeat::One => "Repeats this song" } }.into(), r)); }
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
        let dark = COAL;
        let to = self.ui.ease(id("ppicon"), playing as u8 as f32, 0.16);
        self.ui.g.icon(PLAY_FILL, z.off(1.5 * k, 0.0), 21.0 * k * (0.7 + 0.3 * (1.0 - to)), dark.a(a * (1.0 - to)));
        self.ui.g.icon(PAUSE_FILL, z, 21.0 * k * (0.7 + 0.3 * to), dark.a(a * to));
        if waiting && playing { // loading: a dot runs round the button; 25 steps a second are enough for it. Without a connection it stands still
            if !matches!(self.status, Status::Down(_)) { self.ui.later(0.04); }
            let ang = (self.ui.clock * 5.0 % std::f64::consts::TAU) as f32;
            self.ui.g.fill(R::new(z.cx() + ang.cos() * (z.w / 2.0 + 5.0) - 2.5, z.cy() + ang.sin() * (z.w / 2.0 + 5.0) - 2.5, 5.0, 5.0), 2.5, tint.accent.a(a));
        }
        if b.click { self.out.push(Do::Toggle); }
    }

    /// The position line. Grows under the mouse, follows a drag exactly, and seeks on release.
    fn scrub(&mut self, name: &str, r: R, a: f32, times: bool, tint: &Tint) {
        let secs = self.player.secs.max(0.001);
        let (hit, at) = self.ui.drag(id(("scrub", name, self.was_on.as_str())), r.pad2(0.0, -8.0)); // of this song: the next one is not moved by a hand that still holds the last
        if let Some(f) = at.filter(|_| secs > 1.0) {
            self.seek = Some(f);
            if self.ui.released { self.seek_to(f * secs); self.seek = None; }
        }
        let f = self.seek.unwrap_or(self.player.now() / secs).clamp(0.0, 1.0);
        let h = 4.0 + 4.0 * hit.h;
        let line = R::new(r.x, r.cy() - h / 2.0, r.w, h);
        if (hit.over || hit.held) && secs > 1.0 {
            // which second the mouse is at
            let at = ((self.ui.mouse.0 - r.x) / r.w).clamp(0.0, 1.0);
            let p = R::new(r.x + r.w * at - 26.0, r.y - 32.0, 52.0, 24.0);
            self.ui.g.fill(p, 8.0, C(0.12, 0.12, 0.14, 0.97 * a * hit.h));
            self.ui.g.text(&clock(at * secs), p, t(12.0, 600).center(), SNOW.a(0.92 * a * hit.h));
        }
        self.ui.g.fill(line, h / 2.0, WHITE.a(0.16 * a));
        let done = R::new(line.x, line.y, (line.w * f).max(h), h);
        self.ui.g.shadow(done, 12.0, tint.accent.a(0.45 * a));
        self.ui.g.grad(done, h / 2.0, tint.accent.mix(WHITE, 0.0).a(0.75 * a), tint.accent.mix(WHITE, 0.35).a(a), true);
        for at in [self.player.ab.0, self.player.ab.1].into_iter().flatten() { self.ui.g.fill(R::new(line.x + line.w * (at / secs).clamp(0.0, 1.0) - 1.5, r.cy() - 7.0, 3.0, 14.0), 1.5, tint.accent.a(a)); }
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
        let words = match n { "queue" | "nqueue" => "Up next", "lyrics" | "nlyrics" => "Lyrics", "more" | "headmore" | "stagemore" => "More", "gear" => "Settings", "shut" => "Back to the page", _ => "" };
        if b.over && !words.is_empty() { self.tip = Some((words.into(), r)); }
        self.ui.g.fill(r, r.w / 2.0, WHITE.a((0.10 * b.h + if on { 0.10 } else { 0.0 }) * a));
        self.ui.g.icon(icon, r, r.w * 0.48 * (1.0 - 0.1 * b.p), if on { tint.accent.a(a) } else { WHITE.a((0.7 + 0.3 * b.h) * a) });
        b.click
    }

    /// Artist names in one line; each one with a page of its own can be clicked.
    /// Returns whether one was right-clicked, and where the line ends.
    fn names(&mut self, key: &str, links: &[Link], r: R, st: T, c: C) -> (bool, f32) {
        let (mut x, mut asked) = (r.x, false);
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
                asked |= b.menu;
            }
            self.ui.g.text(&name, R::new(x, r.y, left, r.h), st, ink);
            x += w;
        }
        (asked, x)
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
            self.out.push(Do::Like(Track { liked: Some(!on), ..tr.clone() }));
        }
    }

    fn bar(&mut self, tr: &Track, d: R, a: f32, tint: &Tint) {
        // what the buttons on the right take, and the middle: in a narrow window it moves towards them to leave the title some room
        let loud = d.w > 850.0;
        let right = d.r() - 20.0 - 3.0 * 38.0 - if loud { 138.0 } else { 0.0 };
        let cx = if d.w < 760.0 { right - 146.0 } else { d.cx() };
        let line = (d.w * 0.34).clamp(180.0, 380.0).min((right - 56.0 - cx) * 2.0);
        let tx = R::new(d.x + 84.0, d.y + 21.0, cx - 161.0 - d.x - 84.0, 21.0);
        self.transport((cx, d.y + 34.0), 0.84, a, tint);
        self.scrub("bar", R::new(cx - line / 2.0, d.y + 64.0, line, 8.0), a, false, tint);
        if self.player.ad {
            self.ui.g.text("Ad playing", tx, t(14.5, 700), tint.accent.a(a));
            self.ui.g.text("Your music continues right after", tx.off(0.0, 21.0), t(12.5, 400), WHITE.a(0.6 * a));
        } else {
            self.song_title(tr, tx, t(14.5, 700), WHITE.a(a));
            self.names("bar", &tr.artists, tx.off(0.0, 21.0), t(12.5, 400), WHITE.a(0.62 * a));
            self.heart("bar", tr, R::new(tx.r() + 4.0, d.cy() - 17.0, 34.0, 34.0), a, tint);
        }
        let st = t(11.5, 500);
        self.ui.g.text(&clock(self.seek.map_or(self.player.now(), |f| f * self.player.secs)), R::new(cx - line / 2.0 - 50.0, d.y + 60.0, 42.0, 16.0), st.right(), WHITE.a(0.55 * a));
        self.ui.g.text(&clock(self.player.secs), R::new(cx + line / 2.0 + 8.0, d.y + 60.0, 42.0, 16.0), st, WHITE.a(0.55 * a));
        if loud { self.loudness("bar", R::new(d.r() - 112.0, d.cy() - 4.0, 92.0, 8.0), a, tint); }
        let mut x = right;
        let timed = self.sleep != Sleep::Off;
        if self.round("more", if timed { TIMER_BOLD } else { DOTS_THREE_BOLD }, R::new(x, d.cy() - 18.0, 36.0, 36.0), timed, a, tint) { self.now_menu(); }
        if self.player.rate != 1.0 { self.ui.g.text(&format!("{}\u{00D7}", self.player.rate), R::new(x - 7.0, d.cy() + 15.0, 50.0, 14.0), t(11.0, 700).center(), tint.accent.a(a)); }
        for (n, icon, side) in [("lyrics", MICROPHONE_STAGE_BOLD, Side::Lyrics), ("queue", QUEUE_BOLD, Side::Queue)] {
            x += 38.0;
            if self.round(n, icon, R::new(x, d.cy() - 18.0, 36.0, 36.0), false, a, tint) { (self.side, self.open, self.list_over) = (side, true, true); }
        }
    }

    /// The full-window player: cover and controls on the left, lyrics or the queue on the right.
    fn stage(&mut self, tr: &Track, all: R, col: R, big: R, up: f32, tint: &Tint) {
        let a = ((up - STAGE_FROM) / (1.0 - STAGE_FROM)).clamp(0.0, 1.0);
        if a <= 0.0 { return }
        let lift = (1.0 - up) * 30.0;
        if self.ui.claim(id("stage"), R::new(0.0, 60.0, all.w, all.h - 60.0)) && self.ui.right && self.menu.is_none() { self.now_menu(); }
        if self.round("shut", CARET_DOWN_BOLD, R::new(24.0, 18.0, 40.0, 40.0), false, a, tint) { self.open = false; }
        let timed = self.sleep != Sleep::Off;
        if self.round("stagemore", if timed { TIMER_BOLD } else { DOTS_THREE_BOLD }, R::new(70.0, 18.0, 40.0, 40.0), timed, a, tint) { self.now_menu(); }
        self.loudness("stage", R::new(160.0, 34.0, 92.0, 8.0), a, tint);
        if self.player.rate != 1.0 { self.ui.g.text(&format!("{}\u{00D7}", self.player.rate), R::new(266.0, 28.0, 50.0, 20.0), t(13.0, 700), tint.accent.a(a)); }
        let y = big.b() + 50.0 + lift;
        if self.player.ad {
            self.ui.g.text("Ad playing", R::new(col.x, y, col.w, 38.0), t(28.0, 800), tint.accent.a(a));
            self.ui.g.text("Your music continues right after", R::new(col.x, y + 40.0, col.w, 24.0), t(16.0, 500), WHITE.a(0.72 * a));
        } else {
            // a long title takes two smaller lines instead of losing its end. They grow upwards: the buttons stay where they are
            let long = self.ui.g.measure(&tr.title, 4000.0, t(28.0, 800)).0 > col.w;
            let st = if long { T { lh: 1.16, ..t(23.0, 800) }.lines(2) } else { t(28.0, 800) };
            let th = if long { self.ui.g.measure(&tr.title, col.w, st).1.max(30.0) } else { 38.0 };
            self.ui.g.text(&tr.title, R::new(col.x, y + 38.0 - th, col.w, th), st, WHITE.a(a));
            self.names("stage", &tr.artists, R::new(col.x, y + 40.0, col.w - 52.0, 24.0), t(16.0, 500), WHITE.a(0.72 * a));
            self.heart("stage", tr, R::new(col.r() - 42.0, y + 34.0, 42.0, 42.0), a, tint);
        }
        self.scrub("stage", R::new(col.x, y + 84.0, col.w, 10.0), a, true, tint);
        self.transport((col.cx(), y + 156.0), 1.14, a, tint);
        if all.w <= 900.0 {
            // no room beside the cover: the two lists come up over it
            for (i, (n, icon, side)) in [("nlyrics", MICROPHONE_STAGE_BOLD, Side::Lyrics), ("nqueue", QUEUE_BOLD, Side::Queue)].into_iter().enumerate() {
                let on = self.list_over && self.side == side;
                if self.round(n, icon, R::new(all.cx() - 46.0 + i as f32 * 50.0, 18.0, 42.0, 42.0), on, a, tint) { (self.list_over, self.side) = (!on, side); }
            }
            if self.list_over {
                let body = R::new(40.0, 74.0, all.w - 80.0, big.b() + lift - 50.0);
                self.ui.cover(body);
                self.ui.g.fill(body, 22.0, tint.panel.a(a));
                let body = body.pad2(24.0, 8.0);
                match self.side { Side::Lyrics => self.lyrics(body, a, tint), Side::Queue => self.queue(body, a, tint) }
            }
            return;
        }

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
        if self.side == Side::Queue && self.player.queue.len() > self.player.index + 1 {
            let r = R::new((right.r() - 78.0).min(all.w - 224.0), 24.0, 70.0, 32.0); // clear of the window's own buttons
            let b = self.ui.button(id("clearqueue"), r);
            self.ui.g.fill(r, 16.0, WHITE.a(0.10 * b.h * a));
            self.ui.g.text("Clear", r, t(13.0, 600).center(), WHITE.a((0.6 + 0.4 * b.h) * a));
            if b.click { self.out.push(Do::QueueClear); }
        }
        let body = R::new(right.x, 78.0, right.w, all.h - 78.0);
        match self.side { Side::Lyrics => self.lyrics(body, a, tint), Side::Queue => self.queue(body, a, tint) }
    }

    fn lyrics(&mut self, r: R, a: f32, tint: &Tint) {
        self.need_lyrics();
        let now = self.player.now();
        match self.lyrics.clone() {
            Lyrics::Unknown | Lyrics::Loading => {
                let p = 0.5 + 0.5 * (self.ui.clock * 2.6).sin() as f32;
                if !matches!(self.status, Status::Down(_)) { self.ui.later(0.05); }
                for i in 0..6 { self.ui.g.fill(R::new(r.x, r.y + 60.0 + i as f32 * 58.0, r.w * [0.72, 0.55, 0.80, 0.46, 0.66, 0.38][i], 24.0), 12.0, WHITE.a((0.05 + 0.03 * p) * a)); }
            }
            Lyrics::None => {
                self.ui.g.text("No lyrics for this one", R::new(r.x, r.cy() - 60.0, r.w, 40.0), t(28.0, 700), WHITE.a(0.85 * a));
                self.ui.g.text("Just listen.", R::new(r.x, r.cy() - 18.0, r.w, 24.0), t(16.0, 400), WHITE.a(0.5 * a));
            }
            Lyrics::Plain(text) => {
                let key = id("plain");
                let st = T { lh: 1.3, ..t(21.0, 600) }.lines(4);
                let lines: Vec<(&str, f32)> = text.lines().map(str::trim).map(|l| (l, if l.is_empty() { 22.0 } else { self.ui.g.measure(l, r.w - 20.0, st).1 + 9.0 })).collect();
                let off = self.ui.scroll(key, r, lines.iter().map(|l| l.1).sum::<f32>() + 160.0, false);
                let mut y = r.y + 24.0 - off;
                for (l, h) in lines {
                    if y + h > r.y && y < r.b() {
                        let edge = ((y + h * 0.5 - r.y) / 50.0).max((off < 1.0) as u8 as f32).min((r.b() - 40.0 - y) / 90.0).clamp(0.0, 1.0);
                        self.ui.g.text(l, R::new(r.x, y, r.w - 20.0, h), st, WHITE.a(0.84 * a * edge));
                    }
                    y += h;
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
                if self.ui.wheel.1 != 0.0 || self.ui.pulled(key) { self.follow = self.ui.clock + 3.5; } // scrolled by hand: leave it alone for a moment
                if self.ui.clock > self.follow { let y: f32 = hs[..on.unwrap_or(0)].iter().sum(); self.ui.scroll_to(key, y, false); }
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
        const STEP: f32 = 60.0;
        let key = id("queue");
        let q = std::mem::take(&mut self.player.queue);
        let mut off = self.ui.scroll(key, R::new(r.x - 12.0, r.y, r.w + 12.0, r.h), q.len() as f32 * STEP + 60.0, false);
        if self.centred != Some(self.player.index) && self.carried.is_none() {
            // another song is on: it comes into view if it is not there already
            let (y, first) = (self.player.index as f32 * STEP, self.centred.is_none());
            if y < off || y > off + r.h - 140.0 { self.ui.scroll_to(key, (y - STEP * 2.0).max(0.0), first); if first { off = self.ui.scroll_at(key).0; } }
            self.centred = Some(self.player.index);
        }
        // where the song in hand would land: the others make room for it
        let to = self.carried.filter(|c| c.0 < q.len()).map(|(from, grab)| (from, (((self.ui.mouse.1 - grab - r.y - 8.0 + off) / STEP).round().max(0.0) as usize).min(q.len() - 1), self.ui.mouse.1 - grab));
        if let Some((from, at, _)) = to {
            for (near, by) in [(r.y + 50.0 - self.ui.mouse.1, -1.0), (self.ui.mouse.1 - r.b() + 60.0, 1.0)] { if near > 0.0 { self.ui.scroll_by(key, by * near.min(60.0) * self.ui.dt * 9.0); } }
            if self.ui.released { self.out.push(Do::QueueMove(from, at)); }
        }
        let order = (0..q.len()).filter(|i| to.is_none_or(|t| t.0 != *i)).chain(to.map(|t| t.0)); // the one in hand is drawn last, on top
        for i in order {
            let tr = &q[i];
            let mut y = r.y + 8.0 + i as f32 * STEP - off;
            let mut held = false;
            if let Some((from, at, hand)) = to {
                held = i == from;
                let shift = if held { 0.0 } else if from < i && i <= at { -STEP } else if at <= i && i < from { STEP } else { 0.0 };
                y = if held { hand.clamp(r.y - 20.0, r.b() - 60.0) } else { y + self.ui.ease(id(("room", &tr.id, i)), shift, 0.16) };
            }
            let row = R::new(r.x - 8.0, y, r.w, 56.0);
            if row.b() < r.y || row.y > r.b() { continue }
            let edge = ((row.y - r.y + 30.0) / 40.0).min((r.b() - row.y) / 90.0).clamp(0.0, 1.0) * a;
            let b = self.ui.button(id(("q", i)), row);
            let on = i == self.player.index;
            if held { self.ui.g.shadow(row.off(0.0, 8.0), 30.0, BLACK.a(0.5)); self.ui.g.fill(row, 14.0, tint.panel.mix(WHITE, 0.10)); }
            // it starts to move with the mouse once that has gone a little way, so a click stays a click
            if b.held && self.carried.is_none() && !b.click && (self.ui.mouse.1 - self.ui.press.1).abs() > 7.0 { self.carried = Some((i, self.ui.press.1 - row.y)); self.ui.moving = true; }
            self.ui.g.fill(row, 14.0, WHITE.a((0.08 * b.h + if on { 0.07 } else { 0.0 }) * edge));
            let art = R::new(row.x + 8.0, row.y + 6.0, 44.0, 44.0);
            self.art(&tr.art, art, 9.0, edge);
            if edge > 0.6 { self.over_art(art, 9.0, on, b.h, tint); }
            let tx = R::new(art.r() + 13.0, row.y + 8.0, row.r() - art.r() - 90.0, 20.0);
            let past = if i < self.player.index { 0.55 } else { 1.0 };
            self.song_title(tr, tx, t(14.5, 600), if on { tint.accent } else { WHITE.a(0.95 * past) }.a(edge));
            self.ui.g.text(&tr.by(), tx.off(0.0, 20.0), t(12.5, 400), WHITE.a(0.58 * past * edge));
            let (k, menu) = if to.is_none() { self.dots(id(("q", i)), R::new(row.r() - 48.0, row.cy() - 17.0, 34.0, 34.0), &b) } else { (0.0, false) };
            if tr.secs > 0 { self.ui.g.text(&clock(tr.secs as f32), R::new(row.r() - 72.0, row.y, 58.0, row.h), t(13.0, 500).right(), WHITE.a(0.5 * past * edge * (1.0 - k.min(1.0)))); }
            if b.click && to.is_none() { self.out.push(if on { Do::ToggleRow } else { Do::QueueTo(i) }); self.centred = Some(i); }
            if b.menu || menu { self.song_menu(tr, Some(i)); }
        }
        if !self.ui.down { self.carried = None; }
        self.ui.scroll_end(key);
        self.player.queue = q;
    }

    // ---------- menus ----------

    fn show_menu(&mut self, list: Vec<Entry>) { if list.is_empty() { return } (self.pick, self.take) = (0, false); self.menu = Some(Menu { at: self.ui.mouse, list, born: self.ui.time, waits: String::new() }); }

    /// What can be done with a song; `place` is where it is in the queue, if that is where the menu was opened.
    fn song_lines(&self, tr: &Track, place: Option<usize>) -> Vec<Entry> {
        let page = |id: &str| Pick::Visit(Go::Page { id: id.into(), params: String::new() });
        let mut m = vec![
            entry(QUEUE_BOLD, "Play next", Pick::Do(Do::Add(vec![tr.clone()], true))), entry(PLUS_BOLD, "Add to queue", Pick::Do(Do::Add(vec![tr.clone()], false))),
            entry(RADIO_BOLD, "Start radio", Pick::Do(Do::Play { video: tr.id.clone(), list: format!("RDAMVM{}", tr.id), shuffle: false })),
        ];
        match place { Some(i) if i == self.player.index => { m.drain(..2); } Some(i) => m.push(entry(TRASH_BOLD, "Remove from queue", Pick::Do(Do::QueueDrop(i, tr.id.clone())))), None => {} } // the one that plays is not queued once more
        let by: Vec<&Link> = tr.artists.iter().filter(|a| !a.id.is_empty()).take(6).collect();
        for a in &by { m.push(entry(USER_BOLD, if by.len() == 1 { "Go to artist".into() } else { format!("Go to {}", a.name) }, page(&a.id))); }
        if !tr.album.id.is_empty() { m.push(entry(VINYL_RECORD_BOLD, "Go to album", page(&tr.album.id))); }
        let liked = tr.liked == Some(true);
        m.push(entry(if liked { HEART_FILL } else { HEART_BOLD }, if liked { "Remove from liked songs" } else { "Like" }, Pick::Do(Do::Like(Track { liked: Some(!liked), ..tr.clone() }))));
        m.push(entry(PLAYLIST_BOLD, "Save to playlist", Pick::Do(Do::Playlists(tr.id.clone()))));
        m.push(entry(LINK_BOLD, "Copy link", Pick::Copy(format!("https://music.youtube.com/watch?v={}", tr.id))));
        m
    }

    fn song_menu(&mut self, tr: &Track, place: Option<usize>) { self.show_menu(self.song_lines(tr, place)); }

    fn card_menu(&mut self, c: &Card) {
        if c.kind == Kind::Song && !c.video.is_empty() { let t = self.known(&c.video).unwrap_or_else(|| song_of(c)); return self.song_menu(&t, None) }
        let list = if c.list.is_empty() { c.id.strip_prefix("VL").unwrap_or("").to_string() } else { c.list.clone() };
        let mut m = vec![];
        if !list.is_empty() || !c.video.is_empty() { m.push(entry(PLAY_FILL, "Play", Pick::Do(Do::Play { video: c.video.clone(), list: list.clone(), shuffle: false }))); }
        if !list.is_empty() && c.kind != Kind::Artist {
            let add = |next| Pick::Do(Do::AddList { list: list.clone(), name: c.title.clone(), next });
            m.push(entry(SHUFFLE_BOLD, "Shuffle", Pick::Do(Do::Play { video: String::new(), list: list.clone(), shuffle: true })));
            m.push(entry(QUEUE_BOLD, "Play next", add(true)));
            m.push(entry(PLUS_BOLD, "Add to queue", add(false)));
            if !list.starts_with("RD") { m.push(entry(RADIO_BOLD, "Start radio", Pick::Do(Do::Play { video: String::new(), list: format!("RDAMPL{list}"), shuffle: false }))); } // a mix is a radio already
            let mine = list == "LM" || matches!(self.pages.get(&Go::Library), Some(Load::Ready(p)) if p.shelves.iter().any(|s| matches!(&s.row, Row::Cards(c) if c.iter().any(|c| c.list == list))));
            if !mine { m.push(entry(HEART_BOLD, "Save to library", Pick::Do(Do::Keep { list: list.clone(), name: c.title.clone() }))); }
            m.push(entry(LINK_BOLD, "Copy link", Pick::Copy(format!("https://music.youtube.com/playlist?list={list}"))));
        } else if c.kind == Kind::Artist { m.push(entry(LINK_BOLD, "Copy link", Pick::Copy(format!("https://music.youtube.com/channel/{}", c.id)))); }
        self.show_menu(m);
    }

    /// The song that is on, and how it plays.
    fn now_menu(&mut self) {
        let Some(tr) = self.player.track.clone() else { return };
        let mut m = self.song_lines(&tr, Some(self.player.index));
        let left = |t: std::time::Instant| t.saturating_duration_since(std::time::Instant::now()).as_secs().div_ceil(60);
        let label = match self.sleep { Sleep::Off => "Sleep timer".into(), Sleep::AfterSong => "Stops after this song".into(), Sleep::At(t) => format!("Stops in {} min", left(t).max(1)) };
        let mut naps = vec![Entry { on: self.sleep == Sleep::Off, ..entry(X_BOLD, "Off", Pick::Do(Do::Sleep(Sleep::Off))) }, Entry { on: self.sleep == Sleep::AfterSong, ..entry(MUSIC_NOTES_FILL, "After this song", Pick::Do(Do::Sleep(Sleep::AfterSong))) }];
        for min in [15, 30, 45, 60, 90] { naps.push(entry(TIMER_BOLD, format!("In {min} minutes"), Pick::Do(Do::Sleep(Sleep::At(std::time::Instant::now() + std::time::Duration::from_secs(min * 60)))))); }
        m.push(Entry { on: self.sleep != Sleep::Off, ..entry(TIMER_BOLD, label, Pick::Sub(naps)) });
        let rates = [0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0].map(|r| Entry { on: r == self.player.rate, ..entry(GAUGE_BOLD, if r == 1.0 { "Normal".into() } else { format!("{r}\u{00D7}") }, Pick::Do(Do::Speed(r))) }).to_vec();
        m.push(Entry { on: self.player.rate != 1.0, ..entry(GAUGE_BOLD, if self.player.rate == 1.0 { "Speed".into() } else { format!("Speed: {}\u{00D7}", self.player.rate) }, Pick::Sub(rates)) });
        let (now, ab) = (self.player.now(), self.player.ab);
        let turn = vec![
            entry(CARET_RIGHT_BOLD, format!("Start here ({})", clock(now)), Pick::Do(Do::Loop(Some(now), ab.1.filter(|b| *b > now + 1.0)))),
            entry(CARET_LEFT_BOLD, format!("End here ({})", clock(now)), Pick::Do(Do::Loop(ab.0.filter(|a| *a < now - 1.0).or(Some(0.0)), Some(now)))),
            Entry { on: ab == (None, None), ..entry(X_BOLD, "Off", Pick::Do(Do::Loop(None, None))) },
        ];
        m.push(Entry { on: ab.1.is_some(), ..entry(REPEAT_BOLD, "Repeat a part", Pick::Sub(turn)) });
        m.push(entry(SHUFFLE_BOLD, "Mix in similar songs", Pick::Do(Do::Blend)));
        self.show_menu(m);
    }

    /// The playlists a song can go into have come; shown if the menu that asked for them is still open.
    pub fn offer_playlists(&mut self, video: &str, lists: Vec<(String, String)>) {
        let Some(m) = self.menu.as_mut().filter(|m| m.waits == video) else { return };
        m.waits.clear();
        m.list = lists.into_iter().map(|(list, name)| entry(PLAYLIST_BOLD, name.clone(), Pick::Do(Do::SaveTo { video: video.into(), list, name }))).collect();
        m.list.insert(0, entry(PLUS_BOLD, "New playlist", Pick::Ask("New playlist", "Create", String::new(), About::NewList(video.into()))));
        self.pick = 0; // other lines now: the keyboard must not stand on one nobody chose
        self.ui.scroll_to(id("menulist"), 0.0, true);
    }

    fn menu_box(&mut self, all: R, tint: &Tint) {
        const LINE: f32 = 36.0;
        let Some(m) = &self.menu else { return };
        let (at, list, waits) = (m.at, m.list.clone(), !m.waits.is_empty());
        let k = if self.ui.calm { 1.0 } else { ((self.ui.time - m.born) / 0.12).clamp(0.0, 1.0) as f32 };
        if k < 1.0 { self.ui.moving = true; }
        let st = t(13.5, 500);
        let wide = list.iter().map(|e| self.ui.g.measure(&e.text, 320.0, st).0).fold(130.0, f32::max) + 76.0;
        let len = list.len() as f32 * LINE;
        let high = len.min(all.h - 60.0).min(470.0);
        let r = R::new(at.0.min(all.r() - wide - 10.0).max(10.0), at.1.min(all.b() - high - 22.0).max(10.0), wide, high + 12.0);
        self.ui.cover(all); // nothing beneath takes the mouse while it is open
        self.ui.g.shadow(r.off(0.0, 10.0), 40.0, BLACK.a(0.6 * k));
        self.ui.g.fill(r, 14.0, tint.panel.a(k));
        self.ui.g.glass(r, 14.0, 1.2 * k);
        let key = id("menulist");
        let view = r.pad2(0.0, 6.0);
        let off = self.ui.scroll(key, view, len, false);
        let mut chosen = None;
        for (i, e) in list.iter().enumerate() {
            let row = R::new(r.x + 6.0, view.y + i as f32 * LINE - off, r.w - 12.0, LINE);
            if row.b() < view.y || row.y > view.b() { continue }
            let b = self.ui.button(id(("menu", i)), row);
            let here = self.pick == i + 1;
            self.ui.g.fill(row, 9.0, WHITE.a((0.10 * b.h.max(here as u8 as f32) + 0.05 * b.p) * k));
            let ink = if e.on { tint.accent } else { WHITE.a(0.92) };
            self.ui.g.icon(e.icon, R::new(row.x + 10.0, row.y, 18.0, row.h), 16.0, if e.on { ink } else { WHITE.a(0.62) }.a(k));
            self.ui.g.text(&e.text, R::new(row.x + 40.0, row.y, row.w - 62.0, row.h), st, ink.a(k * if waits { 0.5 } else { 1.0 }));
            if matches!(e.pick, Pick::Sub(_)) { self.ui.g.icon(CARET_RIGHT_BOLD, R::new(row.r() - 24.0, row.y, 14.0, row.h), 11.0, WHITE.a(0.5 * k)); }
            if (b.click || here && self.take) && !waits { chosen = Some(e.pick.clone()); }
        }
        self.ui.scroll_end(key);
        self.take = false;
        if self.pick > 0 && len > high { let y = (self.pick - 1) as f32 * LINE; if y < off || y > off + high - LINE { self.ui.scroll_to(key, (y - high / 2.0).max(0.0), false); self.ui.moving = true; } }
        let Some(pick) = chosen else {
            if (self.ui.pressed || self.ui.right) && self.menu.as_ref().is_some_and(|m| m.born < self.ui.time) && !r.has(self.ui.mouse) { self.menu = None; if self.ui.right { self.right_in = 2; } }
            return;
        };
        match pick {
            Pick::Sub(mut new) => { self.ui.scroll_to(key, 0.0, true); self.pick = 0; new.insert(0, entry(CARET_LEFT_BOLD, "Back", Pick::Up(list))); if let Some(m) = &mut self.menu { m.list = new; } return }
            Pick::Up(old) => { self.pick = 0; if let Some(m) = &mut self.menu { m.list = old; } return }
            Pick::Do(Do::Playlists(video)) => { if let Some(m) = &mut self.menu { m.waits = video.clone(); } self.out.push(Do::Playlists(video)); return }
            Pick::Do(d) => self.out.push(d),
            Pick::Visit(go) => self.visit(go),
            Pick::Ask(title, button, text, about) => self.start_ask(title, button, &text, about),
            Pick::Copy(s) => { crate::clip::set(&s); self.say("Link copied"); }
        }
        self.menu = None;
    }

    // ---------- questions ----------

    fn start_ask(&mut self, title: &'static str, button: &'static str, text: &str, about: About) {
        let mut edit = Edit::default();
        edit.set(text);
        edit.all();
        (self.ask, self.ui.focus) = (Some(Ask { title, button, edit, about }), ASK);
    }

    fn ask_done(&mut self) {
        let Some(a) = self.ask.take_if(|a| !a.edit.s.trim().is_empty()) else { return };
        self.ui.focus = 0;
        let name = a.edit.s.trim().to_string();
        self.out.push(match a.about { About::NewList(video) => Do::NewList { name, video }, About::Rename(list) => Do::Rename { list, name } });
    }

    fn ask_box(&mut self, all: R, tint: &Tint) {
        let Some(mut a) = self.ask.take() else { return };
        self.ui.cover(all);
        self.ui.g.fill(all, 0.0, BLACK.a(0.45));
        let r = R::new(all.cx() - 210.0, all.cy() - 100.0, 420.0, 200.0);
        self.ui.g.shadow(r.off(0.0, 14.0), 60.0, BLACK.a(0.6));
        self.ui.g.fill(r, 24.0, tint.panel);
        self.ui.g.glass(r, 24.0, 1.4);
        self.ui.g.text(a.title, R::new(r.x + 26.0, r.y + 20.0, r.w - 52.0, 30.0), t(21.0, 800), WHITE);
        let f = R::new(r.x + 24.0, r.y + 64.0, r.w - 48.0, 44.0);
        self.ui.g.fill(f, 14.0, tint.well.a(0.6));
        self.ui.g.stroke(f, 14.0, tint.accent.a(0.6), 1.3);
        a.edit.draw(&mut self.ui, ASK, R::new(f.x + 16.0, f.y, f.w - 32.0, f.h), t(15.0, 500), WHITE, tint.accent, "Name");
        let (button, ready) = (a.button, !a.edit.s.trim().is_empty());
        self.ask = Some(a);
        if self.pill(id("askno"), R::new(r.r() - 244.0, r.b() - 62.0, 100.0, 42.0), "Cancel", None, false, tint) { (self.ask, self.ui.focus) = (None, 0); }
        else if self.pill(id("askyes"), R::new(r.r() - 134.0, r.b() - 62.0, 110.0, 42.0), button, None, ready, tint) { self.ask_done(); }
        else if self.ui.focus == 0 { self.ui.focus = ASK; } // a click beside the field: there is nothing else to type into
    }

    // ---------- settings ----------

    fn settings_page(&mut self, r: R, view: R, tint: &Tint) {
        let mut s = self.settings;
        let w = r.w.min(760.0);
        let r = R::new(r.x + (r.w - w) / 2.0, r.y, w, r.h);
        let off = self.ui.scroll(PAGE, view, self.settings_len, false);
        let mut y = TOP - off;
        self.ui.g.text("Settings", R::new(r.x, y + 14.0, r.w, 52.0), t(38.0, 800), WHITE);
        y += 84.0;
        let part = |ui: &mut Ui, y: f32, title: &str| { ui.g.text(title, R::new(r.x + 4.0, y, w, 24.0), t(17.0, 700), WHITE.a(0.9)); y + 34.0 };
        y = part(&mut self.ui, y, "Playing");
        for (n, title, text, on) in [
            ("sent", "Play songs right after they are sent from the browser", "Off: it waits here until you press play, or plays next if music is on.", &mut s.play_sent),
            ("skip", "Skip talking in music videos", "Skits and breaks without music, as marked at sponsor.ajax.app.", &mut s.skip),
            ("lyrics", "Lyrics that follow the song", "Looked up at lrclib.net by title, artist, album and length.", &mut s.lyrics),
            ("explicit", "Hide explicit songs", "Leaves songs marked with an E out of pages and the queue.", &mut s.hide_explicit),
            ("", "The window", "", &mut false),
            ("tray", "Keep playing in the tray", "Closing the window leaves RustTube next to the clock. Off: closing it quits.", &mut s.tray),
            ("start", "Start with Windows", "It waits in the tray, so it opens at once.", &mut s.autostart),
            ("popup", "Show each new song for a moment", "The small player comes up at the tray when no window is open.", &mut s.popup),
            ("discord", "Show songs on Discord", "Your profile shows what you are listening to. Needs the Discord app, not its website.", &mut s.discord),
            ("", "Looks", "", &mut false),
            ("winrust", "Wear the colours of WinRust", "Background, words and buttons follow the look you choose there, and change with it at once.", &mut s.winrust),
        ] {
            if n == "winrust" && !self.desk { continue }
            if n.is_empty() { y = part(&mut self.ui, y + 18.0, title); continue }
            let c = R::new(r.x, y, w, 70.0);
            let b = self.ui.button(id(("set", n)), c);
            self.ui.g.fill(c, 18.0, WHITE.a(0.035 * b.h));
            self.ui.g.glass(c, 18.0, 0.9);
            self.ui.g.text(title, R::new(c.x + 22.0, c.y + 13.0, c.w - 120.0, 22.0), t(15.0, 600), WHITE.a(0.96));
            self.ui.g.text(text, R::new(c.x + 22.0, c.y + 36.0, c.w - 120.0, 20.0), t(13.0, 400), WHITE.a(0.6));
            if b.click { *on = !*on; }
            let k = self.ui.ease(id(("seton", n)), *on as u8 as f32, 0.2);
            let sw = R::new(c.r() - 70.0, c.cy() - 14.0, 48.0, 28.0);
            self.ui.g.fill(sw, 14.0, WHITE.a(0.16).mix(tint.accent, k));
            self.ui.g.fill(R::new(sw.x + 4.0 + 20.0 * k, sw.y + 4.0, 20.0, 20.0), 10.0, SNOW.mix(COAL, k));
            y += 78.0;
        }

        let c = R::new(r.x, y, w, 132.0);
        self.ui.g.glass(c, 18.0, 0.9);
        self.ui.g.text("Colour of the buttons", R::new(c.x + 22.0, c.y + 14.0, 260.0, 22.0), t(15.0, 600), WHITE.a(0.96));
        self.ui.g.text(if s.accent == 0 && self.look.is_some() { "From WinRust" } else { ACCENTS[s.accent].0 }, R::new(c.r() - 222.0, c.y + 14.0, 200.0, 22.0), t(13.0, 500).right(), WHITE.a(0.6));
        for (i, (name, rgb)) in ACCENTS.iter().enumerate() {
            let d = R::new(c.x + 22.0 + i as f32 * 42.0, c.y + 44.0, 30.0, 30.0);
            let b = self.ui.button(id(("accent", name)), d);
            let z = d.zoom(1.0 + 0.08 * b.h);
            if i == 0 { self.ui.g.grad(z, 15.0, C(1.0, 0.60, 0.70, 1.0), C(0.55, 0.70, 1.0, 1.0), true); } else { self.ui.g.fill(z, 15.0, C(rgb[0], rgb[1], rgb[2], 1.0)); }
            if s.accent == i { self.ui.g.stroke(d.pad(-4.0), 19.0, WHITE, 2.0); }
            if b.click { s.accent = i; }
        }
        self.ui.g.text("Size", R::new(c.x + 22.0, c.y + 92.0, 120.0, 24.0), t(15.0, 600), WHITE.a(0.96));
        for (i, (label, by)) in [("\u{2212}", -0.1f32), ("+", 0.1)].into_iter().enumerate() {
            let d = R::new(c.r() - 138.0 + i as f32 * 82.0, c.y + 88.0, 34.0, 34.0);
            let b = self.ui.button(id(("zoom", i)), d);
            self.ui.g.fill(d, 17.0, WHITE.a(0.08 + 0.10 * b.h));
            self.ui.g.text(label, d, t(18.0, 600).center(), WHITE);
            if b.click { s.zoom = ((s.zoom + by) * 10.0).round().clamp(7.0, 16.0) / 10.0; }
        }
        self.ui.g.text(&format!("{:.0} %", s.zoom * 100.0), R::new(c.r() - 104.0, c.y + 88.0, 48.0, 34.0), t(13.5, 600).center(), WHITE.a(0.9));
        y += 150.0;

        y = part(&mut self.ui, y + 10.0, "Sound");
        let c = R::new(r.x, y, w, 300.0);
        self.ui.g.glass(c, 18.0, 0.9);
        let mut x = c.x + 20.0;
        let mut row = c.y + 18.0;
        for (name, bands) in PRESETS {
            let pw = self.ui.g.measure(name, 200.0, t(13.0, 600)).0 + 26.0;
            if x + pw > c.r() - 16.0 { (x, row) = (c.x + 20.0, row + 38.0); }
            let p = R::new(x, row, pw, 31.0);
            x += pw + 7.0;
            let b = self.ui.button(id(("preset", name)), p);
            let on = s.eq == bands;
            self.ui.g.fill(p, 15.5, if on { tint.accent } else { WHITE.a(0.05 + 0.07 * b.h) });
            self.ui.g.text(name, p, t(13.0, 600).center(), if on { COAL } else { WHITE.a(0.86) });
            if b.click { s.eq = bands; }
        }
        let gap = (c.w - 60.0) / 10.0;
        for (i, name) in BANDS.iter().enumerate() {
            let g = R::new(c.x + 30.0 + i as f32 * gap, c.y + 104.0, gap, 150.0);
            let (hit, at) = self.ui.drag_up(id(("band", i)), g);
            if let Some(f) = at { let v = ((f * 24.0 - 12.0) * 2.0).round() / 2.0; s.eq[i] = if v.abs() < 0.8 { 0.0 } else { v }; }
            let f = self.ui.ease(id(("bandat", i)), (s.eq[i] + 12.0) / 24.0, 0.12);
            let line = R::new(g.cx() - 2.5, g.y, 5.0, g.h);
            self.ui.g.fill(line, 2.5, WHITE.a(0.13));
            let (mid, top) = (line.y + line.h * 0.5, line.y + line.h * (1.0 - f));
            self.ui.g.fill(R::new(line.x, top.min(mid), 5.0, (top - mid).abs()), 2.5, tint.accent.a(0.9));
            let k = 15.0 + 4.0 * hit.h;
            self.ui.g.fill(R::new(g.cx() - k / 2.0, top - k / 2.0, k, k), k / 2.0, WHITE);
            self.ui.g.text(name, R::new(g.x, g.b() + 10.0, g.w, 16.0), t(11.5, 500).center(), WHITE.a(0.6));
            if hit.h > 0.05 { self.ui.g.text(&format!("{:+.1}", s.eq[i]), R::new(g.x, g.y - 20.0, g.w, 16.0), t(11.5, 600).center(), WHITE.a(0.9 * hit.h)); }
        }
        y += 318.0;

        let steps = ["1.  In Chrome open chrome://extensions, in Edge edge://extensions.", "2.  Switch on Developer mode, then choose \u{201C}Load unpacked\u{201D}.", "3.  Choose the folder that this button opens. YouTube and YouTube Music then have a \u{201C}Send to RustTube\u{201D} button."];
        let hs = steps.map(|s| self.ui.g.measure(s, w - 44.0, t(13.5, 400).lines(3)).1 + 6.0);
        let c = R::new(r.x, y + 8.0, w, 138.0 + hs.iter().sum::<f32>());
        self.ui.g.glass(c, 18.0, 0.9);
        self.ui.g.text("Send songs from your browser", R::new(c.x + 22.0, c.y + 18.0, c.w - 44.0, 24.0), t(17.0, 700), WHITE);
        let mut at = c.y + 52.0;
        for (line, h) in steps.into_iter().zip(hs) { self.ui.g.text(line, R::new(c.x + 22.0, at, c.w - 44.0, h), t(13.5, 400).lines(3), WHITE.a(0.72)); at += h; }
        if self.pill(id("extension"), R::new(c.x + 22.0, at + 12.0, 180.0, 46.0), "Open the folder", None, true, tint) { self.out.push(Do::Extension); }
        self.settings_len = c.b() + off - TOP + if self.player.track.is_some() { 140.0 } else { 40.0 };
        self.ui.scroll_end(PAGE);
        if s != self.settings { self.settings = s; self.out.push(Do::Settings(s)); }
    }

    // ---------- the small player ----------

    /// How large it is, in DIPs.
    pub const SMALL: (f32, f32) = (392.0, 148.0);

    /// What the tray icon opens: the song and its controls, nothing else.
    fn small(&mut self, all: R, tint: &Tint) {
        self.ui.g.stroke(all.pad(0.5), 8.0, WHITE.a(0.13), 1.0);
        let k = self.ui.spring(id("smallin"), 1.0, 0.32, 1.0);
        let down = (1.0 - k) * 16.0;
        if self.round("away", X_BOLD, R::new(all.r() - 36.0, 8.0, 28.0, 28.0), false, k * 0.8, tint) { self.act = Some(WinAct::Close); }
        if self.round("whole", ARROWS_OUT_SIMPLE_BOLD, R::new(all.r() - 68.0, 6.0, 32.0, 32.0), false, k, tint) { self.act = Some(WinAct::Full); }
        if self.ui.wheel.1 != 0.0 {
            self.set_volume(self.player.volume - self.ui.wheel.1 / 116.0 * 0.05);
            self.say(&format!("Volume {:.0} %", self.player.volume * 100.0));
        }
        let trouble = match &self.status { Status::SignedOut | Status::Blocked => Some(("Sign in first", "YouTube Music needs your account.")), Status::Down(_) => Some(("No connection", "YouTube Music can't be reached right now.")), _ => None };
        let Some(tr) = self.player.track.clone().filter(|_| trouble.is_none_or(|t| t.0 != "Sign in first")) else {
            let (title, text) = trouble.unwrap_or(("Nothing playing", "Open RustTube and pick a song."));
            self.ui.g.text(title, R::new(24.0, 34.0 + down, all.w - 80.0, 26.0), t(19.0, 700), WHITE.a(k));
            self.ui.g.text(text, R::new(24.0, 62.0 + down, all.w - 80.0, 20.0), t(13.0, 400), WHITE.a(0.62 * k));
            if self.pill(id("smallopen"), R::new(24.0, 92.0 + down, 160.0, 38.0), "Open RustTube", None, true, tint) { self.act = Some(WinAct::Full); }
            return;
        };
        let a = R::new(16.0, 16.0 + down, 90.0, 90.0);
        self.halo(&tr.art, a.off(0.0, 5.0), 0.8 * k);
        self.art(&tr.art, a, 14.0, k);
        let hit = self.ui.button(id("smallcover"), a);
        self.ui.g.fill(a, 14.0, BLACK.a(0.45 * hit.h));
        self.ui.g.icon(ARROWS_OUT_SIMPLE_BOLD, a, 20.0, SNOW.a(hit.h));
        if hit.click { self.act = Some(WinAct::Full); }
        let x = a.r() + 16.0;
        let tx = R::new(x, 16.0 + down, all.r() - x - 108.0, 21.0);
        if self.note.as_ref().is_some_and(|n| n.1.elapsed().as_secs_f32() > 4.0) { self.note = None; }
        let note = self.note.as_ref().map(|n| (n.0.clone(), n.1.elapsed().as_secs_f32()));
        if let Some(n) = &note { self.ui.wake_in(4.02 - n.1); }
        let (title, line) = if self.player.ad { ("Ad playing".into(), "Your music continues right after".into()) } else if self.still { ("Still listening?".into(), "YouTube Music paused. Press play to go on.".into()) } else { (tr.title.clone(), tr.by()) };
        self.ui.g.text(&title, tx, t(15.0, 700), WHITE.a(k));
        self.ui.g.text(note.as_ref().map_or(&line, |n| &n.0), R::new(x, tx.y + 21.0, all.r() - x - 20.0, 21.0), t(12.5, 400), if note.is_some() { tint.accent } else { WHITE.a(0.62) }.a(k));
        if !self.player.ad { self.heart("small", &tr, R::new(all.r() - 100.0, 6.0, 32.0, 32.0), k, tint); }
        self.transport((x + (all.r() - 16.0 - x) / 2.0, 80.0 + down), 0.74, k, tint);
        let st = t(11.5, 500);
        let now = self.seek.map_or(self.player.now(), |f| f * self.player.secs);
        self.ui.g.text(&clock(now), R::new(16.0, 119.0 + down, 44.0, 16.0), st, WHITE.a(0.55 * k));
        self.ui.g.text(&clock(self.player.secs), R::new(all.r() - 60.0, 119.0 + down, 44.0, 16.0), st.right(), WHITE.a(0.55 * k));
        self.scrub("small", R::new(62.0, 123.0 + down, all.w - 124.0, 8.0), k, false, tint);
    }

    /// The small player comes up: from a little below, every time.
    pub fn greet_small(&mut self) {
        self.ui.place(id("smallin"), 0.0);
        (self.menu, self.ask, self.seek, self.carried) = (None, None, None, None);
        self.ui.focus = 0; // what is typed now is not for a field in the other window
    }

    // ---------- messages ----------

    fn notice(&mut self, all: R, tint: &Tint) {
        if self.still {
            let r = R::new(all.cx() - 210.0, all.h * 0.5 - 90.0, 420.0, 180.0);
            self.ui.cover(all);
            self.ui.g.fill(all, 0.0, BLACK.a(0.5));
            self.ui.g.shadow(r.off(0.0, 14.0), 60.0, BLACK.a(0.6));
            self.ui.g.fill(r, 26.0, tint.panel);
            self.ui.g.glass(r, 26.0, 1.4);
            self.ui.g.text("Still listening?", R::new(r.x, r.y + 28.0, r.w, 32.0), t(24.0, 800).center(), WHITE);
            self.ui.g.text("YouTube Music paused because it has been a while.", R::new(r.x + 20.0, r.y + 64.0, r.w - 40.0, 22.0), t(14.0, 400).center(), WHITE.a(0.66));
            if self.pill(id("still"), R::new(r.cx() - 80.0, r.y + 108.0, 160.0, 46.0), "Keep playing", None, true, tint) { self.keep_playing(); }
        }
        let Some((text, at)) = self.note.clone() else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 4.0 { self.note = None; return }
        // it only moves while it comes and goes
        if age < 0.22 || age > 3.6 { if !self.ui.calm { self.ui.moving = true; } self.ui.wake_in(4.02 - age); } else { self.ui.wake_in(3.61 - age); }
        let k = if self.ui.calm { 1.0 } else { ((age + 0.02) / 0.22).min((4.0 - age) / 0.4).clamp(0.0, 1.0) };
        let w = self.ui.g.measure(&text, 600.0, t(14.0, 600)).0 + 44.0;
        let r = R::new(all.cx() - w / 2.0, all.b() - 168.0 + 10.0 * (1.0 - k), w, 42.0);
        self.ui.g.shadow(r.off(0.0, 6.0), 26.0, BLACK.a(0.5 * k));
        self.ui.g.fill(r, 21.0, C(0.10, 0.10, 0.12, 0.97 * k));
        self.ui.g.glass(r, 21.0, 1.3 * k);
        self.ui.g.text(&text, r, t(14.0, 600).center(), SNOW.a(0.95 * k));
    }
}

/// A colour for the buttons from the settings. They are light ones, made for a dark ground: on a light one they are taken down until they can be read.
pub fn chosen(accent: usize, light: bool) -> C {
    let [r, g, b] = ACCENTS[accent].1;
    if light { C(r, g, b, 1.0).mix(BLACK, 0.6) } else { C(r, g, b, 1.0) }
}

const CELL: f32 = 178.0;
/// The height the row of filters takes.
const CHIPS: f32 = 56.0;

/// The song behind a cover. The line under it reads "Song • Artist" or "Channel • 71K views".
fn song_of(c: &Card) -> Track {
    let by = c.sub.split(" • ").find(|p| !matches!(*p, "Song" | "Video" | "Single" | "Episode")).unwrap_or("").to_string();
    Track { id: c.video.clone(), title: c.title.clone(), art: c.art.clone(), list: c.list.clone(), artists: vec![Link { name: by, id: String::new() }], ..Default::default() }
}

/// How many names of places go side by side, and how high one is with the gap under it.
fn tiles_of(w: f32) -> usize { ((w + 12.0) / 212.0).floor().max(1.0) as usize }
const TILE: f32 = 56.0;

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
        Row::Tiles(t) => t.len().div_ceil(tiles_of(w)) as f32 * TILE,
    }
}

fn greeting() -> String {
    let h = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour;
    match h { 5..=11 => "Good morning", 12..=17 => "Good afternoon", 18..=22 => "Good evening", _ => "Up late" }.into()
}
