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
    /// YouTube Music shows it greyed out: it is in the list but cannot be played.
    pub gone: bool,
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
pub enum Row { Cards(Vec<Card>), Tracks(Vec<Track>), /** Names of kinds of music and other places to go. */ Tiles(Vec<Chip>) }

#[derive(Clone, Debug, PartialEq)]
pub struct Shelf { pub title: String, pub over: String, pub row: Row, pub more: Option<Go> }

/// The top of an album, playlist or artist page.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Head { /** The playlist's id if it is one of the listener's own and can be changed. */ pub own: String, pub kind: Kind, pub title: String, pub by: Vec<Link>, pub facts: String, pub note: String, pub art: String, pub list: String, pub video: String }

impl Head {
    /// Nothing but a title, like above the history.
    pub fn is_bare(&self) -> bool { self.kind != Kind::Artist && self.art.is_empty() && self.list.is_empty() && self.video.is_empty() && self.by.is_empty() }
}

/// A filter above a page: a kind of search result, or a mood on the home page.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip { pub label: String, pub go: Go, pub on: bool }

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Page { pub head: Option<Head>, pub chips: Vec<Chip>, pub shelves: Vec<Shelf>, pub tracks: Vec<Track>, pub next: String, /** What `next` brings are more rows of the list, not more shelves under it. */ pub rows_go_on: bool }

impl Page {
    /// Where the rest of the list comes from.
    pub fn rest(&self) -> String { if self.rows_go_on { self.next.clone() } else { String::new() } }
}

/// Where the main area is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Go { Home, Explore, Library, History, Settings, Search { q: String, params: String }, Page { id: String, params: String } }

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
    /// How fast it plays, 1 = as recorded.
    pub rate: f32,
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
    /// How many songs of the queue belong to the list that was started; what comes after them is radio.
    pub own: usize,
    /// Plays from the first to the second of these again and again.
    pub ab: (Option<f32>, Option<f32>),
}

impl Default for Player {
    fn default() -> Self {
        Player { track: None, playing: false, waiting: false, pos: 0.0, seen: Instant::now(), secs: 0.0, volume: 1.0, rate: 1.0, shuffle: false, repeat: Repeat::Off, ad: false, queue: vec![], plain: vec![], more: None, loaded: false, index: 0, own: 0, ab: (None, None) }
    }
}

impl Player {
    pub fn now(&self) -> f32 {
        let run = if self.playing && !self.waiting { self.seen.elapsed().as_secs_f32() * self.rate } else { 0.0 };
        (self.pos + run).min(self.secs.max(self.pos))
    }
}

pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The line being sung at `t`; None before the first.
pub fn line_at(lines: &[Line], t: f32) -> Option<usize> { lines.partition_point(|l| l.at <= t).checked_sub(1) }

/// When the music stops by itself.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Sleep { #[default] Off, AfterSong, At(Instant) }

/// What the screens ask the music side to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Open(Go),
    More(Go, String),
    Play { video: String, list: String, shuffle: bool },
    /// A list exactly as the screen shows it, from its song `at`; `next` is where the rest of it comes from.
    PlayRows { tracks: Vec<Track>, at: usize, next: String, shuffle: bool },
    /// Songs for the queue: right after the one that plays (`true`) or at its end. `AddList` names an album or playlist instead.
    Add(Vec<Track>, bool),
    AddList { list: String, name: String, next: bool },
    QueueTo(usize),
    /** The id makes sure: the queue may have moved on since the menu was opened. */
    QueueDrop(usize, String),
    QueueMove(usize, usize),
    QueueClear,
    Toggle,
    /// The same by a click on the song itself: the second half of a double click must not stop what the first has started.
    ToggleRow,
    Next,
    Prev,
    Seek(f32),
    Volume(f32),
    Shuffle,
    Repeat,
    Speed(f32),
    /// Plays from the first to the second of these again and again.
    Loop(Option<f32>, Option<f32>),
    Sleep(Sleep),
    /// The song with its heart as it is now.
    Like(Track),
    /// Which playlists this song can go into; then into which one it goes.
    Playlists(String),
    SaveTo { video: String, list: String, name: String },
    /// A new playlist, with a song in it if there is one; another name for one; a song out of one.
    NewList { name: String, video: String },
    Rename { list: String, name: String },
    TakeOut { list: String, track: Track },
    /// Mixes songs like the one that plays into what comes next.
    Blend,
    /// Puts an album or playlist into the library.
    Keep { list: String, name: String },
    Suggest(String),
    Lyrics(Track),
    ShowSite(bool),
    Settings(crate::settings::Settings),
    /// Opens the folder with the browser extension.
    Extension,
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
