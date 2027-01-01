// Runs inside the official YouTube Music page, and only there. The page fetches, and its player plays; RustTube keeps the queue
// and draws everything itself, because the site's own queue and screens cost several times what playing does.
(() => {
  if (location.host !== 'music.youtube.com' || window.top !== window || window.__rusttube) return;
  window.__rusttube = true;
  const post = m => chrome.webview.postMessage(m);
  const $ = s => document.querySelector(s);
  const app = () => $('ytmusic-app'), player = () => $('#movie_player');
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  let store = null, turn = 0, rate = 1, warm = false; // warm: it has made a sound, so from now on it may start songs in the background
  // the song the app wants; whether the player has it; and the one whose end has been told
  let asked = '', ours = false, over = '';
  // Right after a change the <video> still has the last song in it, while the player names the new one already. Until it was emptied, or this
  // moment has passed, nothing it says counts.
  let old = 0;
  const stale = () => performance.now() < old;
  const finish = () => { if (asked && over !== asked && !stale()) { over = asked; post({ ev: 'ended', id: asked }); } };
  // The listener did something, only not in this page. The site counts that before it asks whether anyone is still there.
  const touched = () => { document.dispatchEvent(new MouseEvent('mousedown', { bubbles: true })); player()?.updateLastActiveTime?.(); };
  const asks = () => !!$('ytmusic-you-there-renderer')?.closest('tp-yt-paper-dialog')?.opened;
  // most of an answer is menus and tracking: only the part that is needed crosses over
  const part = (v, keys) => {
    if (!v || typeof v !== 'object') return;
    for (const k of keys) if (v[k]) return { [k]: v[k] };
    for (const x of Object.values(v)) { const r = part(x, keys); if (r) return r; }
  };

  // Nine tenths of a page's answer are menus, tracking, and words and colours for a screen that is not there. They stay here: taken apart on the
  // other side they cost more memory than anything else the app has. Of a menu only the heart and the lists it can start are of use.
  const JUNK = new Set(['trackingParams', 'clickTrackingParams', 'loggingContext', 'loggingDirectives', 'responseContext', 'frameworkUpdates', 'accessibility', 'accessibilityData', 'accessibilityPlayData',
    'accessibilityPauseData', 'watchEndpointMusicSupportedConfigs', 'thumbnailCrop', 'thumbnailScale', 'playIcon', 'pauseIcon', 'playingIcon', 'iconColor', 'iconLoadingColor', 'activeBackgroundColor',
    'loadingIndicatorColor', 'activeScaleFactor', 'buttonSize', 'rippleTarget', 'playingText', 'serviceEndpoint', 'onTap', 'microformat', 'background', 'customIndexColumn']);
  // `command` and `commands` are long, but the mark of a list's next part can be in them.
  const gist = menu => {
    const lists = [], walk = v => { if (v && typeof v === 'object') for (const k in v) k === 'watchPlaylistEndpoint' ? lists.push({ [k]: { playlistId: v[k].playlistId } }) : walk(v[k]); };
    walk(menu);
    return { ...part(menu, ['likeStatus']), lists };
  };
  const thin = v => {
    if (v && typeof v === 'object') for (const k in v) { if (JUNK.has(k)) v[k] = undefined; else if (k === 'menu') v[k] = gist(v[k]); else thin(v[k]); } // what is undefined is not sent
    return v;
  };

  // The equalizer: ten filters between the player and the speakers. Built only when it is wanted, because from then on all sound runs
  // through it.
  let sound = null, idle = 0, flat = 0;
  const wire = () => {
    const film = $('video');
    if (!sound || !film || sound.film === film) return;
    [sound.film, sound.from] = [film, sound.ctx.createMediaElementSource(film)];
    route();
  };
  // switched off it goes straight to the speakers: then the filters have nothing to work on
  const route = () => { sound.from?.disconnect(); sound.from?.connect(sound.off ? sound.ctx.destination : sound.filters[0]); };
  // It works all the time it is there, so it rests while nothing plays. A song cannot play into one that rests: everything that starts one wakes it.
  const rouse = () => { clearTimeout(idle); return sound?.ctx.resume(); };
  const hush = () => { clearTimeout(idle); idle = setTimeout(() => { if (sound && $('video')?.paused) sound.ctx.suspend(); }, 3000); };

  const ops = {
    eq: ({ bands }) => {
      if (!sound) {
        if (!bands.some(Boolean)) return;
        const ctx = new AudioContext({ latencyHint: 'playback' }), level = ctx.createGain();
        const filters = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].map((f, i) => {
          const b = ctx.createBiquadFilter();
          b.type = i === 0 ? 'lowshelf' : i === 9 ? 'highshelf' : 'peaking';
          b.frequency.value = f;
          b.Q.value = 1.1;
          return b;
        });
        filters.reduce((a, b) => (a.connect(b), b)).connect(level).connect(ctx.destination);
        sound = { ctx, filters, level, film: null, from: null, off: false };
      }
      const off = !bands.some(Boolean);
      clearTimeout(flat);
      if (!off && sound.off) { sound.off = false; route(); }
      const now = sound.ctx.currentTime;
      bands.forEach((g, i) => sound.filters[i].gain.setTargetAtTime(g, now, 0.05));
      sound.level.gain.setTargetAtTime(10 ** (-Math.max(0, ...bands) / 20), now, 0.05); // quieter by what the strongest band adds: it never distorts
      if (off && !sound.off) flat = setTimeout(() => { sound.off = true; route(); }, 400); // once the bands are back at zero, so nothing clicks
      wire();
      if ($('video')?.paused) return hush();
      return rouse();
    },
    // `calm`: the list that follows a song waits until the song runs. Both at once took twice the CPU in that second.
    // `fields`: Google's servers leave out what is not in this list. Of the songs that follow one that is a twelfth of the answer, and taking the
    // whole of it apart was what cost most memory when a song started. Should they ever refuse the list, the whole answer does, too.
    fetch: async ({ ep, body, calm, only, fields }) => {
      const until = performance.now() + 6000, runs = () => player()?.getVideoData?.()?.video_id === body.videoId && ($('video')?.currentTime ?? 0) > 2;
      while (calm && performance.now() < until && !runs()) await sleep(200);
      const net = app().networkManager, all = () => net.fetch(ep, body);
      const v = await (fields ? net.fetch(ep + '?fields=' + encodeURIComponent(fields), body).catch(all) : all());
      net.clearCache?.(); // it would keep whole pages; what is worth keeping RustTube keeps itself
      return only ? part(v, only) ?? {} : /^\/(browse|search)$/.test(ep) ? thin(v) : v;
    },
    // The player drops a song that comes while the page is only just waking up, so this waits for that and then makes sure.
    load: async ({ video, at, hand, seen }) => {
      const mine = ++turn;
      [asked, ours, over] = [video, false, ''];
      rouse();
      if (hand) touched();
      if (asks()) ops.still();
      for (let i = 0; i < 40 && document.hidden && (seen || !warm); i++) await sleep(25);
      for (let n = 0; n < 5; n++) {
        if (mine !== turn) return; // something newer was asked for
        old = performance.now() + 3000;
        player().loadVideoById(video, at);
        for (let i = 0; i < 12; i++) { if (mine !== turn) return; if (player().getVideoData()?.video_id === video) { ours = true; return; } await sleep(50); }
      }
      throw Error('the player did not take the song');
    },
    // a song that has ended and is played once more can end once more
    toggle: ({ play }) => { touched(); if (asks()) ops.still(); if (play) { over = ''; rouse(); } play ? player().playVideo() : player().pauseVideo(); },
    seek: ({ t }) => { touched(); over = ''; player().seekTo(t, true); },
    volume: ({ v }) => { const b = $('ytmusic-player-bar'); b?.updateVolume ? b.updateVolume(v) : player().setVolume(v); },
    still: () => { touched(); $('ytmusic-you-there-renderer button')?.click(); },
    speed: ({ r }) => { rate = r; player().setPlaybackRate(r); },
    clock: () => $('video')?.currentTime ?? -1,
    // From here on the page only has to play: its queue is emptied, and the screens nobody sees are taken out.
    slim: () => {
      // the songs, and the radio of its own that it would go on with at the end of ours
      let left = 200; // should clearing ever stop to work, it must not be tried for ever
      const empty = () => { const q = store.getState().queue; if ((q.items.length || q.automixItems?.length) && left-- > 0) store.dispatch({ type: 'CLEAR' }); };
      empty();
      store.subscribe(() => queueMicrotask(empty)); // the site may bring its last queue back later still
      const mine = document.createElement('style');
      mine.textContent = 'body{display:none!important}';
      document.head.append(mine);
      for (const q of ['ytmusic-browse-response', 'ytmusic-search-page', 'ytmusic-guide-renderer', 'ytmusic-nav-bar', '#guide', '#mini-guide', '#browse-page', '#side-panel']) document.querySelectorAll(q).forEach(e => e.remove());
      for (const s of [...document.scripts]) if (s.text.length > 5000) s.remove(); // they have run; what is left is a megabyte of text
      for (const s of document.querySelectorAll('style, link[rel=stylesheet]')) if (s !== mine) s.remove(); // twelve thousand rules for how things look
    },
  };
  chrome.webview.addEventListener('message', async e => {
    const { id, op, ...args } = e.data;
    try { post({ id, ok: (await ops[op](args)) ?? null }); } catch (x) { post({ id, err: String(x?.message || x), online: navigator.onLine }); }
  });

  // Nobody sees the picture of a music video in here, so the player is asked for its smallest one: less data, less work.
  let small = '';
  const shrink = id => { if (id && id !== small) { small = id; player().setPlaybackQualityRange?.('tiny', 'tiny'); } };

  let seen = '', clockAt = 0, clockT = 0;
  const report = () => {
    const s = store?.getState(), v = $('video');
    if (!s || !v) return;
    const d = player()?.getVideoData?.() || {};
    // the site went on to a song of its own: that means ours is over
    if (ours && d.video_id && d.video_id !== asked) { ours = false; player().pauseVideo(); finish(); return; }
    if (stale()) return;
    shrink(d.video_id);
    const m = {
      ev: 'state', id: d.video_id || '', title: d.title || '', by: d.author || '', playing: !v.paused && !v.ended, wait: s.player.playerState === 3,
      secs: v.duration || 0, volume: s.player.volume, ad: !!s.player.adPlaying, there: asks(), runs: v.currentTime > 0.3, // one word more once it really runs
    };
    const key = JSON.stringify(m), now = performance.now(), due = clockT + (m.playing ? (now - clockAt) / 1000 : 0);
    if (key === seen && Math.abs(due - v.currentTime) < 0.35 && now - clockAt < 8000) return;
    [seen, clockAt, clockT] = [key, now, v.currentTime];
    post({ ...m, t: v.currentTime });
  };

  // The site's own handlers would skip through its queue, which is empty; the keyboard's keys have to reach RustTube's.
  const keys = () => { for (const [a, k] of [['nexttrack', 'next'], ['previoustrack', 'prev'], ['play', 'play'], ['pause', 'pause']]) navigator.mediaSession.setActionHandler(a, () => post({ ev: 'key', k })); };

  let tries = 0, up = false;
  const wait = setInterval(() => {
    // pages can be fetched long before the player is ready
    if (!up && app()?.networkManager && typeof ytcfg !== 'undefined') { up = true; post({ ev: 'up', signed: !!ytcfg.get('LOGGED_IN'), who: ytcfg.get('DATASYNC_ID') || '' }); }
    const s = $('#queue')?.queue?.store?.store;
    if (!s || !$('video') || !player()?.loadVideoById || !up) return;
    // the site brings its last queue back a moment after everything else is there, and would put its song over ours
    if (!s.getState().queue.items.length && tries++ < 24) return;
    clearInterval(wait);
    store = s;
    store.subscribe(() => queueMicrotask(report));
    for (const e of ['emptied', 'loadedmetadata']) document.addEventListener(e, () => { old = 0; }, true);
    for (const e of ['playing', 'pause', 'seeked', 'waiting', 'durationchange', 'timeupdate', 'emptied', 'iron-overlay-opened', 'iron-overlay-closed']) document.addEventListener(e, report, true);
    document.addEventListener('ended', finish, true);
    for (const [e, f] of [['play', rouse], ['playing', rouse], ['pause', hush], ['ended', hush]]) document.addEventListener(e, () => { if (sound) f(); }, true);
    document.addEventListener('playing', () => { warm = true; wire(); keys(); setTimeout(keys, 1500); if (player().getPlaybackRate?.() !== rate) player().setPlaybackRate(rate); }, true);
    // removed, not offered here, no connection: the site would skip on in its own queue
    player().addEventListener('onDetailedError', e => { if (asked && (!ours || player().getVideoData()?.video_id === asked)) post({ ev: 'failed', id: asked, code: String(e?.errorCode || ''), online: navigator.onLine }); });
    post({ ev: 'ready', volume: store.getState().player.volume });
  }, 100);
  // either YouTube Music says that it is not offered here, or something else answered in its place (a hotel's login page, an error)
  setTimeout(() => { if (typeof ytcfg === 'undefined') post({ ev: 'blocked', really: /not available/i.test(document.title + document.body?.innerText) }); }, 6000);
})();
