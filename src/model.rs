//! What the screens show. The YouTube Music side fills these in; the screens know nothing about where they come from.
use std::time::Instant;

/// A name that leads to a page.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Link { pub name: String, pub id: String }

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<Link>,
    pub album: Link,
    pub secs: u32,
    pub art: String,
    pub explicit: bool,
    /// The list it plays from: what comes next follows this list.
    pub list: String,
    /// Its place in a playlist that has the same song more than once.
    pub entry: String,
    pub liked: Option<bool>,
}

impl Track {
    pub fn by(&self) -> String { self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Kind { #[default] Playlist, Album, Artist, Song }

/// Something with a cover that opens a page or plays.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Card {
    pub kind: Kind,
    pub title: String,
    pub sub: String,
    pub art: String,
    /// The page to open; empty for a song.
    pub id: String,
    pub video: String,
    /// What the play button starts.
    pub list: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row { Cards(Vec<Card>), Tracks(Vec<Track>) }

#[derive(Clone, Debug, PartialEq)]
pub struct Shelf { pub title: String, pub over: String, pub row: Row, pub more: Option<Go> }

/// The top of an album, playlist or artist page.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Head { pub kind: Kind, pub title: String, pub by: Vec<Link>, pub facts: String, pub note: String, pub art: String, pub list: String, pub video: String }

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Page { pub head: Option<Head>, pub shelves: Vec<Shelf>, pub tracks: Vec<Track>, pub next: String }

/// Where the main area is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Go { Home, Explore, Library, Search(String), Page { id: String, params: String } }

#[derive(Clone, Debug)]
pub enum Load<T> { Wait, Ready(T), Failed(String) }

#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub at: f32, pub text: String }

#[derive(Clone, Debug, PartialEq)]
pub enum Lyrics { Unknown, Loading, None, Plain(String), Timed(Vec<Line>) }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Repeat { #[default] Off, All, One }

pub struct Player {
    pub track: Option<Track>,
    pub playing: bool,
    pub waiting: bool,
    /// Position at `seen`; the screens run the clock on from there.
    pub pos: f32,
    pub seen: Instant,
    pub secs: f32,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub ad: bool,
    pub queue: Vec<Track>,
    /// The queue before it was shuffled.
    pub plain: Vec<Track>,
    pub more: Option<crate::queue::More>,
    /// The page has this song loaded; otherwise it has to be loaded before it can play.
    pub loaded: bool,
    pub index: usize,
}

impl Default for Player {
    fn default() -> Self {
        Player { track: None, playing: false, waiting: false, pos: 0.0, seen: Instant::now(), secs: 0.0, volume: 1.0, shuffle: false, repeat: Repeat::Off, ad: false, queue: vec![], plain: vec![], more: None, loaded: false, index: 0 }
    }
}

impl Player {
    pub fn now(&self) -> f32 {
        let run = if self.playing && !self.waiting { self.seen.elapsed().as_secs_f32() } else { 0.0 };
        (self.pos + run).min(self.secs.max(self.pos))
    }
}

pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The line being sung at `t`; None before the first.
pub fn line_at(lines: &[Line], t: f32) -> Option<usize> { lines.partition_point(|l| l.at <= t).checked_sub(1) }

/// What the screens ask the music side to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Open(Go),
    More(Go, String),
    Play { video: String, list: String, shuffle: bool },
    QueueTo(usize),
    Toggle,
    Next,
    Prev,
    Seek(f32),
    Volume(f32),
    Shuffle,
    Repeat,
    Like,
    Suggest(String),
    Lyrics(Track),
    ShowSite(bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        assert_eq!((clock(0.0), clock(65.9), clock(3725.0)), ("0:00".into(), "1:05".into(), "1:02:05".into()));
    }

    #[test]
    fn the_sung_line() {
        let l: Vec<Line> = [1.0, 4.0, 9.0].map(|at| Line { at, text: String::new() }).into();
        assert_eq!([0.5, 1.0, 3.9, 4.0, 99.0].map(|t| line_at(&l, t)), [None, Some(0), Some(0), Some(1), Some(2)]);
    }
}
