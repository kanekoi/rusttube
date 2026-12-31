//! Turns YouTube Music's answers into what the screens show. Unknown parts are skipped, never fatal: the site changes often.
use crate::{model::*, queue::More};
use serde_json::Value;

/// `v.a.0.b` for "a.0.b"; Null when any step is missing.
fn at<'a>(v: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(v, |v, k| match k.parse::<usize>() { Ok(i) => &v[i], Err(_) => &v[k] })
}

fn list(v: &Value) -> &[Value] { v.as_array().map_or(&[], |a| a) }
fn s(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
fn text(v: &Value) -> String { list(&v["runs"]).iter().filter_map(|r| r["text"].as_str()).collect() }

/// The first value under `key`, anywhere below.
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).or_else(|| m.values().find_map(|x| find(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find(x, key)),
        _ => None,
    }
}

fn art(v: &Value) -> String {
    find(v, "thumbnails").and_then(|t| list(t).iter().max_by_key(|x| x["width"].as_u64().unwrap_or(0))).map_or(String::new(), |t| s(&t["url"]))
}

fn browse_id(run: &Value) -> String { s(at(run, "navigationEndpoint.browseEndpoint.browseId")) }

fn secs(t: &str) -> u32 {
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b == b':') { return 0 }
    t.split(':').fold(0, |n, p| n * 60 + p.parse::<u32>().unwrap_or(0))
}

fn is_artist(id: &str) -> bool { id.starts_with("UC") || id.starts_with("MPLA") }
fn is_album(id: &str) -> bool { id.starts_with("MPRE") || id.starts_with("FEmusic_library_privately_owned_release") }

/// Sorts a line like "Artist, Artist • Album • 3:24" into its parts.
fn byline(runs: &[Value], t: &mut Track) {
    let plain: Vec<&Value> = runs.iter().collect();
    for r in &plain {
        let (name, id) = (s(&r["text"]), browse_id(r));
        if is_artist(&id) { t.artists.push(Link { name, id }) }
        else if is_album(&id) { t.album = Link { name, id } }
        else if secs(name.trim()) > 0 && name.contains(':') { t.secs = secs(name.trim()) }
    }
    if t.artists.is_empty() {
        // artists without a page of their own come as plain text, before the first separator; "Song" and "Video" are labels
        let line: String = plain.iter().filter_map(|r| r["text"].as_str()).collect();
        if let Some(name) = line.split(" • ").find(|p| !p.is_empty() && !matches!(*p, "Song" | "Video" | "Episode") && !p.contains(':')) {
            t.artists.push(Link { name: name.to_string(), id: String::new() });
        }
    }
}

fn kind_of(id: &str, page: &str) -> Kind {
    if page.contains("ARTIST") || page.contains("USER_CHANNEL") || is_artist(id) { Kind::Artist } else if page.contains("ALBUM") || is_album(id) { Kind::Album } else { Kind::Playlist }
}

/// What a play button starts: a song in a list, or a whole list.
fn play_of(v: &Value) -> (String, String) {
    let w = find(v, "watchEndpoint").filter(|w| w["videoId"].is_string());
    match w {
        Some(w) => (s(&w["videoId"]), s(&w["playlistId"])),
        None => (String::new(), find(v, "watchPlaylistEndpoint").map_or(String::new(), |p| s(&p["playlistId"]))),
    }
}

/// musicTwoRowItemRenderer: a cover with two lines under it.
fn cover(v: &Value) -> Option<Card> {
    let nav = &v["navigationEndpoint"];
    let id = s(at(nav, "browseEndpoint.browseId"));
    let page = find(nav, "pageType").and_then(Value::as_str).unwrap_or("");
    let (video, play) = play_of(&v["thumbnailOverlay"]);
    let own = s(at(nav, "watchEndpoint.videoId"));
    if page.contains("PODCAST") || page.contains("NON_MUSIC") { return None }
    let kind = if !own.is_empty() || id.is_empty() { Kind::Song } else { kind_of(&id, page) };
    let c = Card {
        kind, title: text(&v["title"]), sub: text(&v["subtitle"]), art: art(&v["thumbnailRenderer"]), id,
        video: if own.is_empty() { video } else { own },
        list: if play.is_empty() { s(at(nav, "watchEndpoint.playlistId")) } else { play },
    };
    (!c.title.is_empty() && (!c.id.is_empty() || !c.video.is_empty() || !c.list.is_empty())).then_some(c)
}

enum Item { Song(Track), Other(Card) }

/// musicResponsiveListItemRenderer: a row, either a song or (in search) an artist, album or playlist.
fn row(v: &Value) -> Option<Item> {
    let col = |i: usize| at(&v["flexColumns"][i], "musicResponsiveListItemFlexColumnRenderer.text");
    let title = text(col(0));
    if title.is_empty() { return None }
    let (over, play) = play_of(&v["overlay"]);
    let video = [s(at(v, "playlistItemData.videoId")), over, s(at(col(0), "runs.0.navigationEndpoint.watchEndpoint.videoId"))].into_iter().find(|x| !x.is_empty());
    if let Some(id) = video {
        let mut t = Track { id, title, art: art(&v["thumbnail"]), list: play, entry: s(at(v, "playlistItemData.playlistSetVideoId")), explicit: v["badges"].to_string().contains("EXPLICIT"), ..Default::default() };
        let mut runs = list(&col(1)["runs"]).to_vec();
        byline(&runs, &mut t);
        runs = list(&col(2)["runs"]).to_vec();
        if let Some(a) = runs.iter().find(|r| is_album(&browse_id(r))) { t.album = Link { name: s(&a["text"]), id: browse_id(a) }; }
        if t.secs == 0 { t.secs = secs(&text(at(&v["fixedColumns"][0], "musicResponsiveListItemFixedColumnRenderer.text"))); }
        if let Some(l) = find(&v["menu"], "likeStatus").and_then(Value::as_str) { t.liked = Some(l == "LIKE"); }
        return Some(Item::Song(t));
    }
    let id = s(at(v, "navigationEndpoint.browseEndpoint.browseId"));
    let page = find(&v["navigationEndpoint"], "pageType").and_then(Value::as_str).unwrap_or("");
    if id.is_empty() || page.contains("PODCAST") || page.contains("NON_MUSIC") { return None }
    Some(Item::Other(Card { kind: kind_of(&id, page), title, sub: text(col(1)), art: art(&v["thumbnail"]), id, video: String::new(), list: play }))
}

fn songs(v: &[Value]) -> Vec<Track> {
    v.iter().filter_map(|i| match row(&i["musicResponsiveListItemRenderer"])? { Item::Song(t) => Some(t), Item::Other(_) => None }).collect()
}

fn go_of(v: &Value) -> Option<Go> {
    let b = &v["browseEndpoint"];
    Some(Go::Page { id: b["browseId"].as_str()?.into(), params: s(&b["params"]) })
}

fn shelf_of(items: &[Value], title: String, over: String, more: Option<Go>) -> Option<Shelf> {
    let cards: Vec<Card> = items.iter().filter_map(|i| cover(&i["musicTwoRowItemRenderer"])).collect();
    let row_part = if cards.is_empty() {
        let all: Vec<Item> = items.iter().filter_map(|i| row(&i["musicResponsiveListItemRenderer"])).collect();
        if all.iter().any(|x| matches!(x, Item::Song(_))) {
            Row::Tracks(all.into_iter().filter_map(|x| if let Item::Song(t) = x { Some(t) } else { None }).collect())
        } else {
            Row::Cards(all.into_iter().filter_map(|x| if let Item::Other(c) = x { Some(c) } else { None }).collect())
        }
    } else { Row::Cards(cards) };
    let empty = match &row_part { Row::Cards(c) => c.is_empty(), Row::Tracks(t) => t.is_empty() };
    (!empty).then_some(Shelf { title, over, row: row_part, more })
}

fn shelf(v: &Value) -> Vec<Shelf> {
    let c = &v["musicCarouselShelfRenderer"];
    if c.is_object() {
        let h = at(c, "header.musicCarouselShelfBasicHeaderRenderer");
        let more = go_of(at(h, "moreContentButton.buttonRenderer.navigationEndpoint")).or_else(|| go_of(at(h, "title.runs.0.navigationEndpoint")));
        return shelf_of(list(&c["contents"]), text(&h["title"]), text(&h["strapline"]), more).into_iter().collect();
    }
    let m = &v["musicShelfRenderer"];
    if m.is_object() { return shelf_of(list(&m["contents"]), text(&m["title"]), String::new(), go_of(&m["bottomEndpoint"])).into_iter().collect() }
    let g = &v["gridRenderer"];
    if g.is_object() { return shelf_of(list(&g["items"]), text(at(g, "header.gridHeaderRenderer.title")), String::new(), None).into_iter().collect() }
    let top = &v["musicCardShelfRenderer"];
    if top.is_object() {
        // search's best match; its own card first, then the songs listed with it
        let run = at(top, "title.runs.0");
        let nav = &run["navigationEndpoint"];
        let id = s(at(nav, "browseEndpoint.browseId"));
        let (video, play) = play_of(&top["thumbnailOverlay"]);
        let card = Card {
            kind: if id.is_empty() { Kind::Song } else { kind_of(&id, find(nav, "pageType").and_then(Value::as_str).unwrap_or("")) },
            title: text(&top["title"]), sub: text(&top["subtitle"]), art: art(&top["thumbnail"]), id,
            video: if video.is_empty() { s(at(nav, "watchEndpoint.videoId")) } else { video }, list: play,
        };
        let mut out = vec![Shelf { title: "Top result".into(), over: String::new(), row: Row::Cards(vec![card]), more: None }];
        let mut own = shelf_of(list(&top["contents"]), String::new(), String::new(), None);
        // songs listed under an artist do not repeat who they are by
        if let (Some(Shelf { row: Row::Tracks(t), .. }), Row::Cards(c)) = (own.as_mut(), &out[0].row) && c[0].kind == Kind::Artist {
            for t in t.iter_mut().filter(|t| t.artists.is_empty()) { t.artists = vec![Link { name: c[0].title.clone(), id: c[0].id.clone() }]; }
        }
        out.extend(own);
        return out;
    }
    list(at(v, "itemSectionRenderer.contents")).iter().flat_map(shelf).collect()
}

fn next_of(v: &Value) -> String { v["continuations"].as_array().and_then(|c| find(c.first()?, "continuation")).map_or(String::new(), s) }

fn head_of(v: &Value) -> Option<Head> {
    if let Some(h) = find(v, "musicResponsiveHeaderRenderer") {
        let sub = text(&h["subtitle"]);
        let (video, play) = play_of(&h["buttons"]);
        let kind = if sub.starts_with("Playlist") || h["facepile"].is_object() { Kind::Playlist } else { Kind::Album };
        let by = list(at(h, "straplineTextOne.runs")).iter().filter(|r| r["text"] != " • ").map(|r| Link { name: s(&r["text"]), id: browse_id(r) }).filter(|l| !l.name.trim().is_empty()).collect();
        let facts = [sub, text(&h["secondSubtitle"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" • ");
        return Some(Head { kind, title: text(&h["title"]), by, facts, note: find(&h["description"], "description").map_or(String::new(), text), art: art(&h["thumbnail"]), list: play, video });
    }
    let (h, kind) = [("musicImmersiveHeaderRenderer", Kind::Artist), ("musicVisualHeaderRenderer", Kind::Artist), ("musicHeaderRenderer", Kind::Playlist)].into_iter().find_map(|(k, kind)| Some((v["header"].get(k)?, kind)))?;
    let (video, play) = play_of(&h["playButton"]);
    Some(Head { kind, title: text(&h["title"]), by: vec![], facts: text(&h["monthlyListenerCount"]), note: text(&h["description"]), art: art(&h["thumbnail"]), list: play, video })
}

/// Search sends most results as single rows; this sorts them into one shelf per kind.
fn sorted(rows: Vec<Item>) -> Vec<Shelf> {
    let (mut tracks, mut cards) = (vec![], vec![]);
    for r in rows { match r { Item::Song(t) => tracks.push(t), Item::Other(c) => cards.push(c) } }
    let mut out = vec![];
    if !tracks.is_empty() { out.push(Shelf { title: "Songs and videos".into(), over: String::new(), row: Row::Tracks(tracks), more: None }); }
    for (kind, title) in [(Kind::Album, "Albums"), (Kind::Artist, "Artists"), (Kind::Playlist, "Playlists")] {
        let own: Vec<Card> = cards.iter().filter(|c: &&Card| c.kind == kind).cloned().collect();
        if !own.is_empty() { out.push(Shelf { title: title.into(), over: String::new(), row: Row::Cards(own), more: None }); }
    }
    out
}

/// Any browse or search answer, first page or continuation.
pub fn page(v: &Value) -> Page {
    let mut p = Page { head: head_of(v), ..Default::default() };
    let two = at(v, "contents.twoColumnBrowseResultsRenderer.secondaryContents.sectionListRenderer");
    let more = &v["continuationContents"];
    let body = [
        two,
        at(v, "contents.singleColumnBrowseResultsRenderer.tabs.0.tabRenderer.content.sectionListRenderer"),
        at(v, "contents.tabbedSearchResultsRenderer.tabs.0.tabRenderer.content.sectionListRenderer"),
        at(v, "contents.sectionListRenderer"),
        &more["sectionListContinuation"],
    ].into_iter().find(|x| x.is_object()).unwrap_or(&Value::Null);
    let mut loose = vec![];
    for c in list(&body["contents"]) {
        let single: Vec<Item> = list(at(c, "itemSectionRenderer.contents")).iter().filter_map(|i| row(&i["musicResponsiveListItemRenderer"])).collect();
        if !single.is_empty() { loose.extend(single); continue }
        let own = &c["musicPlaylistShelfRenderer"];
        let tracks = if own.is_object() { own } else if two.is_object() && p.tracks.is_empty() { &c["musicShelfRenderer"] } else { &Value::Null };
        if tracks.is_object() {
            p.tracks.extend(songs(list(&tracks["contents"])));
            p.next = find(tracks, "continuationCommand").map_or_else(|| next_of(tracks), |c| s(&c["token"]));
        } else {
            p.shelves.extend(shelf(c));
        }
    }
    p.shelves.extend(sorted(loose));
    for k in ["musicPlaylistShelfContinuation", "musicShelfContinuation"] {
        if more[k].is_object() { p.tracks.extend(songs(list(&more[k]["contents"]))); p.next = next_of(&more[k]); }
    }
    if let Some(a) = find(&v["onResponseReceivedActions"], "continuationItems") {
        p.tracks.extend(songs(list(a)));
        p.next = find(a, "continuationCommand").map_or(String::new(), |c| s(&c["token"]));
    }
    if p.next.is_empty() { p.next = next_of(body); }
    // rows on an album page leave out what the page's head already says
    if let Some(h) = &p.head && h.kind == Kind::Album {
        for t in &mut p.tracks {
            if t.art.is_empty() { t.art = h.art.clone(); }
            if t.artists.iter().all(|a| a.id.is_empty()) && !h.by.is_empty() { t.artists = h.by.clone(); }
        }
    }
    p
}

pub fn suggestions(v: &Value) -> Vec<String> {
    let mut out = vec![];
    for sec in list(&v["contents"]) {
        for i in list(at(sec, "searchSuggestionsSectionRenderer.contents")) {
            let q = s(at(i, "searchSuggestionRenderer.navigationEndpoint.searchEndpoint.query"));
            if !q.is_empty() && !out.contains(&q) { out.push(q); }
        }
    }
    out.truncate(7);
    out
}

/// The queue as bridge.js reports it.
pub fn queue(v: &Value) -> Vec<Track> {
    list(&v["items"]).iter().map(|i| {
        let mut t = Track { id: s(&i["id"]), title: s(&i["title"]), art: s(&i["art"]), list: s(&i["list"]), entry: s(&i["entry"]), secs: secs(i["len"].as_str().unwrap_or("")), ..Default::default() };
        let runs: Vec<Value> = list(&i["by"]).iter().map(|r| serde_json::json!({"text": r[0], "navigationEndpoint": {"browseEndpoint": {"browseId": r[1]}}})).collect();
        let len = t.secs;
        byline(&runs, &mut t);
        t.secs = len.max(t.secs);
        t
    }).collect()
}

/// The list that plays, from a `next` answer or one of its continuations: songs, the chosen one, and where more come from.
pub fn up_next(v: &Value) -> (Vec<Track>, usize, Option<More>) {
    let Some(p) = find(v, "playlistPanelRenderer").or_else(|| find(v, "playlistPanelContinuation")) else { return (vec![], 0, None) };
    let (mut tracks, mut on, mut more) = (vec![], 0, None);
    for c in list(&p["contents"]) {
        if let Some(r) = c.get("automixPreviewVideoRenderer").and_then(|a| find(a, "watchPlaylistEndpoint")) {
            more = Some(More::Radio { list: s(&r["playlistId"]), params: s(&r["params"]) });
            continue;
        }
        let own = &c["playlistPanelVideoRenderer"];
        let r = if own.is_object() { own } else { at(c, "playlistPanelVideoWrapperRenderer.primaryRenderer.playlistPanelVideoRenderer") };
        let id = s(&r["videoId"]);
        if id.is_empty() { continue }
        if r["selected"] == true { on = tracks.len(); }
        let mut t = Track { id, title: text(&r["title"]), art: art(&r["thumbnail"]), list: s(at(r, "navigationEndpoint.watchEndpoint.playlistId")), entry: s(&r["playlistSetVideoId"]), ..Default::default() };
        byline(list(at(r, "longBylineText.runs")), &mut t);
        t.secs = secs(&text(&r["lengthText"])).max(t.secs);
        t.liked = find(&r["menu"], "likeStatus").and_then(Value::as_str).map(|l| l == "LIKE");
        tracks.push(t);
    }
    let token = next_of(p);
    (tracks, on, if token.is_empty() { more } else { Some(More::Token(token)) })
}

/// The page id behind the "Lyrics" tab of a `next` answer.
pub fn lyrics_id(v: &Value) -> Option<String> {
    list(find(v, "watchNextTabbedResultsRenderer")?.get("tabs")?).iter().map(|t| s(at(t, "tabRenderer.endpoint.browseEndpoint.browseId"))).find(|id| id.starts_with("MPLY"))
}

pub fn plain_lyrics(v: &Value) -> Option<String> { Some(text(find(v, "musicDescriptionShelfRenderer")?.get("description")?)).filter(|t| !t.trim().is_empty()) }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(text: &str, id: &str) -> Value { if id.is_empty() { json!({"text": text}) } else { json!({"text": text, "navigationEndpoint": {"browseEndpoint": {"browseId": id}}}) } }

    #[test]
    fn a_song_row() {
        let v = json!({"musicResponsiveListItemRenderer": {
            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "small", "width": 60}, {"url": "big", "width": 120}]}}},
            "overlay": {"x": {"watchEndpoint": {"videoId": "vid", "playlistId": "RDx"}}},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [run("Song", "")]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [run("A", "UC1"), run(" & ", ""), run("B", "UC2"), run(" • ", ""), run("Album", "MPREb_1"), run(" • ", ""), run("3:24", "")]}}}],
            "playlistItemData": {"videoId": "vid"}}});
        let Some(Item::Song(t)) = row(&v["musicResponsiveListItemRenderer"]) else { panic!() };
        assert_eq!((t.id.as_str(), t.list.as_str(), t.by().as_str(), t.album.name.as_str(), t.secs, t.art.as_str()), ("vid", "RDx", "A, B", "Album", 204, "big"));
    }

    #[test]
    fn an_artist_without_a_page() {
        let mut t = Track::default();
        byline(&[run("Song", ""), run(" • ", ""), run("Zdob și Zdub", ""), run(" • ", ""), run("2:58", "")], &mut t);
        assert_eq!((t.by().as_str(), t.secs), ("Zdob și Zdub", 178));
    }

    #[test]
    fn a_home_page_with_a_continuation() {
        let v = json!({"contents": {"singleColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {
            "contents": [{"musicCarouselShelfRenderer": {
                "header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [{"text": "Mixed for you"}]}, "strapline": {"runs": [{"text": "SAM"}]}}},
                "contents": [{"musicTwoRowItemRenderer": {"title": {"runs": [{"text": "My Mix"}]}, "subtitle": {"runs": [{"text": "x"}]},
                    "navigationEndpoint": {"browseEndpoint": {"browseId": "VLRD1", "browseEndpointContextSupportedConfigs": {"m": {"pageType": "MUSIC_PAGE_TYPE_PLAYLIST"}}}},
                    "thumbnailOverlay": {"p": {"watchPlaylistEndpoint": {"playlistId": "RD1"}}}}}]}},
                {"somethingNewRenderer": {}}],
            "continuations": [{"nextContinuationData": {"continuation": "tok"}}]}}}}]}}});
        let p = page(&v);
        assert_eq!((p.shelves.len(), p.next.as_str(), p.shelves[0].over.as_str()), (1, "tok", "SAM"));
        let Row::Cards(c) = &p.shelves[0].row else { panic!() };
        assert_eq!((c[0].kind, c[0].id.as_str(), c[0].list.as_str(), c[0].video.as_str()), (Kind::Playlist, "VLRD1", "RD1", ""));
    }

    #[test]
    fn garbage_is_an_empty_page() {
        for v in [json!(null), json!([]), json!({"contents": 5}), json!({"contents": {"sectionListRenderer": {"contents": [1, null, {"gridRenderer": {"items": "x"}}]}}})] {
            let p = page(&v);
            assert!(p.shelves.is_empty() && p.tracks.is_empty() && p.next.is_empty());
        }
    }

    #[test]
    fn times() { assert_eq!([secs("3:24"), secs("1:02:05"), secs("12M plays"), secs("")], [204, 3725, 0, 0]); }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use serde_json::json;

    fn item(title: &str, second: &str, nav: Value, video: Option<&str>) -> Value {
        let mut v = json!({"flexColumns": [
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": title}]}}},
            {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": second}]}}}], "navigationEndpoint": nav});
        if let Some(id) = video { v["playlistItemData"] = json!({"videoId": id}); }
        json!({"musicResponsiveListItemRenderer": v})
    }

    #[test]
    fn loose_results_become_shelves_and_an_artists_songs_get_a_name() {
        let to = |id: &str| json!({"browseEndpoint": {"browseId": id}});
        let v = json!({"contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
            {"musicCardShelfRenderer": {"title": {"runs": [{"text": "Daft Punk", "navigationEndpoint": to("UC1")}]}, "subtitle": {"runs": [{"text": "Artist"}]},
                "contents": [item("Aerodynamic", "Song", json!({}), Some("a"))]}},
            {"itemSectionRenderer": {"contents": [item("Discovery", "Album", to("MPREb_1"), None)]}},
            {"itemSectionRenderer": {"contents": [item("One More Time", "Song", json!({}), Some("b"))]}},
            {"itemSectionRenderer": {"contents": [item("Justice", "Artist", to("UC2"), None)]}},
            {"itemSectionRenderer": {"contents": [item("Voyager", "Song", json!({}), Some("c"))]}}]}}}}]}}});
        let p = page(&v);
        assert_eq!(p.shelves.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Top result", "", "Songs and videos", "Albums", "Artists"]);
        let Row::Tracks(t) = &p.shelves[1].row else { panic!() };
        assert_eq!((t[0].by().as_str(), t[0].artists[0].id.as_str()), ("Daft Punk", "UC1"));
        let Row::Tracks(t) = &p.shelves[2].row else { panic!() };
        assert_eq!(t.len(), 2);
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_radio_and_the_end_of_an_album() {
        let song = |id: &str, on: bool| json!({"videoId": id, "title": {"runs": [{"text": id}]}, "selected": on, "lengthText": {"runs": [{"text": "3:05"}]},
            "longBylineText": {"runs": [{"text": "Ado", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}}}]}, "menu": {"x": {"likeStatus": "LIKE"}}});
        let v = json!({"a": {"playlistPanelRenderer": {"contents": [
            {"playlistPanelVideoRenderer": song("one", false)},
            {"playlistPanelVideoWrapperRenderer": {"primaryRenderer": {"playlistPanelVideoRenderer": song("two", true)}}},
            {"automixPreviewVideoRenderer": {"x": {"watchPlaylistEndpoint": {"playlistId": "RDAMPL1", "params": "wAEB"}}}}]}}});
        let (t, on, more) = up_next(&v);
        assert_eq!((t.len(), on, t[1].id.as_str(), t[1].secs, t[1].by().as_str(), t[1].liked), (2, 1, "two", 185, "Ado", Some(true)));
        assert_eq!(more, Some(More::Radio { list: "RDAMPL1".into(), params: "wAEB".into() }));
        let v = json!({"continuationContents": {"playlistPanelContinuation": {"contents": [{"playlistPanelVideoRenderer": song("three", false)}], "continuations": [{"nextRadioContinuationData": {"continuation": "tok"}}]}}});
        let (t, _, more) = up_next(&v);
        assert_eq!((t.len(), more), (1, Some(More::Token("tok".into()))));
        assert_eq!(up_next(&json!({"nothing": 1})).0.len(), 0);
    }
}
