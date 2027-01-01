//! Shows what is playing on the owner's Discord profile. The Discord app on this computer takes it from a named pipe, so nothing
//! is sent anywhere from here; Discord's own "share my activity" switch decides who gets to see it.
use serde_json::{Value, json};
use std::{fs::{File, OpenOptions}, io::{Error, ErrorKind, Read, Result, Write}, sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel}, time::Duration};

/// The application made at discord.com/developers. Its name is what friends read after "Listening to". Public, not a password.
const APP: &str = "1588323748103061699";

/// `from` and `to` are when the song began and will end, in Unix milliseconds: Discord runs the progress bar by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Song { pub id: String, pub title: String, pub by: String, pub album: String, pub art: String, pub from: u64, pub to: u64 }

impl Song {
    /// The same song at the same place, give or take what reporting it takes.
    fn same(&self, o: &Song) -> bool { self.from.abs_diff(o.from) < 1500 && *self == Song { from: self.from, to: self.to, ..o.clone() } && self.to.abs_diff(o.to) < 3000 }
}

/// The app's end: hands over changes and never waits for Discord.
pub struct Discord { on: bool, to: Option<Sender<Option<Song>>>, last: Option<Song> }

impl Discord {
    pub fn start(on: bool) -> Discord {
        let mut d = Discord { on: false, to: None, last: None };
        d.turn(on);
        d
    }

    /// The switch on the settings page. Off also takes away what is shown now.
    pub fn turn(&mut self, on: bool) {
        if on && self.to.is_none() {
            let (to, from) = channel();
            std::thread::spawn(move || run(from));
            self.to = Some(to);
        }
        if !on { self.show(None); }
        self.on = on;
    }

    /// What plays now; None while it is paused, like Spotify does it.
    pub fn show(&mut self, song: Option<Song>) {
        let Some(to) = self.to.as_ref().filter(|_| self.on) else { return };
        if match (&song, &self.last) { (Some(a), Some(b)) => a.same(b), (None, None) => true, _ => false } { return }
        self.last = song.clone();
        let _ = to.send(song);
    }
}

fn run(news: Receiver<Option<Song>>) {
    let (mut talk, mut song, mut shown): (Option<Talk<File>>, Option<Song>, bool) = (None, None, true);
    loop {
        // while music plays, look every half minute whether Discord is (still) there: it may start later or be restarted
        match if song.is_some() { news.recv_timeout(Duration::from_secs(30)) } else { news.recv().map_err(|_| RecvTimeoutError::Disconnected) } {
            Ok(s) => (song, shown) = (s, false),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // skipping through songs or dragging along one counts once; a pause only counts if nothing follows it
        while let Ok(s) = news.recv_timeout(Duration::from_millis(if song.is_some() { 800 } else { 2500 })) { (song, shown) = (s, false); }
        let done = match &mut talk { Some(t) if shown => t.ping(), Some(t) => t.set(song.as_ref()), None => Err(ErrorKind::NotConnected.into()) };
        shown = done.is_ok() || song.is_none(); // Discord forgets by itself when the connection goes
        if shown { continue }
        talk = Talk::open().ok();
        shown = talk.as_mut().is_some_and(|t| t.set(song.as_ref()).is_ok());
    }
}

/// Discord's local protocol: a number for the kind, a length, then JSON.
struct Talk<S>(S);

impl Talk<File> {
    fn open() -> Result<Self> {
        for n in 0..10 {
            let Ok(pipe) = OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")) else { continue };
            let mut t = Talk(pipe);
            if t.greet().is_ok() { return Ok(t) }
        }
        Err(ErrorKind::NotFound.into())
    }
}

impl<S: Read + Write> Talk<S> {
    fn greet(&mut self) -> Result<()> { self.ask(0, &json!({"v": 1, "client_id": APP})) }
    fn ping(&mut self) -> Result<()> { self.ask(3, &json!({})) }
    fn set(&mut self, song: Option<&Song>) -> Result<()> {
        self.ask(1, &json!({"cmd": "SET_ACTIVITY", "nonce": "rusttube", "args": {"pid": std::process::id(), "activity": song.map(activity)}}))
    }

    /// Sends one message and takes in its answer.
    fn ask(&mut self, kind: u32, v: &Value) -> Result<()> {
        self.send(kind, v)?;
        loop {
            let mut head = [0; 8];
            self.0.read_exact(&mut head)?;
            let [kind, len] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()));
            if len > 1 << 20 { return Err(ErrorKind::InvalidData.into()) }
            let mut body = vec![0; len as usize];
            self.0.read_exact(&mut body)?;
            let v: Value = serde_json::from_slice(&body)?;
            match kind {
                2 => return Err(Error::other(v.to_string())), // it hangs up, for example because it does not know the application
                3 => self.send(4, &v)?,
                _ => { #[cfg(debug_assertions)] println!("[discord {v}]"); return Ok(()) }
            }
        }
    }

    fn send(&mut self, kind: u32, v: &Value) -> Result<()> {
        let body = v.to_string();
        let mut all = Vec::with_capacity(8 + body.len());
        for n in [kind, body.len() as u32] { all.extend(n.to_le_bytes()); }
        all.extend(body.as_bytes());
        self.0.write_all(&all) // in one piece: Discord takes a frame per write
    }
}

/// Discord refuses the whole message if one text is shorter than 2 or longer than 128 characters (counted in UTF-16).
fn fit(s: &str) -> Option<String> {
    let s = s.trim();
    match s.encode_utf16().count() {
        0 => None,
        1 => Some(format!("{s}\u{2800}")), // an empty Braille cell: takes room, shows nothing
        n if n > 128 => { let mut n = 0; Some(s.chars().take_while(|c| { n += c.len_utf16(); n < 128 }).chain(['…']).collect()) }
        _ => Some(s.into()),
    }
}

fn activity(s: &Song) -> Value {
    let link = format!("https://music.youtube.com/watch?v={}", s.id);
    let mut a = json!({
        "type": 2, // listening
        "status_display_type": 2, // the member list names the song
        "timestamps": {"start": s.from, "end": s.to}, "details_url": link,
        "buttons": [{"label": "Listen on YouTube Music", "url": link}],
    });
    for (k, v) in [("details", fit(&s.title)), ("state", fit(&s.by))] { if let Some(v) = v { a[k] = json!(v); } }
    if s.art.starts_with("https://") && s.art.len() <= 256 { a["assets"]["large_image"] = json!(s.art); }
    if let Some(v) = fit(&s.album) { a["assets"]["large_text"] = json!(v); }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Song { Song { id: "abc".into(), title: "Come As You Are".into(), by: "Nirvana".into(), album: "Nevermind".into(), art: "https://x/y.jpg".into(), from: 1_000_000, to: 1_219_000 } }

    /// Discord's side of the pipe, written down beforehand.
    struct Tape { answers: std::io::Cursor<Vec<u8>>, sent: Vec<u8> }
    impl Read for Tape { fn read(&mut self, b: &mut [u8]) -> Result<usize> { self.answers.read(b) } }
    impl Write for Tape { fn write(&mut self, b: &[u8]) -> Result<usize> { self.sent.write(b) } fn flush(&mut self) -> Result<()> { Ok(()) } }
    fn frame(kind: u32, s: &str) -> Vec<u8> { [&kind.to_le_bytes()[..], &(s.len() as u32).to_le_bytes(), s.as_bytes()].concat() }

    #[test]
    fn a_ping_in_between_is_answered_and_a_hang_up_is_an_error() {
        let mut t = Talk(Tape { answers: std::io::Cursor::new([frame(3, r#"{"n":7}"#), frame(1, r#"{"evt":null}"#), frame(2, r#"{"code":4000}"#)].concat()), sent: vec![] });
        t.set(Some(&song())).unwrap();
        assert!(t.0.sent.ends_with(&frame(4, r#"{"n":7}"#)));
        assert!(t.ping().unwrap_err().to_string().contains("4000"));
        assert!(t.ping().is_err(), "nobody there any more");
        let len = u32::from_le_bytes(t.0.sent[4..8].try_into().unwrap()) as usize;
        let v: Value = serde_json::from_slice(&t.0.sent[8..8 + len]).unwrap();
        assert_eq!((&v["cmd"], &v["args"]["activity"]["details"], &v["args"]["activity"]["type"]), (&json!("SET_ACTIVITY"), &json!("Come As You Are"), &json!(2)));
    }

    #[test]
    fn texts_fit_what_discord_takes() {
        assert_eq!((fit(" "), fit("7")), (None, Some("7\u{2800}".into())));
        assert_eq!(fit(&"a".repeat(128)).unwrap().len(), 128);
        for long in ["a".repeat(129), "🎵".repeat(90)] { assert!((127..=128).contains(&fit(&long).unwrap().encode_utf16().count())); }
        let bare = activity(&Song { by: String::new(), album: String::new(), art: "x".repeat(300), ..song() });
        assert!(bare.get("state").is_none() && bare.get("assets").is_none());
    }

    /// By hand only: puts a song on the real profile for a few seconds and prints what Discord made of it.
    #[test]
    #[ignore]
    fn on_the_real_profile() {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let mut t = Talk::open().expect("Discord is not running, or does not know the application");
        t.set(Some(&Song { id: "vabnZ9-ex7o".into(), art: "https://i.ytimg.com/vi/vabnZ9-ex7o/hqdefault.jpg".into(), from: now - 30_000, to: now + 189_000, ..song() })).unwrap();
        std::thread::sleep(Duration::from_secs(6));
        t.set(None).unwrap();
    }

    #[test]
    fn only_real_changes_are_told() {
        let (to, from) = channel();
        let mut d = Discord { on: true, to: Some(to), last: None };
        let mut tell = |s: Option<Song>| { d.show(s); from.try_iter().count() };
        assert_eq!(tell(None), 0, "nothing plays, nothing was shown");
        assert_eq!(tell(Some(song())), 1);
        assert_eq!(tell(Some(Song { from: 1_000_900, to: 1_219_900, ..song() })), 0, "the clock is never exact");
        assert_eq!(tell(Some(Song { from: 1_020_000, to: 1_239_000, ..song() })), 1, "moved along the song");
        assert_eq!(tell(Some(Song { from: 1_020_000, to: 1_239_000, title: "Lithium".into(), ..song() })), 1);
        assert_eq!((tell(None), tell(None)), (1, 0));
    }
}
