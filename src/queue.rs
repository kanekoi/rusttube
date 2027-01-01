//! What plays and what comes after it: next, previous, shuffle, repeat, and where more songs come from.
use crate::model::*;

/// Where the queue goes on when it runs low.
#[derive(Clone, Debug, PartialEq)]
pub enum More { Token(String), Radio { list: String, params: String }, /** The rest of a page that was only loaded in part. */ Rows(String) }

impl More {
    /// The endless radio that follows a song.
    pub fn after(id: &str) -> More { More::Radio { list: format!("RDAMVM{id}"), params: String::new() } }
}

impl Player {
    /// The place that comes next. `by_itself`: the song ended, nobody pressed anything.
    pub fn after(&self, by_itself: bool) -> Option<usize> {
        if by_itself && self.repeat == Repeat::One { return Some(self.index).filter(|i| *i < self.queue.len()) }
        // "repeat all" means the list, not the radio songs that were added behind it
        if self.repeat == Repeat::All && self.own > 0 && self.index + 1 == self.own { return Some(0) }
        if self.index + 1 < self.queue.len() { return Some(self.index + 1) }
        (self.repeat == Repeat::All && !self.queue.is_empty()).then_some(0)
    }

    pub fn before(&self) -> Option<usize> {
        if self.index > 0 && self.index < self.queue.len() { return Some(self.index - 1) }
        (self.repeat == Repeat::All && !self.queue.is_empty()).then(|| if self.own > self.index { self.own } else { self.queue.len() } - 1)
    }

    /// A new list to play, at its song `at`.
    pub fn take(&mut self, tracks: Vec<Track>, at: usize, more: Option<More>) {
        self.index = at.min(tracks.len().saturating_sub(1));
        (self.own, self.queue, self.more, self.shuffle) = (tracks.len(), tracks, more, false);
        self.plain.clear();
    }

    /// The same in random order, from its song `at`. Switching shuffle off brings the list's own order back.
    pub fn take_shuffled(&mut self, tracks: Vec<Track>, at: usize, more: Option<More>, seed: u64) {
        self.take(tracks, at, more);
        (self.plain, self.shuffle) = (self.queue.clone(), true);
        if !self.queue.is_empty() { self.queue[..=self.index].rotate_right(1); }
        self.index = 0;
        self.mix(1, seed);
    }

    /// The list of `video`, which plays already, has come. What was put beside that song in the meantime stays beside it, and a listener who has
    /// gone on to one of those stays there.
    pub fn catch_up(&mut self, tracks: Vec<Track>, on: usize, more: Option<More>, video: &str, seed: u64) {
        let (mut before, was, shuffled) = (std::mem::take(&mut self.queue), self.index, self.shuffle);
        let here = before.iter().position(|t| t.id == video);
        let after = before.split_off(here.map_or(0, |h| h + 1));
        if here.is_some() { before.pop(); } // the song itself: the list brings it along
        self.take(tracks, on, more);
        // the list may know the song under another id (the audio instead of the video): it is still the one that plays
        if let Some(i) = self.queue.iter().position(|t| t.id == video) { self.index = i; } else if let Some(t) = self.queue.get_mut(self.index) { t.id = video.into(); }
        if shuffled { self.turn_shuffle(seed); } // only now come the added ones: they were meant to play next
        let (at, n, gone_on) = (self.index, before.len(), here.is_none() && !after.is_empty());
        self.add(after, true);
        self.add(before, true);
        self.move_to(at, at + n);
        self.index = if here.is_some() { at + was } else { at + if gone_on { 1 + was } else { 0 } };
    }

    /// Puts the songs of the list from place `first` on in random order. The radio behind the list stays behind it.
    fn mix(&mut self, first: usize, seed: u64) {
        let (last, mut s) = (if self.own > first { self.own } else { self.queue.len() }, seed | 1);
        for i in (first + 1..last).rev() {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            self.queue.swap(i, first + (s % (i - first + 1) as u64) as usize);
        }
    }

    /// More songs for the end of the queue; ones that are in it already are left out. Only a playlist may have a song twice.
    pub fn extend(&mut self, tracks: Vec<Track>, more: Option<More>, asked: &More, seed: u64) {
        let rows = matches!(asked, More::Rows(_));
        let new: Vec<Track> = tracks.into_iter().filter(|t| !self.queue.iter().any(|q| q.id == t.id && (!rows || q.entry == t.entry))).collect();
        let radio = matches!(asked, More::Radio { .. });
        // a page mark that has grown too old brings nothing new: that must not end the music. A radio that brings nothing new does,
        // or the two would ask each other for ever
        self.more = match (new.is_empty(), radio) {
            (true, true) => None,
            (true, false) if rows && more.as_ref().is_some_and(|m| m != asked) => more, // only songs that are here already: the list still goes on
            (true, false) => self.queue.last().map(|t| More::after(&t.id)),
            _ => more,
        };
        let all_own = !radio && self.own == self.queue.len();
        if self.shuffle { self.plain.extend(new.iter().cloned()); }
        self.queue.extend(new);
        if all_own { self.own = self.queue.len(); if self.shuffle { self.mix(self.index + 2, seed); } }
    }

    /// Puts songs right behind the one that plays, or at the end of what was asked for (before the radio that follows it).
    pub fn add(&mut self, tracks: Vec<Track>, next: bool) {
        let at = if next { self.index + 1 } else { self.own.max(self.index + 1) }.min(self.queue.len());
        if self.shuffle {
            let here = self.queue.get(self.index).and_then(|q| self.plain.iter().position(|t| t.id == q.id && t.entry == q.entry));
            let to = if next { here.map_or(self.plain.len(), |i| i + 1) } else { self.own.min(self.plain.len()) };
            self.plain.splice(to..to, tracks.iter().cloned());
        }
        if at <= self.own { self.own += tracks.len(); }
        self.queue.splice(at..at, tracks);
    }

    /// Mixes `tracks` into what comes next: one after every two songs.
    pub fn blend(&mut self, tracks: Vec<Track>) {
        let mut at = self.index + 3;
        for t in tracks.into_iter().filter(|t| !self.queue.iter().any(|q| q.id == t.id)).collect::<Vec<_>>() {
            if at > self.queue.len() { break }
            if self.shuffle { self.plain.push(t.clone()); }
            self.queue.insert(at, t);
            at += 3;
            self.own += 1;
        }
    }

    /// Takes a song out; the one that plays stays where it is.
    pub fn drop_at(&mut self, i: usize) {
        if i == self.index || i >= self.queue.len() { return }
        let t = self.queue.remove(i);
        if let Some(p) = self.plain.iter().position(|p| p.id == t.id && p.entry == t.entry) { self.plain.remove(p); }
        if i < self.index { self.index -= 1; }
        if i < self.own { self.own -= 1; }
    }

    /// Puts song `from` where song `to` is.
    pub fn move_to(&mut self, from: usize, to: usize) {
        if from == to || from >= self.queue.len() || to >= self.queue.len() { return }
        let t = self.queue.remove(from);
        self.queue.insert(to, t);
        self.index = if from == self.index { to } else { self.index - (from < self.index) as usize + (to <= self.index - (from < self.index) as usize) as usize };
    }

    /// Everything after the song that plays goes.
    pub fn clear_rest(&mut self) {
        self.queue.truncate(self.index + 1);
        (self.more, self.own, self.plain) = (None, self.queue.len(), if self.shuffle { self.queue.clone() } else { vec![] });
    }

    pub fn runs_low(&self) -> bool {
        let wanted = !(self.repeat == Repeat::All && matches!(self.more, Some(More::Radio { .. }))); // a list on repeat needs no radio
        self.more.is_some() && wanted && self.queue.len().saturating_sub(self.index) <= 5
    }

    /// Shuffles what is still to come, or puts everything back in order around the song that plays.
    pub fn turn_shuffle(&mut self, seed: u64) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.plain = self.queue.clone();
            self.mix(self.index + 1, seed);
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
        p.extend(list("xya"), None, &More::Token("t".into()), 7);
        assert_ne!(&ids(&p)[16..], "xy", "what comes later is shuffled in, too");
        p.turn_shuffle(1);
        assert_eq!((ids(&p).as_str(), p.queue[p.index].id.clone()), ("abcdefghijklmnopxy", now));
    }

    #[test]
    fn a_list_started_shuffled_comes_back_in_its_own_order() {
        let mut p = Player::default();
        p.take_shuffled(list("abcdefghij"), 6, None, 99);
        assert_eq!((p.index, p.queue[0].id.as_str(), p.shuffle, p.queue.len()), (0, "g", true, 10));
        p.add(list("n"), true); // "play next"
        assert_eq!(p.queue[1].id, "n");
        p.turn_shuffle(1);
        assert_eq!((ids(&p).as_str(), p.index), ("abcdefgnhij", 6), "the added song still comes next");
        p.take_shuffled(vec![], 0, None, 1);
        assert_eq!(p.after(false), None);
    }

    #[test]
    fn a_list_that_comes_late_keeps_what_was_added_meanwhile() {
        let late = |mut p: Player| { p.catch_up(list("abcd"), 1, None, "b", 3); (ids(&p), p.index, p.own) };
        assert_eq!(late(player("b", 0)), ("abcd".into(), 1, 4));
        assert_eq!(late(player("bxy", 0)), ("abxycd".into(), 1, 6), "added while it was on its way");
        assert_eq!(late(player("bxy", 1)), ("abxycd".into(), 2, 6), "the listener has gone on already");
        assert_eq!(late(player("xb", 0)), ("axbcd".into(), 1, 5), "put in front of the song that was paused");
        assert_eq!(late(player("xy", 1)), ("abxycd".into(), 3, 6), "the song itself was taken out");
        let mut p = player("z", 0);
        p.catch_up(list("abcd"), 1, None, "z", 3);
        assert_eq!((ids(&p).as_str(), p.index), ("azcd", 1), "the list knows it under another id");
        let mut p = player("b", 0);
        p.turn_shuffle(1);
        p.add(list("x"), true);
        p.catch_up(list("abcdefgh"), 1, None, "b", 3);
        assert_eq!((&ids(&p)[..3], p.index, p.shuffle), ("abx", 1, true), "shuffled in the meantime, and it still comes next");
        p.turn_shuffle(1);
        assert_eq!((ids(&p).as_str(), p.index), ("abxcdefgh", 1));
    }

    #[test]
    fn shuffling_leaves_the_radio_behind_the_list_alone() {
        let mut p = player("abcdef", 0);
        p.extend(list("uvwxyz"), None, &More::after("f"), 1);
        p.turn_shuffle(5);
        assert_eq!(&ids(&p)[6..], "uvwxyz");
        p.repeat = Repeat::All;
        assert_eq!(p.before(), Some(5), "back from the first song: the last of the list, not of the radio");
        p.index = 5;
        assert_eq!(p.after(true), Some(0));
    }

    #[test]
    fn a_playlist_may_have_a_song_twice_and_goes_on_past_a_page_of_known_ones() {
        let row = |id: &str, entry: &str| Track { id: id.into(), entry: entry.into(), ..Default::default() };
        let mut p = Player::default();
        p.take(vec![row("a", "1"), row("b", "2")], 0, None);
        let page = |t: &str| More::Rows(t.into());
        p.extend(vec![row("a", "3"), row("b", "2")], Some(page("t2")), &page("t1"), 1);
        assert_eq!((ids(&p).as_str(), p.more.clone()), ("aba", Some(page("t2"))));
        p.extend(vec![row("a", "3")], Some(page("t3")), &page("t2"), 1);
        assert_eq!((ids(&p).as_str(), p.more.clone()), ("aba", Some(page("t3"))), "nothing new, but the list still goes on");
    }

    #[test]
    fn similar_songs_are_mixed_in_after_every_second_one() {
        let mut p = player("abcdefg", 1);
        p.blend(list("xbyz"));
        assert_eq!(ids(&p), "abcdxefyg", "b is there already, and z would come after the end");
    }

    #[test]
    fn a_short_queue_asks_for_more_once_there_is_a_source() {
        let mut p = player("abcdefgh", 2);
        assert!(!p.runs_low());
        p.more = Some(More::Token("t".into()));
        assert!(!p.runs_low());
        p.index = 3;
        assert!(p.runs_low());
        p.more = Some(More::after("h"));
        assert!(p.runs_low());
        p.repeat = Repeat::All;
        assert!(!p.runs_low(), "a list on repeat needs no radio");
    }

    #[test]
    fn repeat_all_goes_round_the_list_and_not_the_radio_behind_it() {
        let mut p = player("abc", 2);
        p.extend(list("xy"), Some(More::Token("t".into())), &More::after("c"), 1);
        assert_eq!((ids(&p).as_str(), p.own, p.after(true)), ("abcxy", 3, Some(3)));
        p.repeat = Repeat::All;
        assert_eq!(p.after(true), Some(0));
        p.index = 4;
        assert_eq!(p.after(true), Some(0), "already in the radio part: from the top after its last song");
        p.extend(list("z"), None, &More::Token("t".into()), 1);
        assert_eq!(p.own, 3, "more radio is still not the list");
    }

    #[test]
    fn an_old_page_mark_falls_back_to_radio_and_a_radio_without_songs_ends() {
        let mut p = player("ab", 1);
        p.extend(list("a"), None, &More::Token("old".into()), 1);
        assert_eq!(p.more, Some(More::after("b")));
        p.extend(vec![], None, &More::after("b"), 1);
        assert_eq!((p.more.clone(), p.after(true)), (None, None));
        p.add(list("n"), true);
        assert_eq!((ids(&p).as_str(), p.after(false)), ("abn", Some(2)));
    }

    #[test]
    fn the_queue_can_be_edited_around_the_song_that_plays() {
        let on = |p: &Player| p.queue[p.index].id.clone();
        let mut p = player("abcde", 2);
        p.extend(list("xy"), None, &More::after("e"), 1);
        p.add(list("n"), true);
        p.add(list("m"), false);
        assert_eq!((ids(&p).as_str(), on(&p), p.own), ("abcndemxy", "c".into(), 7), "next comes at once, the other before the radio");
        p.drop_at(0);
        p.drop_at(1); // the one that plays: stays
        assert_eq!((ids(&p).as_str(), on(&p), p.own), ("bcndemxy", "c".into(), 6));
        for (from, to) in [(0, 4), (4, 0), (1, 3), (3, 1), (7, 0), (0, 7), (2, 2), (9, 0)] {
            p.move_to(from, to);
            assert_eq!((on(&p), p.queue.len()), ("c".into(), 8), "{from} to {to}");
        }
        p.clear_rest();
        assert_eq!((on(&p), p.after(true), p.own), ("c".into(), None, p.queue.len()));
    }
}
