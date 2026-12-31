// Runs inside the official YouTube Music page, and only there. The page fetches, and its player plays; Afterglow keeps the queue
// and draws everything itself, because the site's own queue and screens cost several times what playing does.
(() => {
  if (location.host !== 'music.youtube.com' || window.top !== window || window.__afterglow) return;
  window.__afterglow = true;
  const post = m => chrome.webview.postMessage(m);
  const $ = s => document.querySelector(s);
  const app = () => $('ytmusic-app'), player = () => $('#movie_player');
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  let store = null, turn = 0;

  const ops = {
    // `calm`: the list that follows a song waits until the song runs. Both at once took twice the CPU in that second.
    fetch: async ({ ep, body, calm }) => {
      const until = performance.now() + 6000, runs = () => player().getVideoData()?.video_id === body.videoId && $('video').currentTime > 2;
      while (calm && performance.now() < until && !runs()) await sleep(200);
      return app().networkManager.fetch(ep, body);
    },
    // The player drops a song that comes while the page is only just waking up, so this waits for that and then makes sure.
    load: async ({ video, at }) => {
      const mine = ++turn;
      for (let i = 0; i < 40 && document.hidden; i++) await sleep(25);
      for (let n = 0; n < 5; n++) {
        if (mine !== turn) return; // something newer was asked for
        player().loadVideoById(video, at);
        for (let i = 0; i < 12; i++) { await sleep(50); if (mine !== turn || player().getVideoData()?.video_id === video) return; }
      }
      throw Error('the player did not take the song');
    },
    toggle: () => { const p = player(); [1, 3].includes(p.getPlayerState()) ? p.pauseVideo() : p.playVideo(); },
    seek: ({ t }) => player().seekTo(t, true),
    volume: ({ v }) => { const b = $('ytmusic-player-bar'); b?.updateVolume ? b.updateVolume(v) : player().setVolume(v); },
    still: () => $('ytmusic-you-there-renderer button')?.click(),
    clock: () => $('video')?.currentTime ?? -1,
    // From here on the page only has to play: its queue is emptied, and the screens nobody sees are taken out.
    slim: () => {
      store.dispatch({ type: 'CLEAR' });
      const s = document.createElement('style');
      s.textContent = 'body{display:none!important}';
      document.head.append(s);
      for (const q of ['ytmusic-browse-response', 'ytmusic-search-page', 'ytmusic-guide-renderer', 'ytmusic-nav-bar', '#guide', '#mini-guide', '#browse-page']) document.querySelectorAll(q).forEach(e => e.remove());
    },
  };
  chrome.webview.addEventListener('message', async e => {
    const { id, op, ...args } = e.data;
    try { post({ id, ok: (await ops[op](args)) ?? null }); } catch (x) { post({ id, err: String(x?.message || x) }); }
  });

  // Nobody sees the picture of a music video in here, so the player is asked for its smallest one: less data, less work.
  let small = '';
  const shrink = id => { if (id && id !== small) { small = id; player().setPlaybackQualityRange?.('tiny', 'tiny'); } };

  let seen = '', clockAt = 0, clockT = 0;
  const report = () => {
    const s = store?.getState(), v = $('video');
    if (!s || !v) return;
    const d = player()?.getVideoData?.() || {};
    shrink(d.video_id);
    const m = {
      ev: 'state', id: d.video_id || '', title: d.title || '', by: d.author || '', playing: !v.paused && !v.ended, wait: s.player.playerState === 3,
      secs: v.duration || 0, volume: s.player.volume, ad: !!s.player.adPlaying, there: !!$('ytmusic-you-there-renderer')?.closest('[opened]'),
    };
    const key = JSON.stringify(m), now = performance.now(), due = clockT + (m.playing ? (now - clockAt) / 1000 : 0);
    if (key === seen && Math.abs(due - v.currentTime) < 0.35 && now - clockAt < 8000) return;
    [seen, clockAt, clockT] = [key, now, v.currentTime];
    post({ ...m, t: v.currentTime });
  };

  // The site's own handlers would skip through its queue, which is empty; the keyboard's keys have to reach Afterglow's.
  const keys = () => { for (const [a, k] of [['nexttrack', 'next'], ['previoustrack', 'prev']]) navigator.mediaSession.setActionHandler(a, () => post({ ev: 'key', k })); };

  // What was playing when the site was last used, so the app can offer to go on with it.
  const last = () => {
    const q = store.getState().queue, inner = i => i.playlistPanelVideoRenderer || i.playlistPanelVideoWrapperRenderer?.primaryRenderer?.playlistPanelVideoRenderer;
    return { ev: 'last', index: q.selectedItemIndex, items: q.items.map(inner).filter(Boolean).map(r => ({
      id: r.videoId, title: r.title?.runs?.map(x => x.text).join('') || '',
      by: (r.longBylineText?.runs || []).map(x => [x.text, x.navigationEndpoint?.browseEndpoint?.browseId || '']),
      len: r.lengthText?.runs?.[0]?.text || '', art: r.thumbnail?.thumbnails?.at(-1)?.url || '',
      list: r.navigationEndpoint?.watchEndpoint?.playlistId || '', entry: r.playlistSetVideoId || '',
    })) };
  };

  let tries = 0;
  const wait = setInterval(() => {
    const s = $('#queue')?.queue?.store?.store;
    if (!s || !$('video') || !app()?.networkManager) return;
    // the site brings its last queue back a moment after everything else is there
    if (!s.getState().queue.items.length && tries++ < 12) return;
    clearInterval(wait);
    store = s;
    store.subscribe(() => queueMicrotask(report));
    for (const e of ['playing', 'pause', 'seeked', 'waiting', 'durationchange', 'timeupdate', 'emptied']) document.addEventListener(e, report, true);
    document.addEventListener('ended', () => post({ ev: 'ended', id: player().getVideoData().video_id }), true);
    document.addEventListener('playing', () => { keys(); setTimeout(keys, 1500); }, true);
    if (store.getState().queue.items.length) post(last());
    post({ ev: 'ready', signed: !!ytcfg.get('LOGGED_IN'), volume: store.getState().player.volume });
  }, 200);
  setTimeout(() => { if (typeof ytcfg === 'undefined') post({ ev: 'blocked', title: document.title }); }, 6000);
})();
