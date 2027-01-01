// The service worker: hands a song to the RustTube app, and looks after the right-click menu and the toolbar icon.
const LABEL = 'Send to RustTube';
// the same line is in content.js
const videoIn = url => /^https?:\/\/(?:(?:www\.|m\.|music\.)?youtube\.com\/(?:watch\?(?:[^#]*&)?v=|shorts\/|live\/)|youtu\.be\/)([\w-]{11})(?![\w-])/.exec(url)?.[1];

async function give(song) {
  try {
    const answer = await chrome.runtime.sendNativeMessage('com.rusttube.app', song);
    return answer?.ok ? { ok: true, play: !!answer.play } : { why: answer?.why || "RustTube couldn't take this song" };
  } catch (e) {
    console.warn(e.message);
    if (/not found|failed to start/i.test(e.message)) return { why: "RustTube isn't installed on this PC" };
    if (/forbidden/i.test(e.message)) return { why: "RustTube doesn't accept this extension" };
    return { why: "RustTube didn't answer" };
  }
}

chrome.runtime.onMessage.addListener((song, sender, reply) => {
  give(song).then(reply);
  return true; // the answer comes later
});

// ---- Pages that were open before the extension: Chrome leaves them alone. It refuses this on all but the content script's two sites.

const { matches, css, js } = chrome.runtime.getManifest().content_scripts[0];

async function arrive(tabId) {
  await chrome.scripting.insertCSS({ target: { tabId }, files: css });
  await chrome.scripting.executeScript({ target: { tabId }, files: js });
}

chrome.runtime.onInstalled.addListener(async () => {
  chrome.contextMenus.removeAll(() => {
    const pages = ['*://*.youtube.com/watch*', '*://*.youtube.com/shorts/*', '*://*.youtube.com/live/*'];
    chrome.contextMenus.create({ id: 'link', title: LABEL, contexts: ['link'], targetUrlPatterns: [...pages, '*://youtu.be/*'] });
    chrome.contextMenus.create({ id: 'page', title: LABEL, contexts: ['page', 'video'], documentUrlPatterns: pages });
  });
  for (const tab of await chrome.tabs.query({ url: matches })) arrive(tab.id).catch(() => {}); // a sleeping tab gets it when it wakes up
});

// ---- The menu and the toolbar icon have no button to answer on, so the icon's badge and tooltip do it.

/** On YouTube the page sends the song itself: it knows the title and can pause its player. */
async function ask(tabId, video) {
  const page = () => chrome.tabs.sendMessage(tabId, { video });
  try {
    return await page().catch(async e => {
      if (!/Receiving end does not exist/.test(e.message)) throw e;
      await arrive(tabId);
      return page();
    });
  } catch (e) {
    if (/closed/.test(e.message)) return { why: 'The page went away too soon' }; // it may have sent the song: not a second time
    return video ? give({ video }) : { why: 'No video in this tab' };
  }
}

const timers = {};

async function go(tab, video, empty) {
  const tabId = tab?.id;
  const say = (text, title = LABEL) => {
    clearTimeout(timers[tabId]); // of the song before this one
    Promise.all([chrome.action.setBadgeText({ tabId, text }), chrome.action.setTitle({ tabId, title })]).catch(() => {}); // the tab is closed
  };
  say('…');
  const answer = empty ? { why: 'No video in this link' } : await ask(tabId, video) ?? { why: "RustTube didn't answer" };
  say(answer.ok ? '✓' : '!', answer.why);
  timers[tabId] = setTimeout(say, 5000, '', answer.why);
}

chrome.action.onClicked.addListener(tab => go(tab));
chrome.contextMenus.onClicked.addListener((info, tab) => {
  const video = videoIn(info.linkUrl || info.pageUrl);
  go(tab, video, info.linkUrl && !video); // a link to a playlist without a song must not send the song of this tab instead
});
