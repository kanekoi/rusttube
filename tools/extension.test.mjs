// node --test tools/extension.test.mjs
// background.js against a stub `chrome`: the menu, every kind of link, pages from before the extension, the texts, and what reaches the app.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
const EXT = new URL('../extension/', import.meta.url);
const code = fs.readFileSync(new URL('background.js', EXT), 'utf8'), manifest = JSON.parse(fs.readFileSync(new URL('manifest.json', EXT), 'utf8'));
const tick = (ms = 5) => new Promise(r => setTimeout(r, ms));
const NOBODY = 'Could not establish connection. Receiving end does not exist.';

// `page`: what a live page answers; `old`: YouTube tabs without the content script, by id; any other tab is another site
function start({ native = async () => ({ ok: true, play: true }), page = null, old = [], tabs = [] } = {}) {
  const on = {}, log = { native: [], tabs: [], badge: [], title: [], menus: [], later: new Map(), arrived: [], asked: [] }, alive = new Set(page ? [3] : []);
  const event = name => ({ addListener: f => { on[name] = f; } });
  let n = 0;
  const reach = async (what, { target: { tabId }, files }) => { if (!old.includes(tabId)) throw Error('Cannot access contents of the page. Extension manifest must request permission to access the respective host.'); log.arrived.push([tabId, what, ...files]); if (what === 'js') alive.add(tabId); };
  const chrome = {
    runtime: { getManifest: () => manifest, onMessage: event('message'), onInstalled: event('installed'), sendNativeMessage: async (host, m) => { log.native.push([host, m]); return native(m); } },
    contextMenus: { onClicked: event('menu'), removeAll: f => { log.menus.length = 0; f(); }, create: m => log.menus.push(m) },
    action: { onClicked: event('icon'), setBadgeText: async b => { log.badge.push(b); }, setTitle: async t => { log.title.push(t); } },
    scripting: { insertCSS: o => reach('css', o), executeScript: o => reach('js', o) },
    tabs: { query: async q => { log.asked.push(q); return tabs.map(id => ({ id })); }, sendMessage: async (id, m) => { if (!alive.has(id)) throw Error(NOBODY); log.tabs.push([id, m]); return (page ?? (() => ({ ok: true, play: true })))(m); } },
  };
  vm.runInNewContext(code, { chrome, console: { warn() {} }, setTimeout: (f, ms, ...a) => { log.later.set(++n, [f, ms, a]); return n; }, clearTimeout: id => log.later.delete(id) });
  return { on, log };
}
const plain = x => JSON.parse(JSON.stringify(x)); // objects from the other context have other prototypes

test('manifest: as few permissions as possible, and only the two sites', () => {
  assert.equal(manifest.version, '1.0.2');
  assert.deepEqual(manifest.permissions, ['nativeMessaging', 'contextMenus', 'scripting']);
  assert.deepEqual(manifest.host_permissions, manifest.content_scripts[0].matches);
  assert.deepEqual(manifest.host_permissions, ['https://www.youtube.com/*', 'https://music.youtube.com/*']);
});

test('two menu entries, the same after a second install event', async () => {
  const { on, log } = start();
  await on.installed(); await on.installed();
  assert.deepEqual(plain(log.menus.map(m => [m.id, m.title, m.contexts])), [['link', 'Send to RustTube', ['link']], ['page', 'Send to RustTube', ['page', 'video']]]);
  assert.deepEqual(plain(log.menus[0].targetUrlPatterns), ['*://*.youtube.com/watch*', '*://*.youtube.com/shorts/*', '*://*.youtube.com/live/*', '*://youtu.be/*']);
  assert.deepEqual(plain(log.menus[1].documentUrlPatterns), ['*://*.youtube.com/watch*', '*://*.youtube.com/shorts/*', '*://*.youtube.com/live/*']);
});

test('loaded or updated: every open tab of the two sites gets it, one that refuses stops nobody', async () => {
  const { on, log } = start({ tabs: [4, 5, 6], old: [4, 6] });
  await on.installed(); await tick();
  assert.deepEqual(plain(log.asked), [{ url: manifest.host_permissions }]);
  assert.deepEqual(plain(log.arrived), [[4, 'css', 'content.css'], [6, 'css', 'content.css'], [4, 'js', 'content.js'], [6, 'js', 'content.js']]);
});

test('the icon in a tab from before the extension: put in, asked once more', async () => {
  const { on, log } = start({ old: [8] });
  on.icon({ id: 8 }); await tick();
  assert.deepEqual(plain(log.arrived), [[8, 'css', 'content.css'], [8, 'js', 'content.js']]);
  assert.deepEqual(plain(log.tabs), [[8, {}]]);
  assert.deepEqual(log.badge.map(b => b.text), ['…', '✓']);
  assert.equal(log.native.length, 0); // the page sends it
});

test('the page went away while it was sending: not sent a second time', async () => {
  const { on, log } = start({ page: () => { throw Error('A listener indicated an asynchronous response by returning true, but the message channel closed before a response was received'); } });
  on.menu({ linkUrl: 'https://youtu.be/lYBUbBu4W08' }, { id: 3 }); await tick();
  assert.equal(log.native.length, 0);
  assert.equal(log.arrived.length, 0);
  assert.deepEqual([log.badge.at(-1).text, log.title.at(-1).title], ['!', 'The page went away too soon']);
});

const good = [
  ['https://www.youtube.com/watch?v=dQw4w9WgXcQ', 'dQw4w9WgXcQ'],
  ['https://www.youtube.com/watch?list=PLx&index=3&v=9jK-NcRmVcw&pp=abc#t', '9jK-NcRmVcw'],
  ['https://youtu.be/dQw4w9WgXcQ?si=AbCdEfGhIjKlMnOp', 'dQw4w9WgXcQ'],
  ['http://youtu.be/dQw4w9WgXcQ', 'dQw4w9WgXcQ'],
  ['https://www.youtube.com/shorts/_x-Abc12345?feature=share', '_x-Abc12345'],
  ['https://www.youtube.com/live/jfKfPfyJRdk?si=x', 'jfKfPfyJRdk'],
  ['https://youtube.com/live/jfKfPfyJRdk', 'jfKfPfyJRdk'],
  ['https://m.youtube.com/watch?app=desktop&v=dQw4w9WgXcQ', 'dQw4w9WgXcQ'],
  ['https://music.youtube.com/watch?v=lYBUbBu4W08&list=RDAMVMlYBUbBu4W08', 'lYBUbBu4W08'],
];
const bad = ['https://www.youtube.com/watch?v=short', 'https://www.youtube.com/watch?v=dQw4w9WgXcQtoolong', 'https://www.youtube.com/watch?list=PL123', 'https://youtu.be/',
  'https://www.youtube.com/redirect?q=x&v=dQw4w9WgXcQ', 'https://www.youtube.com/watch?x=1#&v=dQw4w9WgXcQ', 'https://evil.example/watch?v=dQw4w9WgXcQ', 'https://evil.example/?u=https://www.youtube.com/watch?v=dQw4w9WgXcQ',
  'https://www.youtube.com.evil.example/watch?v=dQw4w9WgXcQ', 'https://notyoutube.com/watch?v=dQw4w9WgXcQ', 'https://youtu.be.evil.example/dQw4w9WgXcQ', 'https://studio.youtube.com/watch?v=dQw4w9WgXcQ', 'https://www.youtube.com@evil.example/watch?v=dQw4w9WgXcQ',
  'javascript:"https://youtu.be/dQw4w9WgXcQ"'];

for (const [url, id] of good) test('link on another site: ' + url, async () => {
  const { on, log } = start();
  on.menu({ menuItemId: 'link', linkUrl: url, pageUrl: 'https://example.com/' }, { id: 7 });
  await tick();
  assert.deepEqual(plain(log.native), [['com.rusttube.app', { video: id }]]);
  assert.deepEqual(log.badge.map(b => [b.tabId, b.text]), [[7, '…'], [7, '✓']]);
});
for (const url of bad) test('no video in it: ' + url, async () => {
  const { on, log } = start();
  on.menu({ linkUrl: url, pageUrl: 'https://example.com/' }, { id: 7 });
  await tick();
  assert.equal(log.native.length, 0);
  assert.equal(log.badge.at(-1).text, '!');
});
test('content.js reads links with the very same line', () => {
  const line = s => s.match(/const videoIn = .*/)[0];
  const mine = line(code), theirs = line(fs.readFileSync(new URL('content.js', EXT), 'utf8'));
  assert.equal(theirs, mine);
});

test('the watch page itself, and the link wins over the page', async () => {
  const a = start(), b = start();
  a.on.menu({ menuItemId: 'page', pageUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ' }, { id: 1 });
  b.on.menu({ menuItemId: 'link', linkUrl: 'https://youtu.be/lYBUbBu4W08', pageUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ' }, { id: 1 });
  await tick();
  assert.equal(a.log.native[0][1].video, 'dQw4w9WgXcQ');
  assert.equal(b.log.native[0][1].video, 'lYBUbBu4W08');
});

test('a link to a playlist without a song, on a page that plays one: says so and sends nothing', async () => {
  const { on, log } = start({ page: () => ({ ok: true, play: true }) });
  on.menu({ linkUrl: 'https://www.youtube.com/watch?list=PLabc', pageUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ' }, { id: 3 }); await tick();
  assert.deepEqual([log.native.length, log.tabs.length], [0, 0]);
  assert.deepEqual(log.badge.map(b => b.text), ['…', '!']);
  assert.equal(log.title.at(-1).title, 'No video in this link');
});

test('on YouTube the page is asked and nothing is sent twice', async () => {
  const { on, log } = start({ page: () => ({ ok: true, play: true }) });
  on.icon({ id: 3 });
  on.menu({ linkUrl: 'https://youtu.be/lYBUbBu4W08' }, { id: 3 });
  await tick();
  assert.deepEqual(plain(log.tabs), [[3, {}], [3, { video: 'lYBUbBu4W08' }]]);
  assert.equal(log.native.length, 0);
});

test('the icon on a page without YouTube; the badge goes after five seconds, the reason stays', async () => {
  const { on, log } = start();
  on.icon({ id: 3 });
  await tick();
  assert.equal(log.native.length, 0);
  assert.deepEqual([log.badge.at(-1).text, log.title.at(-1).title], ['!', 'No video in this tab']);
  const [f, ms, args] = [...log.later.values()][0]; f(...args);
  assert.deepEqual([ms, log.badge.at(-1).text, log.title.at(-1).title], [5000, '', 'No video in this tab']);
});

test('a second click within five seconds: the first timer does not wipe the second answer', async () => {
  const { on, log } = start();
  on.menu({ linkUrl: 'https://youtu.be/lYBUbBu4W08' }, { id: 7 }); await tick();
  assert.equal(log.later.size, 1);
  on.menu({ linkUrl: 'https://youtu.be/dQw4w9WgXcQ' }, { id: 7 });
  assert.equal(log.later.size, 0); // gone at once
  await tick();
  assert.equal(log.later.size, 1);
  on.icon({ id: 9 }); await tick();
  assert.equal(log.later.size, 2); // another tab has its own
});

test('a menu click without a tab does not fail', async () => {
  const { on, log } = start();
  on.menu({ linkUrl: 'https://youtu.be/lYBUbBu4W08' }, undefined); await tick();
  assert.equal(log.native.length, 1);
});

const answers = [
  [async () => ({ ok: true, play: false }), { ok: true, play: false }],
  [async () => ({ ok: false, play: true }), { why: "RustTube couldn't take this song" }],
  [async () => undefined, { why: "RustTube couldn't take this song" }],
  [async () => { throw Error('Specified native messaging host not found.'); }, { why: "RustTube isn't installed on this PC" }],
  [async () => { throw Error('Failed to start native messaging host.'); }, { why: "RustTube isn't installed on this PC" }],
  [async () => { throw Error('Access to the specified native messaging host is forbidden.'); }, { why: "RustTube doesn't accept this extension" }],
  [async () => { throw Error('Native host has exited.'); }, { why: "RustTube didn't answer" }],
];
for (const [native, want] of answers) test('the page gets ' + JSON.stringify(want), async () => {
  const { on, log } = start({ native });
  const song = { video: 'dQw4w9WgXcQ', title: 'T', by: 'B', at: 12, secs: 213 };
  const got = await new Promise(r => assert.equal(on.message(song, {}, r), true));
  assert.deepEqual(plain(got), want);
  assert.deepEqual(plain(log.native), [['com.rusttube.app', song]]);
});
