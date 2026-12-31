//! What plays and what comes after it: next, previous, shuffle, repeat, and where more songs come from.
use crate::model::*;

/// Where the queue goes on when it runs low.
#[derive(Clone, Debug, PartialEq)]
pub enum More { Token(String), Radio { list: String, params: String } }

impl Player {
    /// The place that comes next. `by_itself`: the song ended, nobody pressed anything.
    pub fn after(&self, by_itself: bool) -> Option<usize> {
        if by_itself && self.repeat == Repeat::One { return Some(self.index).filter(|i| *i < self.queue.len()) }
        if self.index + 1 < self.queue.len() { return Some(self.index + 1) }
        (self.repeat == Repeat::All && !self.queue.is_empty()).then_some(0)
    }

    pub fn before(&self) -> Option<usize> {
        if self.index > 0 && self.index < self.queue.len() { return Some(self.index - 1) }
        (self.repeat == Repeat::All && !self.queue.is_empty()).then(|| self.queue.len() - 1)
    }

    /// A new list to play, at its song `at`.
    pub fn take(&mut self, tracks: Vec<Track>, at: usize, more: Option<More>) {
        self.index = at.min(tracks.len().saturating_sub(1));
        (self.queue, self.more, self.shuffle) = (tracks, more, false);
        self.plain.clear();
    }

    /// More songs for the end of the queue; ones that are in it already are left out.
    pub fn extend(&mut self, tracks: Vec<Track>, more: Option<More>) {
        let new: Vec<Track> = tracks.into_iter().filter(|t| !self.queue.iter().any(|q| q.id == t.id)).collect();
        if self.shuffle { self.plain.extend(new.iter().cloned()); }
        self.queue.extend(new);
        self.more = more;
    }

    pub fn runs_low(&self) -> bool { self.more.is_some() && self.queue.len().saturating_sub(self.index) <= 5 }

    /// Shuffles what is still to come, or puts everything back in order around the song that plays.
    pub fn turn_shuffle(&mut self, seed: u64) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.plain = self.queue.clone();
            let (first, mut s) = (self.index + 1, seed | 1);
            for i in (first + 1..self.queue.len()).rev() {
                s ^= s << 13; s ^= s >> 7; s ^= s << 17;
                self.queue.swap(i, first + (s % (i - first + 1) as u64) as usize);
            }
        } else if !self.plain.is_empty() {
            let here = self.queue.get(self.index).map(|t| (t.id.clone(), t.entry.clone()));
            self.queue = std::mem::take(&mut self.plain);
            self.index = here.and_then(|(id, entry)| self.queue.iter().position(|t| t.id == id && t.entry == entry)).unwrap_or(0);
        }
    }

    pub fn turn_repeat(&mut self) {
        self.repeat = match self.repeat { Repeat::Off => Repeat::All, Repeat::All => Repeat::One, Repeat::One => Repeat::Off };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(ids: &str) -> Vec<Track> { ids.chars().map(|c| Track { id: c.into(), ..Default::default() }).collect() }
    fn ids(p: &Player) -> String { p.queue.iter().map(|t| t.id.as_str()).collect() }
    fn player(q: &str, at: usize) -> Player { let mut p = Player::default(); p.take(list(q), at, None); p }

    #[test]
    fn next_and_previous_with_every_repeat() {
        let mut p = player("abc", 2);
        assert_eq!((p.after(true), p.after(false), p.before()), (None, None, Some(1)));
        p.turn_repeat();
        assert_eq!((p.repeat, p.after(true), p.after(false)), (Repeat::All, Some(0), Some(0)));
        p.turn_repeat();
        assert_eq!((p.repeat, p.after(true)), (Repeat::One, Some(2)), "a song on repeat starts again by itself");
        p.index = 0;
        assert_eq!(p.after(false), Some(1), "but pressing next leaves it");
        let empty = Player::default();
        assert_eq!((empty.after(true), empty.before()), (None, None));
    }

    #[test]
    fn shuffle_keeps_what_was_played_and_comes_back_in_order() {
        let mut p = player("abcdefghijklmnop", 3);
        p.turn_shuffle(12345);
        assert_eq!(&ids(&p)[..4], "abcd");
        assert_ne!(ids(&p), "abcdefghijklmnop");
        let mut sorted: Vec<char> = ids(&p).chars().collect();
        sorted.sort();
        assert_eq!(sorted.into_iter().collect::<String>(), "abcdefghijklmnop", "nothing lost, nothing twice");
        p.index = 7;
        let now = p.queue[7].id.clone();
        p.extend(list("xya"), None);
        p.turn_shuffle(1);
        assert_eq!((ids(&p).as_str(), p.queue[p.index].id.clone()), ("abcdefghijklmnopxy", now));
    }

    #[test]
    fn a_short_queue_asks_for_more_once_there_is_a_source() {
        let mut p = player("abcdefgh", 2);
        assert!(!p.runs_low());
        p.more = Some(More::Token("t".into()));
        assert!(!p.runs_low());
        p.index = 3;
        assert!(p.runs_low());
    }
}
