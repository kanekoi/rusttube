//! Input and motion: who is under the mouse, springs that can be redirected at any moment, scrolling, text entry.
use crate::gfx::*;
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}};

pub type Id = u64;

pub fn id(parts: impl Hash) -> Id {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish() | 1
}

/// A spring described the way a designer thinks: how fast it responds (seconds) and how much it is damped (1 = no bounce).
#[derive(Clone, Copy, Debug)]
pub struct Spring { pub x: f32, pub v: f32, pub to: f32, pub response: f32, pub damping: f32 }

impl Spring {
    pub fn at(x: f32) -> Spring { Spring { x, v: 0.0, to: x, response: 0.32, damping: 1.0 } }

    /// Moves on by `dt`; false once it has come to rest on its target.
    pub fn step(&mut self, dt: f32) -> bool {
        let w = std::f32::consts::TAU / self.response.max(0.01);
        let mut left = dt.min(0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            self.v += (w * w * (self.to - self.x) - 2.0 * self.damping * w * self.v) * h;
            self.x += self.v * h;
            left -= h;
        }
        let span = self.to.abs().max(1.0);
        if (self.to - self.x).abs() < 0.0008 * span && self.v.abs() < 0.008 * span {
            (self.x, self.v) = (self.to, 0.0);
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key { Left, Right, Up, Down, Home, End, Back, Del, Enter, Esc, Tab, Space, PageUp, PageDown, Again, Char(char), /** A character typed, in order with the other keys. */ Type(char) }

#[derive(Clone, Copy, Debug)]
pub struct Press { pub key: Key, pub ctrl: bool, pub shift: bool, pub alt: bool }

/// What a control reports: under the mouse, held, clicked this frame, and the two as eased 0..1 values.
#[derive(Clone, Copy, Default)]
pub struct Hit { pub over: bool, pub held: bool, pub click: bool, pub menu: bool, pub h: f32, pub p: f32 }

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Cursor { #[default] Arrow, Hand, Text }

struct Scroll { pos: Spring, max: f32, sideways: bool, view: R }

pub struct Ui {
    pub g: Gfx,
    pub mouse: (f32, f32),
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub right: bool,
    /// Where the button went down.
    pub press: (f32, f32),
    pub wheel: (f32, f32),
    /// The wheel moved in fine steps (a touchpad): follow it exactly instead of easing.
    pub fine: bool,
    pub keys: Vec<Press>,
    /// Shift is held.
    pub shift: bool,
    pub focus: Id,
    /// Who had the focus before this press took it away.
    pub had: Id,
    pub cursor: Cursor,
    pub dt: f32,
    pub time: f64,
    /// Seconds since the start by a real clock, for what repeats: `time` stands still while nothing is drawn.
    pub clock: f64,
    born: std::time::Instant,
    /// Something is still moving: draw another frame.
    pub moving: bool,
    pub calm: bool,
    /// How much of the scroll bars is to be seen: they fade with what they belong to.
    pub veil: f32,
    /// Seconds until a slow animation wants its next frame; the window sleeps until then.
    pub wake: f32,
    hot: Id,
    next_hot: Id,
    active: Id,
    wheel_to: [Id; 2],
    next_wheel: [Id; 2],
    springs: HashMap<Id, (Spring, u64)>,
    scrolls: HashMap<Id, Scroll>,
    clips: Vec<R>,
    frame: u64,
}

impl Ui {
    pub fn new(g: Gfx) -> Ui {
        Ui {
            g, mouse: (-1.0, -1.0), down: false, pressed: false, released: false, right: false, press: (0.0, 0.0), wheel: (0.0, 0.0), fine: false,
            keys: vec![], shift: false, focus: 0, had: 0, cursor: Cursor::Arrow, dt: 0.0, time: 0.0, clock: 0.0, born: std::time::Instant::now(), moving: false, calm: false, veil: 1.0, wake: f32::INFINITY,
            hot: 0, next_hot: 0, active: 0, wheel_to: [0; 2], next_wheel: [0; 2], springs: HashMap::new(), scrolls: HashMap::new(), clips: vec![], frame: 0,
        }
    }

    pub fn begin(&mut self, dt: f32) {
        self.frame += 1;
        self.dt = dt;
        self.time += dt as f64;
        self.clock = self.born.elapsed().as_secs_f64();
        self.moving = false;
        self.wake = f32::INFINITY;
        self.cursor = Cursor::Arrow;
        self.next_hot = 0;
        self.next_wheel = [0; 2];
        if self.pressed { (self.active, self.press) = (self.hot, self.mouse); self.had = std::mem::take(&mut self.focus); }
        for (k, amount) in [(0, self.wheel.1), (1, self.wheel.0)] {
            if amount == 0.0 { continue }
            if let Some(s) = self.scrolls.get_mut(&self.wheel_to[k]) {
                s.pos.to = (s.pos.to + amount).clamp(0.0, s.max);
                if self.fine { (s.pos.x, s.pos.v) = (s.pos.to, 0.0); }
            }
        }
        self.g.begin();
    }

    /// Ends the frame's input. True when the picture is not final yet and another frame is needed.
    pub fn finish(&mut self) -> bool {
        debug_assert!(self.clips.is_empty());
        let changed = self.next_hot != self.hot;
        self.hot = self.next_hot;
        self.wheel_to = self.next_wheel;
        if self.released { self.active = 0; }
        (self.pressed, self.released, self.right, self.wheel) = (false, false, false, (0.0, 0.0));
        self.keys.clear();
        if self.frame % 240 == 0 {
            let old = self.frame - 240;
            self.springs.retain(|_, s| s.1 > old);
        }
        self.moving || changed
    }

    /// Asks for another frame in `s` seconds: enough for small things that move all the time, at a fraction of the work.
    pub fn later(&mut self, s: f32) {
        if !self.calm { self.wake = self.wake.min(s); }
    }

    /// The same for what has to happen at a certain time even if animations are switched off.
    pub fn wake_in(&mut self, s: f32) { self.wake = self.wake.min(s.max(0.001)); }

    /// Whether this is what the mouse is on.
    pub fn hot(&self, i: Id) -> bool { self.hot == i }

    /// Nothing clickable under the mouse, so the window may be dragged from here.
    pub fn idle_spot(&self) -> bool { self.hot == 0 }

    fn visible(&self, r: R) -> R { self.clips.last().map_or(r, |c| c.and(r)) }

    /// Claims an area. Whatever claims the spot last is on top.
    pub fn claim(&mut self, i: Id, r: R) -> bool {
        if self.visible(r).has(self.mouse) { self.next_hot = i; }
        self.hot == i
    }

    /// Hides everything claimed so far under `r` from the mouse: for panels that lie on top.
    pub fn cover(&mut self, r: R) {
        if self.visible(r).has(self.mouse) { (self.next_hot, self.next_wheel) = (0, [0; 2]); }
    }

    pub fn button(&mut self, i: Id, r: R) -> Hit {
        let over = self.claim(i, r) && (self.active == 0 || self.active == i);
        let held = self.active == i && self.down && over;
        if over { self.cursor = Cursor::Hand; }
        Hit {
            over, held, click: self.released && self.active == i && over, menu: self.right && over,
            h: self.ease(id((i, "h")), over as u8 as f32, 0.18),
            p: self.ease(id((i, "p")), held as u8 as f32, if held { 0.08 } else { 0.28 }),
        }
    }

    /// The value on its way to `to`. The first time it is asked for it starts there.
    pub fn ease(&mut self, i: Id, to: f32, response: f32) -> f32 { self.spring(i, to, response, 1.0) }

    /// The same for colours that drift: 30 steps a second are enough for them, at half the work.
    pub fn drift(&mut self, i: Id, to: f32, response: f32) -> f32 {
        let moving = std::mem::take(&mut self.moving);
        let x = self.ease(i, to, response);
        if self.moving { self.later(1.0 / 30.0); }
        self.moving = moving;
        x
    }

    pub fn spring(&mut self, i: Id, to: f32, response: f32, damping: f32) -> f32 {
        let (dt, frame, calm) = (self.dt, self.frame, self.calm);
        let (s, seen) = self.springs.entry(i).or_insert((Spring::at(to), frame));
        (s.to, s.response, s.damping, *seen) = (to, response, damping, frame);
        if calm { (s.x, s.v) = (to, 0.0); }
        self.moving |= s.step(dt);
        s.x
    }

    /// Puts a spring somewhere at once, for things that arrive from a known place.
    pub fn place(&mut self, i: Id, x: f32) {
        self.springs.insert(i, (Spring::at(x), self.frame));
    }

    /// A slider: the value under the mouse while it is held.
    pub fn drag(&mut self, i: Id, r: R) -> (Hit, Option<f32>) {
        let over = self.claim(i, r) || self.active == i;
        let held = self.active == i && (self.down || self.released);
        if over { self.cursor = Cursor::Hand; }
        let hit = Hit { over, held, click: self.released && self.active == i, menu: false, h: self.ease(id((i, "h")), over as u8 as f32, 0.18), p: self.ease(id((i, "p")), held as u8 as f32, 0.2) };
        (hit, held.then(|| ((self.mouse.0 - r.x) / r.w).clamp(0.0, 1.0)))
    }

    /// The same standing up: 0 at the bottom, 1 at the top.
    pub fn drag_up(&mut self, i: Id, r: R) -> (Hit, Option<f32>) {
        let (hit, at) = self.drag(i, r);
        (hit, at.map(|_| ((r.b() - self.mouse.1) / r.h).clamp(0.0, 1.0)))
    }

    // ---------- scrolling ----------

    /// Opens a scrolling area `view` over content of length `len`; returns how far it is scrolled. Close it with `scroll_end`.
    pub fn scroll(&mut self, i: Id, view: R, len: f32, sideways: bool) -> f32 {
        let room = if sideways { view.w } else { view.h };
        let seen = self.visible(view);
        let s = self.scrolls.entry(i).or_insert(Scroll { pos: Spring::at(0.0), max: 0.0, sideways, view });
        (s.max, s.view) = ((len - room).max(0.0), view);
        (s.pos.to, s.pos.response) = (s.pos.to.clamp(0.0, s.max), 0.26);
        self.moving |= s.pos.step(self.dt);
        let (at, max) = (s.pos.x, s.max);
        if seen.has(self.mouse) && max > 0.0 { self.next_wheel[sideways as usize] = i; }
        self.clips.push(seen);
        // a sideways strip is only cut at its ends: glows and lifted covers may reach above and below it
        let up = self.clips.iter().rev().nth(1).copied().unwrap_or(view);
        self.g.clip(if sideways { R::new(view.x, up.y, view.w, up.h) } else { view });
        at
    }

    pub fn scroll_end(&mut self, i: Id) {
        self.clips.pop();
        self.g.unclip();
        let Some(s) = self.scrolls.get(&i) else { return };
        if s.sideways || s.max <= 0.0 { return }
        let (v, max, at) = (s.view, s.max, s.pos.x);
        let long = (v.h * v.h / (v.h + max)).max(36.0).min(v.h - 9.0); // there is always a little way left to drag
        let right = v.r().min(self.g.w - 8.0); // at the window's own edge the last few pixels resize it
        let track = R::new(right - 12.0, v.y + 4.0, v.r() - right + 12.0, v.h - 8.0);
        let bar = id((i, "bar"));
        let (hit, _) = self.drag(bar, track);
        if hit.held && self.down {
            let to = ((self.mouse.1 - track.y - long / 2.0) / (track.h - long)).clamp(0.0, 1.0) * max;
            if let Some(s) = self.scrolls.get_mut(&i) { (s.pos.to, s.pos.x, s.pos.v) = (to, to, 0.0); }
            self.moving = true;
        }
        let w = 4.0 + 3.0 * hit.h;
        self.g.fill(R::new(right - 3.0 - w, track.y + (track.h - long) * at / max, w, long), w / 2.0, WHITE.a((0.18 + 0.22 * hit.h) * self.veil));
    }

    pub fn scroll_by(&mut self, i: Id, d: f32) {
        if let Some(s) = self.scrolls.get_mut(&i) { s.pos.to = (s.pos.to + d).clamp(0.0, s.max); }
        self.moving = true;
    }

    pub fn scroll_to(&mut self, i: Id, to: f32, now: bool) {
        if let Some(s) = self.scrolls.get_mut(&i) {
            s.pos.to = to.clamp(0.0, s.max.max(to));
            if now { (s.pos.x, s.pos.v) = (s.pos.to, 0.0); }
        }
    }

    /// Whether its bar is being dragged, or was let go just now.
    pub fn pulled(&self, i: Id) -> bool { self.active == id((i, "bar")) }

    /// Where it is and how far it can go.
    pub fn scroll_at(&self, i: Id) -> (f32, f32) { self.scrolls.get(&i).map_or((0.0, 0.0), |s| (s.pos.x, s.max)) }

    pub fn clip(&mut self, r: R) {
        self.clips.push(self.visible(r));
        self.g.clip(r);
    }
    pub fn unclip(&mut self) {
        self.clips.pop();
        self.g.unclip();
    }
}

/// One line of text being edited. Positions are byte offsets on character boundaries.
#[derive(Default, Clone)]
pub struct Edit {
    pub s: String,
    pub at: usize,
    pub from: usize,
    scroll: f32,
    /// Just clicked into: the old text is selected, ready to be typed over, until the mouse is let go.
    fresh: bool,
}

impl Edit {
    pub fn set(&mut self, s: &str) { *self = Edit { s: s.into(), at: s.len(), from: s.len(), scroll: 0.0, fresh: false } }
    pub fn all(&mut self) { (self.from, self.at) = (0, self.s.len()) }
    pub fn range(&self) -> std::ops::Range<usize> { self.at.min(self.from)..self.at.max(self.from) }

    pub fn put(&mut self, text: &str) {
        let r = self.range();
        let room = 200usize.saturating_sub(self.s.chars().count() - self.s[r.clone()].chars().count()); // nothing here is ever that long
        let clean: String = text.chars().map(|c| if matches!(c, '\n' | '\t') { ' ' } else { c }).filter(|c| !c.is_control()).take(room).collect();
        self.s.replace_range(r.clone(), &clean);
        self.at = r.start + clean.len();
        self.from = self.at;
    }

    fn step(&self, right: bool, word: bool) -> usize {
        let one = |i: usize| if right { self.s[i..].chars().next().map_or(i, |c| i + c.len_utf8()) } else { self.s[..i].chars().next_back().map_or(i, |c| i - c.len_utf8()) };
        let next = |i: usize| if right { self.s[i..].chars().next() } else { self.s[..i].chars().next_back() };
        let mut i = one(self.at);
        if word {
            i = self.at;
            while next(i).is_some_and(char::is_whitespace) { i = one(i); }
            while next(i).is_some_and(|c| !c.is_whitespace()) { i = one(i); }
        }
        i
    }

    /// Handles an editing key; false when it means nothing to a text field.
    pub fn key(&mut self, p: Press) -> bool {
        let to = match p.key {
            Key::Left if !p.shift && !p.ctrl && self.at != self.from => self.range().start,
            Key::Right if !p.shift && !p.ctrl && self.at != self.from => self.range().end,
            Key::Left => self.step(false, p.ctrl),
            Key::Right => self.step(true, p.ctrl),
            Key::Home => 0,
            Key::End => self.s.len(),
            Key::Back | Key::Del => {
                if self.at == self.from { self.at = self.step(p.key == Key::Del, p.ctrl); }
                self.put("");
                return true;
            }
            _ => return false,
        };
        self.at = to;
        if !p.shift { self.from = to; }
        true
    }

    fn had_focus(&self, ui: &Ui, i: Id) -> bool { ui.had == i }
    fn utf16(&self, byte: usize) -> u32 { self.s[..byte].encode_utf16().count() as u32 }
    fn byte(&self, utf16: u32) -> usize {
        let mut n = 0;
        self.s.char_indices().find(|(_, c)| { let hit = n >= utf16; n += c.len_utf16() as u32; hit }).map_or(self.s.len(), |x| x.0)
    }

    /// Draws the field's text, selection and caret in `r`, and follows the mouse while field `i` is held.
    pub fn draw(&mut self, ui: &mut Ui, i: Id, r: R, st: T, c: C, accent: C, hint: &str) {
        const LONG: f32 = 4000.0;
        let over = ui.claim(i, r);
        if over { ui.cursor = Cursor::Text; }
        if !ui.down { self.fresh = false; }
        if over && ui.pressed && !self.had_focus(ui, i) && !self.s.is_empty() {
            (ui.active, ui.focus, self.fresh) = (i, i, true);
            self.all();
        } else if !self.fresh && (over && ui.pressed || ui.active == i && ui.down) {
            ui.active = i;
            let at = self.byte(ui.g.caret_at(&self.s, LONG, st, ui.mouse.0 - r.x + self.scroll));
            self.at = at;
            if ui.pressed && !ui.shift { self.from = at; }
            ui.focus = i;
        }
        let focused = ui.focus == i;
        let (x, from) = (ui.g.caret_x(&self.s, LONG, st, self.utf16(self.at)), ui.g.caret_x(&self.s, LONG, st, self.utf16(self.from)));
        self.scroll = self.scroll.clamp((x - r.w + 2.0).max(0.0), x.max(0.0));
        ui.clip(r);
        if self.s.is_empty() { ui.g.text(hint, r, st, c.a(0.45)); }
        if focused && x != from {
            ui.g.fill(R::new(r.x + x.min(from) - self.scroll, r.cy() - st.size * 0.72, (x - from).abs(), st.size * 1.44), 3.0, accent.a(0.38));
        }
        ui.g.text(&self.s, R::new(r.x - self.scroll, r.y, LONG, r.h), st, c);
        if focused {
            let on = (ui.clock * 1.06).fract() < 0.55 || ui.pressed;
            if on { ui.g.fill(R::new(r.x + x - self.scroll - 0.75, r.cy() - st.size * 0.66, 1.6, st.size * 1.32), 0.8, accent); }
        }
        ui.unclip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_settle_and_do_not_overshoot_when_critically_damped() {
        let mut s = Spring::at(0.0);
        (s.to, s.response) = (100.0, 0.3);
        let mut top: f32 = 0.0;
        for _ in 0..240 { s.step(1.0 / 60.0); top = top.max(s.x); }
        assert_eq!(s.x, 100.0);
        assert!(top <= 100.2, "{top}");
    }

    #[test]
    fn a_redirected_spring_keeps_its_speed() {
        let mut s = Spring::at(0.0);
        s.to = 100.0;
        for _ in 0..6 { s.step(1.0 / 60.0); }
        let v = s.v;
        s.to = -50.0;
        s.step(1.0 / 240.0);
        assert!(v > 0.0 && s.v > 0.0, "it must not stop dead when it turns round");
    }

    #[test]
    fn editing_respects_characters() {
        let mut e = Edit::default();
        e.put("Știi să");
        e.key(Press { key: Key::Back, ctrl: false, shift: false, alt: false });
        assert_eq!(e.s, "Știi s");
        e.key(Press { key: Key::Home, ctrl: false, shift: false, alt: false });
        e.key(Press { key: Key::Del, ctrl: false, shift: false, alt: false });
        assert_eq!(e.s, "tii s");
        e.all();
        e.put("Привет мир");
        e.key(Press { key: Key::Back, ctrl: true, shift: false, alt: false });
        assert_eq!(e.s, "Привет ");
    }

    #[test]
    fn utf16_positions_round_trip() {
        let mut e = Edit::default();
        e.set("a😀ș");
        for (i, _) in "a😀ș".char_indices() { assert_eq!(e.byte(e.utf16(i)), i); }
        assert_eq!(e.byte(99), e.s.len());
    }
}
