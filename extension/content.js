// Runs on youtube.com and music.youtube.com: finds out which song is meant and offers the buttons. background.js talks to the app.
// It can run more than once in a page (see the end), so nothing in here is global.
(() => {
  const LABEL = 'Send to RustTube';
  const MUSIC = location.host === 'music.youtube.com';
  const find = (what, where = document) => where?.querySelector(what);
  const words = e => e?.textContent.replace(/\s+/g, ' ').trim() || '';
  // the same line is in background.js
  const videoIn = url => /^https?:\/\/(?:(?:www\.|m\.|music\.)?youtube\.com\/(?:watch\?(?:[^#]*&)?v=|shorts\/|live\/)|youtu\.be\/)([\w-]{11})(?![\w-])/.exec(url)?.[1];
  const seconds = clock => /^\d+(:\d\d){1,2}$/.test(clock) ? clock.split(':').reduce((sum, n) => sum * 60 + +n, 0) : 0;
  const onShort = () => location.pathname.startsWith('/shorts/');
  const ROW = 'ytmusic-responsive-list-item-renderer'; // a song in a list of YouTube Music
  // YouTube Music links every artist's name
  const artists = (what, where = document) => [...where.querySelectorAll(`:is(${what}) a[href*="channel/"]`)].map(words).join(', ');

  // ---- Which song. What the page does not say for certain stays empty.

  /** The video in this tab's player: its <video> and what the app is told about it. */
  function current() {
    let video = videoIn(location.href), player = find('#movie_player'), about, title, by;
    if (MUSIC) {
      // the address only names the song while the big player is open
      video ??= videoIn(find('a.ytp-title-link', player)?.href);
      about = find('.title.ytmusic-player-bar, .ytmusicTrackInfoTitle');
      title = words(about);
      by = artists('.byline.ytmusic-player-bar') || words(find('.ytmusicTrackInfoByline')).split(' • ')[0];
    } else if (onShort()) {
      player = find('#shorts-player');
      about = find('ytd-shorts');
      title = words(find('yt-shorts-video-title-view-model', about));
      by = words(find('yt-reel-channel-bar-view-model a', about));
    } else {
      if (find('ytd-app[miniplayer-is-active]')) video ??= find('ytd-watch-flexy')?.getAttribute('video-id');
      // after a click on the next video the page still shows the last one's title for a moment
      about = find(`ytd-watch-metadata[video-id="${video}"]`);
      title = words(find('h1', about));
      by = words(find('ytd-channel-name a', about));
    }
    if (!video) return null;
    const film = find('video', player);
    // an ad has a clock of its own, and a live stream has no end: its clock counts from some day in the past
    const clock = about && Number.isFinite(film?.duration) && !player.classList.contains('ad-showing');
    const at = clock && !film.ended ? Math.floor(film.currentTime) : 0, secs = clock ? Math.round(film.duration) : 0;
    return { film, song: { video, title, by, at, secs } };
  }

  /** A video somewhere on the page, as its card or row describes it. */
  function onCard(video, link) {
    const song = { video, title: '', by: '', at: 0, secs: 0 };
    const same = `a[href*="${video}"]`; // only words that lead to the same video are its title
    let card = link?.closest(ROW) ?? link, title;
    for (let n = 0; card && n < 7; n++, card = card.parentElement) {
      title = card.matches(same) && find('#video-title', card) || find(`${same}#video-title, h3 ${same}, .title ${same}`, card);
      if (title) break;
    }
    if (!title) return song;
    song.title = words(title);
    // in YouTube's new cards the channel is the first line, as a link or plain, unless the views are: those have an icon or a label
    const line = 'yt-content-metadata-view-model > :first-child';
    song.by = artists('.subtitle, .secondary-flex-columns', card)
      || words(find(`ytd-channel-name a, #byline, ${line} a, ${line} > [role=text]:first-child:not([aria-label])`, card));
    song.secs = [...card.querySelectorAll('badge-shape, .fixed-column, .flex-column > span')].map(e => seconds(words(e))).find(Boolean) || 0;
    return song;
  }

  // ---- The buttons, and what they say.

  function make() {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'to-rusttube';
    button.append(document.createElement('i'), document.createElement('span'));
    button.addEventListener('mousedown', e => e.preventDefault()); // leaves the keyboard with the page: space still pauses the video
    tell(button);
    return button;
  }

  function tell(button, state = '', text = LABEL) {
    button.dataset.state = state;
    button.title = button.lastChild.textContent = text;
  }

  async function deliver(video, link) {
    if (!video) return { why: 'No video in this tab' };
    try {
      const here = current();
      const answer = await chrome.runtime.sendMessage(here?.song.video === video ? here.song : onCard(video, link));
      if (answer?.play) current()?.film?.pause(); // whatever it is: two songs at once is never what was meant
      return answer ?? { why: "RustTube didn't answer" };
    } catch {
      return { why: 'Reload this page first' }; // the extension was updated or removed while the page was open
    }
  }

  /** A second click on the same song, while it is being sent or right after, changes nothing. Another song goes out at once. */
  function send(button, video, link) {
    if (button.answer && button.video === video) return button.answer;
    button.video = video;
    tell(button, 'sending', 'Sending…');
    const answer = button.answer = deliver(video, link);
    answer.then(({ ok, why }) => {
      const latest = () => button.answer === answer; // otherwise the words are about a newer song by now
      if (latest()) tell(button, ok ? 'sent' : 'failed', ok ? 'Sent' : why);
      setTimeout(() => {
        if (!latest()) return;
        button.answer = null;
        tell(button);
        look();
      }, ok ? 1800 : 4500);
    });
    return answer;
  }

  // ---- The button beside like: on the watch page, on a Short, and in YouTube Music's player bar.

  const fixed = make();
  fixed.addEventListener('click', e => {
    e.stopPropagation(); // a click on YouTube Music's bar opens the big player
    const video = current()?.song.video, box = fixed.getBoundingClientRect();
    fixed.lastChild.offsetWidth ? send(fixed, video) : speak(box.left, box.top - 36, video);
  });

  // YouTube builds this place late and sometimes again, so look once a second instead of trusting one event. There is only one button:
  // it can be moved, but never doubled.
  function place() {
    if (!chrome.runtime?.id) return leave(); // the extension was reloaded or removed
    if (document.hidden) return; // nobody sees it: once the tab is in front again
    const next = find(MUSIC ? ':is(ytmusic-player-bar, ytmusic-miniplayer) :is(ytmusic-like-button-renderer, like-button-view-model)'
      : onShort() ? 'ytd-shorts reel-action-bar-view-model > like-button-view-model' : 'ytd-watch-metadata #menu #top-level-buttons-computed');
    if (!next) return;
    if (fixed.parentElement !== next.parentElement) next.before(fixed);
    if (fixed.answer && fixed.video !== current()?.song.video) { // the page went on to the next video: the words are about the last one
      fixed.answer = null;
      tell(fixed);
    }
    if (MUSIC) fixed.hidden = !current();
    if (MUSIC || onShort()) return;
    // YouTube hides what does not fit into this row, so its own buttons come first: without 200 pixels to spare only the mark shows
    const row = fixed.parentElement, theirs = [...row.children].reduce((sum, e) => e === fixed ? sum : sum + e.offsetWidth, 0);
    if (row.clientWidth) fixed.classList.toggle('small', row.clientWidth - theirs < 204);
  }

  // ---- One button for all thumbnails: it goes to the one under the mouse.

  const float = make();
  let mouse, over; // the last event of the mouse, and the thumbnail that has the button
  float.addEventListener('click', () => over && send(float, over.video, over.link));

  function hide() {
    over = null;
    float.hidden = true;
  }

  function put(x, y) {
    float.style.left = x + 'px';
    float.style.top = y + 'px';
    float.style.pointerEvents = over ? '' : 'none'; // words alone never catch a click that is meant for the page
    float.hidden = false;
  }

  /** Answers for what has no room for words itself. */
  function speak(x, y, video) {
    if (!float.answer || float.video !== video) {
      over = null;
      put(x, y);
    }
    return send(float, video);
  }

  /** The thumbnail or song row at an element, and where the button goes on it. */
  function offer(at) {
    const row = at.closest?.(ROW);
    const link = row ? find('a[href*="watch?v="]', row) : at.closest?.('a[href]:not(#movie_player a)');
    const video = videoIn(link?.href), area = row || find('img', link ?? null), box = area?.getBoundingClientRect();
    if (!video || !box) return null;
    if (row) { // the right end of the title is free, the cover and the far end have controls
      const title = find('.title-column', row)?.getBoundingClientRect();
      return title && { video, link, area, x: title.right - 36, y: title.top + title.height / 2 - 16 };
    }
    // small pictures are avatars; a card with another content id is a playlist or a mix
    const id = link.closest('[class*="content-id-"]')?.className;
    if (box.width < 90 || id && !id.split(/\s+/).includes('content-id-' + video)) return null; // a mix is named after its first video
    // no buttons in the top left corner, but sometimes YouTube's "New" label: then the button goes under that
    const label = [...link.querySelectorAll('badge-shape')].map(e => e.getBoundingClientRect())
      .find(r => r.width && r.left < box.left + 40 && r.top < box.top + 40);
    return { video, link, area, x: box.left + 4, y: label ? label.bottom + 4 : box.top + 4 };
  }

  /** Whether the mouse is on it and nothing of the page lies over that corner: the bar at the top, a menu, the player bar. */
  function free({ area, link, x, y }) {
    // the preview that starts to play lies over its thumbnail
    const part = e => area.contains(e) || link.contains(e) || float.contains(e) || !!e?.closest?.('ytd-video-preview');
    // a link can be wider than its picture. The place of the mouse is rounded: a picture that starts at 699.3 is entered at 699
    const box = area.getBoundingClientRect(), { target, clientX: a, clientY: b } = mouse;
    return part(target) && a > box.left - 2 && a < box.right + 2 && b > box.top - 2 && b < box.bottom + 2
      && part(document.elementsFromPoint(x + 16, y + 16).find(e => !float.contains(e)));
  }

  function look() {
    if (float.answer) return;
    // on the preview or the button itself there is nothing new to offer: then the one before still counts
    const next = mouse && [offer(mouse.target), over && offer(over.link)].find(o => o && free(o));
    if (!next) return hide();
    over = next;
    put(next.x, next.y);
  }

  // ---- The toolbar icon and the right-click menu: without `video` they mean the one in this tab. The answer shows in the middle under the
  // page's top bar, where neither site has controls of its player.

  function hear({ video }, sender, reply) {
    speak(innerWidth / 2 - 80, 72, video || current()?.song.video).then(reply);
    return true; // the answer comes later
  }

  // ---- Coming and going. This runs again after an update, and in pages that were open before the extension. The newest copy sends the
  // others away; one that lost its extension leaves by itself.

  const life = new AbortController(), listen = { signal: life.signal, capture: true, passive: true };
  const timer = setInterval(place, 1000);

  function leave() {
    life.abort();
    clearInterval(timer);
    fixed.remove();
    float.remove();
    try { chrome.runtime.onMessage.removeListener(hear); } catch {} // nothing to take back from an extension that is gone
  }

  document.dispatchEvent(new Event('rusttube-leave'));
  document.addEventListener('rusttube-leave', leave, listen);
  document.addEventListener('yt-navigate-finish', place, listen);
  document.addEventListener('visibilitychange', place, listen);
  addEventListener('resize', () => fixed.classList.add('small'), listen); // YouTube measures now, place() a moment later
  document.addEventListener('mousemove', e => { mouse = e; }, listen);
  document.addEventListener('mouseover', e => { mouse = e; look(); }, listen);
  addEventListener('scroll', e => { if (over && e.target.contains(over.area)) look(); }, listen);
  chrome.runtime.onMessage.addListener(hear);
  hide();
  document.body.append(float);
  place();
})();
