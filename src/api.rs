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
        kind, title: text(&v["title"]), sub: text(&v["subtitle"]), art: art(&v["thumbnailRenderer"]),
        video: if own.is_empty() { video } else { own },
        list: [play, s(at(nav, "watchEndpoint.playlistId")), own_list(&id)].into_iter().find(|l| !l.is_empty()).unwrap_or_default(),
        id,
    };
    (!c.title.is_empty() && (!c.id.is_empty() || !c.video.is_empty() || !c.list.is_empty())).then_some(c)
}

enum Item { Song(Track), Other(Card) }

/// musicResponsiveListItemRenderer: a row, either a song or (in search) an artist, album or playlist.
fn row(v: &Value) -> Option<Item> {
    let col = |i: usize| at(&v["flexColumns"][i], "musicResponsiveListItemFlexColumnRenderer.text");
    let title = text(col(0));
    if title.is_empty() || ["Episode", "Podcast", "Profile"].contains(&col(1)["runs"][0]["text"].as_str().unwrap_or("")) { return None } // not music
    let (over, play) = play_of(&v["overlay"]);
    let video = [s(at(v, "playlistItemData.videoId")), over, s(at(col(0), "runs.0.navigationEndpoint.watchEndpoint.videoId"))].into_iter().find(|x| !x.is_empty());
    if let Some(id) = video {
        let mut t = Track { id, title, art: art(&v["thumbnail"]), list: play, entry: s(at(v, "playlistItemData.playlistSetVideoId")), explicit: v["badges"].to_string().contains("EXPLICIT"),
            gone: v["musicItemRendererDisplayPolicy"].as_str().is_some_and(|p| p.contains("GREY_OUT")), ..Default::default() };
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
    // without a play button the list is in the menu, next to the radio that starts from it
    let list = Some(play).filter(|p| !p.is_empty()).or_else(|| lists_in(&v["menu"]).into_iter().find(|l| !l.starts_with("RD"))).unwrap_or_else(|| own_list(&id));
    Some(Item::Other(Card { kind: kind_of(&id, page), title, sub: text(col(1)), art: art(&v["thumbnail"]), id, video: String::new(), list }))
}

/// Every list that a menu can start.
fn lists_in(v: &Value) -> Vec<String> {
    match v {
        Value::Object(m) => m.iter().flat_map(|(k, x)| if k == "watchPlaylistEndpoint" { vec![s(&x["playlistId"])] } else { lists_in(x) }).filter(|l| !l.is_empty()).collect(),
        Value::Array(a) => a.iter().flat_map(lists_in).collect(),
        _ => vec![],
    }
}

/// A playlist's page is named after the playlist.
fn own_list(page: &str) -> String { page.strip_prefix("VL").unwrap_or("").to_string() }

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
    let tiles: Vec<Chip> = items.iter().map(|i| &i["musicNavigationButtonRenderer"]).filter_map(|b| Some(Chip { label: text(&b["buttonText"]), go: go_of(&b["clickCommand"])?, on: false })).filter(|c| !c.label.is_empty()).collect();
    let row_part = if tiles.is_empty() { row_part } else { Row::Tiles(tiles) };
    let empty = match &row_part { Row::Cards(c) => c.is_empty(), Row::Tracks(t) => t.is_empty(), Row::Tiles(_) => false };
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
        let (video, play) = Some(play_of(&top["thumbnailOverlay"])).filter(|p| !p.0.is_empty() || !p.1.is_empty()).unwrap_or_else(|| play_of(&top["buttons"])); // an artist has only the buttons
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
        let own = find(v, "musicEditablePlaylistDetailHeaderRenderer").map_or(String::new(), |e| s(&e["playlistId"]));
        return Some(Head { own, kind, title: text(&h["title"]), by, facts, note: find(&h["description"], "description").map_or(String::new(), text), art: art(&h["thumbnail"]), list: play, video });
    }
    let (h, kind) = [("musicImmersiveHeaderRenderer", Kind::Artist), ("musicVisualHeaderRenderer", Kind::Artist), ("musicHeaderRenderer", Kind::Playlist)].into_iter().find_map(|(k, kind)| Some((v["header"].get(k)?, kind)))?;
    let (video, play) = play_of(&h["playButton"]);
    Some(Head { own: String::new(), kind, title: text(&h["title"]), by: vec![], facts: text(&h["monthlyListenerCount"]), note: text(&h["description"]), art: art(&h["thumbnail"]), list: play, video })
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

/// The filters above search results (songs, albums ...) and above the home page (moods).
fn chips(v: &Value) -> Vec<Chip> {
    list(find(v, "chipCloudRenderer").map_or(&Value::Null, |c| &c["chips"])).iter().filter_map(|c| {
        let c = &c["chipCloudChipRenderer"];
        let (label, nav) = (text(&c["text"]), &c["navigationEndpoint"]);
        let (s_nav, b_nav) = (&nav["searchEndpoint"], &nav["browseEndpoint"]);
        let go = if s_nav["query"].is_string() { Go::Search { q: s(&s_nav["query"]), params: s(&s_nav["params"]) } } else { go_of(nav).filter(|_| b_nav["params"].is_string())? };
        // what these find is not music and has no page here
        let known = !matches!(label.as_str(), "" | "Podcasts" | "Episodes" | "Profiles");
        known.then_some(Chip { label, go, on: c["isSelected"] == true })
    }).collect()
}

/// The playlists a song can go into: id and name.
pub fn playlists(v: &Value) -> Vec<(String, String)> {
    list(at(v, "contents.0.addToPlaylistRenderer.playlists")).iter().map(|p| &p["playlistAddToOptionRenderer"]).map(|p| (s(&p["playlistId"]), text(&p["title"]))).filter(|p| !p.0.is_empty() && !p.1.is_empty()).collect()
}

/// Any browse or search answer, first page or continuation.
pub fn page(v: &Value) -> Page {
    let mut p = Page { head: head_of(v), chips: chips(v), ..Default::default() };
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
            p.rows_go_on = !p.next.is_empty();
        } else {
            p.shelves.extend(shelf(c));
        }
    }
    p.shelves.extend(sorted(loose));
    let g = &more["gridContinuation"];
    if g.is_object() { p.shelves.extend(shelf_of(list(&g["items"]), String::new(), String::new(), None)); p.next = next_of(g); }
    for k in ["musicPlaylistShelfContinuation", "musicShelfContinuation"] {
        if more[k].is_object() {
            let (items, had) = (list(&more[k]["contents"]), p.tracks.len());
            p.tracks.extend(songs(items));
            if p.tracks.len() == had { p.shelves.extend(shelf_of(items, String::new(), String::new(), None)); } // albums, artists or playlists chosen in a search
            p.next = next_of(&more[k]);
            p.rows_go_on = !p.next.is_empty() && p.tracks.len() > had;
        }
    }
    if let Some(a) = find(&v["onResponseReceivedActions"], "continuationItems") {
        p.tracks.extend(songs(list(a)));
        p.next = find(a, "continuationCommand").map_or(String::new(), |c| s(&c["token"]));
        p.rows_go_on = !p.next.is_empty();
    }
    if p.next.is_empty() { p.next = next_of(body); }
    // one kind of result, chosen above: songs become rows, and more of them come while scrolling
    let chosen = v["contents"]["tabbedSearchResultsRenderer"].is_object() && p.chips.iter().any(|c| c.on);
    let bare = p.head.is_none() && p.shelves.len() == 1 && p.shelves[0].title.is_empty(); // the songs of the library come like this
    if let Some(g) = find(body, "gridRenderer").filter(|_| p.next.is_empty()) { p.next = next_of(g); }
    if (chosen || bare) && p.tracks.is_empty() && p.shelves.len() == 1 {
        let rest = find(body, "musicShelfRenderer").map_or(String::new(), next_of);
        if let Row::Tracks(t) = &mut p.shelves[0].row {
            p.tracks = std::mem::take(t);
            p.shelves.clear();
            (p.rows_go_on, p.next) = (!rest.is_empty(), rest);
        } else if chosen && p.next.is_empty() { p.next = rest; }
    }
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

/// What was playing, to be written down and offered again at the next start.
pub fn save_queue(p: &Player) -> Value {
    let link = |l: &Link| serde_json::json!([l.name, l.id]);
    let items: Vec<Value> = p.queue.iter().map(|t| serde_json::json!({
        "id": t.id, "title": t.title, "by": t.artists.iter().map(link).collect::<Vec<_>>(), "album": link(&t.album), "secs": t.secs, "art": t.art, "list": t.list, "entry": t.entry, "liked": t.liked, "explicit": t.explicit,
    })).collect();
    // the list's own order, as places in the shuffled one
    let mut places: std::collections::HashMap<(&str, &str), Vec<usize>> = Default::default();
    for (i, t) in p.queue.iter().enumerate().rev() { places.entry((&t.id, &t.entry)).or_default().push(i); }
    let plain: Vec<usize> = p.plain.iter().filter(|_| p.shuffle).filter_map(|t| places.get_mut(&(t.id.as_str(), t.entry.as_str()))?.pop()).collect();
    let more = match &p.more { Some(More::Rows(t)) => serde_json::json!({"rows": t}), Some(More::Token(t)) => serde_json::json!({"token": t}), _ => Value::Null };
    serde_json::json!({"index": p.index, "at": p.now(), "own": p.own, "repeat": p.repeat as u8, "volume": p.volume, "plain": plain, "more": more, "items": items})
}

/// The other way round, for a player that has nothing yet.
pub fn load_queue(v: &Value, p: &mut Player) {
    let link = |l: &Value| Link { name: s(&l[0]), id: s(&l[1]) };
    let songs: Vec<Track> = list(&v["items"]).iter().filter(|i| i["id"].as_str().is_some_and(|id| !id.is_empty())).map(|i| Track {
        id: s(&i["id"]), title: s(&i["title"]), artists: list(&i["by"]).iter().map(link).collect(), album: link(&i["album"]), secs: i["secs"].as_u64().unwrap_or(0) as u32,
        art: s(&i["art"]), list: s(&i["list"]), entry: s(&i["entry"]), liked: i["liked"].as_bool(), explicit: i["explicit"] == true, gone: false,
    }).collect();
    // the mark of a list's rest may be too old by now: then its radio follows after all, as soon as it is refused
    let more = match (v["more"]["rows"].as_str(), v["more"]["token"].as_str()) { (Some(t), _) => Some(More::Rows(t.into())), (_, Some(t)) => Some(More::Token(t.into())), _ => songs.last().map(|t| More::after(&t.id)) };
    p.take(songs, v["index"].as_u64().unwrap_or(0) as usize, more);
    let plain: Vec<usize> = list(&v["plain"]).iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect();
    let mut all = plain.clone();
    all.sort_unstable();
    if !plain.is_empty() && all.iter().copied().eq(0..p.queue.len()) { (p.plain, p.shuffle) = (plain.iter().map(|i| p.queue[*i].clone()).collect(), true); }
    p.own = v["own"].as_u64().map_or(p.queue.len(), |n| n as usize).min(p.queue.len());
    p.repeat = match v["repeat"].as_u64() { Some(1) => Repeat::All, Some(2) => Repeat::One, _ => Repeat::Off };
    p.volume = v["volume"].as_f64().map_or(p.volume, |n| n.clamp(0.0, 1.0) as f32);
    p.track = p.queue.get(p.index).cloned();
    p.secs = p.track.as_ref().map_or(0.0, |t| t.secs as f32);
    p.pos = (v["at"].as_f64().unwrap_or(0.0) as f32).max(0.0).min(if p.secs > 0.0 { p.secs } else { f32::MAX });
}

/// What a pasted link leads to: a song, or a page.
pub fn link(s: &str) -> Option<std::result::Result<String, Go>> {
    let rest = s.trim().strip_prefix("https://").or_else(|| s.trim().strip_prefix("http://")).unwrap_or(s.trim());
    let (host, path) = rest.split_once('/')?;
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let arg = |k: &str| query.split(['&', '#']).find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).filter(|v| !v.is_empty());
    let video = |id: &str| (id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).then(|| Ok(id.to_string()));
    let page = |id: String| Some(Err(Go::Page { id, params: String::new() }));
    match (host, path.trim_end_matches('/')) {
        ("youtu.be", id) => video(id),
        ("youtube.com" | "music.youtube.com", "watch") => video(arg("v")?),
        ("youtube.com" | "music.youtube.com", "playlist") => page(format!("VL{}", arg("list")?)),
        ("youtube.com", p) if p.starts_with("shorts/") => video(&p[7..]),
        ("youtube.com" | "music.youtube.com", p) if p.starts_with("channel/UC") => page(p[8..].to_string()),
        ("music.youtube.com", p) if p.starts_with("browse/") => page(p[7..].to_string()),
        _ => None,
    }
}

/// What a song is called until somebody knows its name.
pub const UNNAMED: &str = "Song from YouTube";

/// A song handed over from the browser, if that is what it is: the video id is checked, the rest is only text to show.
pub fn sent(v: &Value) -> Option<(Track, f32)> {
    let id = s(&v["video"]);
    if id.len() != 11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') { return None }
    let short = |k: &str| s(&v[k]).chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_string();
    let (title, by) = (short("title"), short("by"));
    let t = Track {
        art: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), title: if title.is_empty() { UNNAMED.into() } else { title },
        artists: if by.is_empty() { vec![] } else { vec![Link { name: by, id: String::new() }] }, secs: v["secs"].as_f64().unwrap_or(0.0).clamp(0.0, 1e6) as u32, id, ..Default::default()
    };
    Some((t, v["at"].as_f64().unwrap_or(0.0).clamp(0.0, 1e6) as f32))
}

/// The parts of a `next` answer that are read here, in the words of Google's partial answers.
macro_rules! song_fields { () => { "videoId,title,thumbnail,playlistSetVideoId,selected,unplayableText,badges,longBylineText,lengthText,navigationEndpoint/watchEndpoint/playlistId,menu/menuRenderer(topLevelButtons/likeButtonRenderer/likeStatus,items/toggleMenuServiceItemRenderer/defaultServiceEndpoint/likeEndpoint/status)" } }
macro_rules! list_fields { () => { concat!("(contents(playlistPanelVideoRenderer(", song_fields!(), "),playlistPanelVideoWrapperRenderer/primaryRenderer/playlistPanelVideoRenderer(", song_fields!(), "),automixPreviewVideoRenderer),continuations)") } }
macro_rules! tab_fields { () => { "contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/tabRenderer" } }
pub const LIST_FIELDS: &str = concat!(tab_fields!(), "/content/musicQueueRenderer/content/playlistPanelRenderer", list_fields!(), ",continuationContents/playlistPanelContinuation", list_fields!());
pub const LYRICS_FIELDS: &str = concat!(tab_fields!(), "/endpoint/browseEndpoint/browseId");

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
        // the site leaves out what cannot be played, too; the chosen song stays, or the list would go on from the wrong place
        if id.is_empty() || r["unplayableText"].is_object() && r["selected"] != true { continue }
        if r["selected"] == true { on = tracks.len(); }
        let mut t = Track { id, title: text(&r["title"]), art: art(&r["thumbnail"]), list: s(at(r, "navigationEndpoint.watchEndpoint.playlistId")), entry: s(&r["playlistSetVideoId"]), explicit: r["badges"].to_string().contains("EXPLICIT"), ..Default::default() };
        byline(list(at(r, "longBylineText.runs")), &mut t);
        t.secs = secs(&text(&r["lengthText"])).max(t.secs);
        // the button says it; where there is none, the menu offers the opposite of what is
        t.liked = find(&r["menu"], "likeStatus").and_then(Value::as_str).map(|l| l == "LIKE").or_else(|| Some(find(&r["menu"], "likeEndpoint")?["status"].as_str()? != "LIKE"));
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

    /// Developer check, with answers of the real site in shots/thin: bridge.js leaves out what is not read here, and that must not change a thing.
    #[test]
    #[ignore]
    fn thin_answers_say_the_same() {
        let mut n = 0;
        for f in std::fs::read_dir("shots/thin").unwrap().flatten().map(|f| f.path()).filter(|f| f.to_string_lossy().ends_with(".full.json")) {
            let read = |f: &std::path::Path| serde_json::from_slice::<Value>(&std::fs::read(f).unwrap()).unwrap();
            let (full, thin) = (page(&read(&f)), page(&read(&std::path::PathBuf::from(f.to_string_lossy().replace(".full.", ".thin.")))));
            println!("{:<28} shelves {} tracks {} chips {} next {}", f.file_name().unwrap().to_string_lossy(), full.shelves.len(), full.tracks.len(), full.chips.len(), !full.next.is_empty());
            let (a, b) = (format!("{full:?}"), format!("{thin:?}"));
            if let Some(i) = a.bytes().zip(b.bytes()).position(|(x, y)| x != y) { let cut = |s: &str| String::from_utf8_lossy(&s.as_bytes()[i.saturating_sub(160)..(i + 120).min(s.len())]).into_owned(); panic!("{}:\n  {}\n  {}", f.display(), cut(&a), cut(&b)); }
            assert_eq!(a.len(), b.len());
            n += 1;
        }
        assert!(n > 0);
    }

    #[test]
    fn what_was_playing_comes_back_as_it_was() {
        let link = |n: &str| Link { name: n.into(), id: format!("UC{n}") };
        let song = |id: &str| Track { id: id.into(), title: format!("T \"{id}\""), artists: vec![link("a"), link("b")], album: link("c"), secs: 200, art: "https://x".into(), list: "PL".into(), entry: "e".into(), liked: Some(true), ..Default::default() };
        let mut p = Player { pos: 42.0, secs: 200.0, ..Default::default() };
        p.take(vec![song("one"), song("two")], 1, None);
        (p.own, p.repeat) = (1, Repeat::One);
        let kept: Value = serde_json::from_str(&save_queue(&p).to_string()).unwrap();
        let back = |v: &Value| { let mut b = Player::default(); load_queue(v, &mut b); b };
        let b = back(&kept);
        assert_eq!((b.queue, b.index, b.own, b.repeat, b.pos, b.track.map(|t| t.id)), (p.queue.clone(), 1, 1, Repeat::One, 42.0, Some("two".into())));
        let mut p = Player { volume: 0.25, ..Default::default() };
        let song = |id: &str| Track { id: id.into(), ..Default::default() };
        p.take_shuffled(["a", "b", "c", "b", "d", "e"].map(song).to_vec(), 2, Some(More::Rows("rest".into())), 5);
        let mut b = back(&save_queue(&p));
        assert_eq!((&b.queue, &b.plain, b.shuffle, &b.more, b.volume), (&p.queue, &p.plain, true, &p.more, 0.25));
        b.turn_shuffle(1);
        assert_eq!((b.queue.iter().map(|t| t.id.as_str()).collect::<String>().as_str(), b.index), ("abcbde", 2), "and its own order is not lost");
        let odd = back(&json!({"items": [{"id": "x"}, {"id": "y"}], "plain": [1, 1], "more": 3}));
        assert_eq!((odd.shuffle, odd.plain.len(), odd.more), (false, 0, Some(More::after("y"))));
        let odd = back(&json!({"items": [{"title": "no id"}, 7, {"id": ""}], "at": -3, "own": 9, "index": 4}));
        assert_eq!((odd.queue, odd.index, odd.own, odd.pos, odd.track), (vec![], 0, 0, 0.0, None));
    }

    #[test]
    fn pasted_links_are_understood() {
        let page = |id: &str| Some(Err(Go::Page { id: id.into(), params: String::new() }));
        for l in ["https://www.youtube.com/watch?v=43sVd39aiAw&list=RD&start_radio=1", "youtu.be/43sVd39aiAw?si=x", "https://music.youtube.com/watch?list=PL1&v=43sVd39aiAw", "https://m.youtube.com/shorts/43sVd39aiAw"] { assert_eq!(link(l), Some(Ok("43sVd39aiAw".into())), "{l}"); }
        assert_eq!(link("https://music.youtube.com/playlist?list=PLabc"), page("VLPLabc"));
        assert_eq!(link("https://music.youtube.com/browse/MPREb_1"), page("MPREb_1"));
        for l in ["nirvana", "AC/DC", "https://example.com/watch?v=43sVd39aiAw", "youtube.com/watch?v=short", "ac/dc thunderstruck"] { assert_eq!(link(l), None, "{l}"); }
    }

    #[test]
    fn a_song_from_the_browser_is_checked() {
        let ok = json!({"video": "dQw4w9WgXcQ", "title": " Never\nGonna ", "by": "Rick", "at": 12.5, "secs": 213});
        let (t, at) = sent(&ok).unwrap();
        assert_eq!((t.id.as_str(), t.title.as_str(), t.by().as_str(), t.secs, at), ("dQw4w9WgXcQ", "NeverGonna", "Rick", 213, 12.5));
        for bad in [json!({"video": "short"}), json!({"video": "../../../etc"}), json!({"video": 7}), json!("x")] { assert!(sent(&bad).is_none(), "{bad}"); }
        assert_eq!(sent(&json!({"video": "dQw4w9WgXcQ", "at": -5})).unwrap().1, 0.0);
    }

    #[test]
    fn filters_playlists_and_songs_that_cannot_be_played() {
        let chip = |l: &str, on: bool| json!({"chipCloudChipRenderer": {"text": {"runs": [{"text": l}]}, "isSelected": on, "navigationEndpoint": {"searchEndpoint": {"query": "ado", "params": l}}}});
        let row = json!({"musicResponsiveListItemRenderer": {"flexColumns": [{"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Usseewa"}]}}}], "playlistItemData": {"videoId": "v"}}});
        let v = json!({"contents": {"tabbedSearchResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {
            "header": {"chipCloudRenderer": {"chips": [chip("Songs", true), chip("Albums", false)]}},
            "contents": [{"musicShelfRenderer": {"title": {"runs": [{"text": "Songs"}]}, "contents": [row], "continuations": [{"nextContinuationData": {"continuation": "more"}}]}}]}}}}]}}});
        let p = page(&v);
        assert_eq!((p.tracks.len(), p.shelves.len(), p.next.as_str(), p.chips.len(), p.chips[0].on), (1, 0, "more", 2, true));
        assert_eq!(p.chips[1].go, Go::Search { q: "ado".into(), params: "Albums".into() });
        let lists = json!({"contents": [{"addToPlaylistRenderer": {"playlists": [{"playlistAddToOptionRenderer": {"playlistId": "PL1", "title": {"runs": [{"text": "Mine"}]}}}]}}]});
        assert_eq!(playlists(&lists), vec![("PL1".to_string(), "Mine".to_string())]);
        let up = |dead: Value| { let mut r = json!({"videoId": "a", "title": {"runs": [{"text": "a"}]}}); if dead.is_object() { r["unplayableText"] = dead; } json!({"playlistPanelRenderer": {"contents": [{"playlistPanelVideoRenderer": r}]}}) };
        assert_eq!((up_next(&up(json!({"runs": []}))).0.len(), up_next(&up(Value::Null)).0.len()), (0, 1));
    }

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
        let offers = |what: &str| up_next(&json!({"playlistPanelRenderer": {"contents": [{"playlistPanelVideoRenderer": {"videoId": "x", "menu": {"menuRenderer": {"items": [{"toggleMenuServiceItemRenderer": {"defaultServiceEndpoint": {"likeEndpoint": {"status": what}}, "toggledServiceEndpoint": {"likeEndpoint": {"status": "?"}}}}]}}}}]}})).0[0].liked;
        assert_eq!((offers("LIKE"), offers("INDIFFERENT")), (Some(false), Some(true)), "the menu offers the opposite");
        for f in [LIST_FIELDS, LYRICS_FIELDS] { assert!(f.matches('(').count() == f.matches(')').count() && !f.contains(' '), "{f}"); }
    }
}
