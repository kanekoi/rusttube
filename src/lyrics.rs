//! Lyrics that know when each line is sung, from lrclib.net, an open collection. It is told the title, the artist, the album and the length of
//! the song, nothing else; a switch in the settings turns it off.
use crate::{http::{Http, enc}, model::*};
use serde_json::Value;

/// None when it has nothing (or cannot be reached): the site's own lyrics are the next choice.
pub fn look_up(t: &Track) -> Option<Lyrics> {
    let http = Http::new().ok()?;
    let (title, by) = plain_names(t);
    let ask = |path: &str| -> Option<Value> {
        let (status, body) = http.get(&format!("https://lrclib.net/api/{path}"), 2 << 20).ok()?;
        (status == 200).then(|| serde_json::from_slice(&body).ok()).flatten()
    };
    let (q, a) = (enc(&title), enc(&by));
    let album = if t.album.name.is_empty() { String::new() } else { format!("&album_name={}", enc(&t.album.name)) };
    if t.secs > 0 && let Some(v) = ask(&format!("get?track_name={q}&artist_name={a}{album}&duration={}", t.secs)) && let Some(l) = read(&v, true) && matches!(l, Lyrics::Timed(_)) { return Some(l) }
    best(&ask(&format!("search?track_name={q}&artist_name={a}"))?, t.secs)
}

/// The entry whose length fits the song: another length is another recording, and its times would be wrong. If the length is not known, the
/// words have to do.
fn best(v: &Value, secs: u32) -> Option<Lyrics> {
    let off = |e: &Value| (e["duration"].as_f64().unwrap_or(0.0) - secs as f64).abs();
    let mut fits: Vec<&Value> = v.as_array()?.iter().filter(|e| secs == 0 || off(e) <= 4.0).collect();
    fits.sort_by(|a, b| off(a).total_cmp(&off(b)));
    let all: Vec<Lyrics> = fits.into_iter().filter_map(|e| read(e, secs > 0)).collect();
    let timed = all.iter().position(|l| matches!(l, Lyrics::Timed(_))).unwrap_or(0);
    all.into_iter().nth(timed)
}

fn read(v: &Value, timed: bool) -> Option<Lyrics> {
    if timed && let Some(l) = v["syncedLyrics"].as_str().map(parse).filter(|l| l.iter().filter(|x| !x.text.is_empty()).count() > 2) { return Some(Lyrics::Timed(l)) }
    v["plainLyrics"].as_str().filter(|t| !t.trim().is_empty()).map(|t| Lyrics::Plain(t.into()))
}

/// Lines like "[01:02.34] words". One line of words can carry several times.
fn parse(text: &str) -> Vec<Line> {
    let mut out = vec![];
    for row in text.lines() {
        let (mut rest, mut times) = (row.trim(), vec![]);
        while let Some((t, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(at) = t.split_once(':').and_then(|(m, s)| Some(m.parse::<f32>().ok()? * 60.0 + s.parse::<f32>().ok()?)) else { break };
            times.push(at);
            rest = after.trim_start();
        }
        out.extend(times.into_iter().map(|at| Line { at, text: rest.to_string() }));
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// What the song is called where lyrics are kept: without "(Official Video)" and the like, and without the artist in front.
fn plain_names(t: &Track) -> (String, String) {
    const NOISE: [&str; 14] = ["official", "video", "audio", "lyric", "visuali", " mv", "m/v", "hd", "4k", "remaster", "full song", "explicit", "歌いました", "歌ってみた"];
    let mut title = t.title.clone();
    for (open, close) in [('(', ')'), ('[', ']'), ('【', '】'), ('「', '」')] {
        let mut from = 0;
        while let Some(a) = title[from..].find(open).map(|i| i + from) {
            let Some(b) = title[a..].find(close).map(|i| i + a + close.len_utf8()) else { break };
            let inside = format!(" {}", title[a..b].to_lowercase());
            if NOISE.iter().any(|n| inside.contains(n)) { title.replace_range(a..b, " "); } else { from = b; }
        }
    }
    let by = t.artists.first().map_or(String::new(), |a| a.name.trim_end_matches(" - Topic").trim().to_string());
    // "Artist - Song": the usual name of a video
    if let Some((left, right)) = title.split_once(" - ") && !by.is_empty() && !right.trim().is_empty() && left.to_lowercase().contains(&by.to_lowercase()) { title = right.to_string(); }
    (title.split_whitespace().collect::<Vec<_>>().join(" "), by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(title: &str, by: &str) -> Track { Track { title: title.into(), artists: vec![Link { name: by.into(), ..Default::default() }], ..Default::default() } }

    #[test]
    fn times_are_read_and_sorted() {
        let l = parse("[ar: Nirvana]\n[00:12.50] Come as you are\n[00:05.00][01:05.00] (ooh)\n[01:02.3]\nno time");
        assert_eq!(l, vec![Line { at: 5.0, text: "(ooh)".into() }, Line { at: 12.5, text: "Come as you are".into() }, Line { at: 62.3, text: String::new() }, Line { at: 65.0, text: "(ooh)".into() }]);
    }

    #[test]
    fn the_recording_with_the_right_length_wins() {
        let e = |secs: f64, sync: Option<&str>| json!({"duration": secs, "syncedLyrics": sync, "plainLyrics": format!("plain {secs}")});
        let lrc = |w: &str| format!("[00:01.00] {w}\n[00:02.00] b\n[00:03.00] c");
        let (near, far) = (lrc("near"), lrc("far"));
        let v = json!([e(219.0, None), e(300.0, Some(&far)), e(217.0, Some(&near))]);
        assert!(matches!(best(&v, 219), Some(Lyrics::Timed(l)) if l[0].text == "near"));
        assert_eq!(best(&json!([e(219.0, None)]), 219), Some(Lyrics::Plain("plain 219".into())));
        assert_eq!(best(&json!([e(300.0, Some(&far))]), 219), None);
        assert_eq!(best(&json!([e(300.0, Some(&far))]), 0), Some(Lyrics::Plain("plain 300".into())), "no length: no times");
    }

    #[test]
    fn names_lose_what_is_not_part_of_them() {
        for (title, by, want) in [
            ("Nirvana - Come As You Are (Official Music Video)", "Nirvana", "Come As You Are"), ("Get Lucky (Official Audio) [HD]", "Daft Punk", "Get Lucky"),
            ("Don't Stop (Thinking About Tomorrow)", "Fleetwood Mac", "Don't Stop (Thinking About Tomorrow)"), ("【Ado】Bad Apple!!", "Ado", "【Ado】Bad Apple!!"), ("99 - Luftballons", "Nena", "99 - Luftballons"),
        ] { assert_eq!(plain_names(&song(title, by)).0, want); }
        assert_eq!(plain_names(&song("x", "Nirvana - Topic")).1, "Nirvana");
    }
}
