# RustTube

A native YouTube Music player for Windows, written in Rust. The window takes its colours from the cover that is playing, or from the look
chosen in [WinRust](https://github.com/HuhDept/WinRust) if that is your desktop.

It draws its own interface with Direct2D and plays through the official YouTube Music page, which runs hidden in the app with
your own account. It needs whatever that page needs: in countries where YouTube Music is not offered, that means Premium.
This is an unofficial client. YouTube does not endorse it, and a change on their side can break parts of it.

## Three ways to have it

- **The window**, with your home page, explore, library, history, search, lyrics and queue.
- **The small player** at the tray: click the icon next to the clock. A right click there has play, next, previous and quit; the mouse
  wheel over the small player changes the volume.
- **No window at all**: closing the window leaves the music playing in the tray (a switch in the settings). `RustTube Mini` starts
  it that way; `rusttube.exe --tray` starts it without showing anything.

## Use

| Key | Does |
|---|---|
| Space | play / pause |
| Ctrl + Right / Left | next / previous song |
| Right / Left | jump 5 seconds |
| Ctrl + Up / Down | volume (also the mouse wheel over the volume) |
| Ctrl + K | search; the arrow keys walk through suggestions and menus |
| Up / Down, Page Up / Down, Home / End | scroll the page, the lyrics or the queue |
| F5 | fetch the page again |
| Alt + Left / Right, mouse side buttons | back / forward |
| Esc | close a menu, the full-window player or the small player |

A right click on a song, album, playlist or artist opens what can be done with it: play next, queue, radio, save to a playlist, make a new
one. Songs in the queue can be dragged. The three dots in the player hold the sleep timer, the playback speed, repeating a part of a song,
and mixing in similar ones. A link from YouTube pasted into the search field opens that song, playlist or artist.

The settings have an equalizer, lyrics that follow the song, skipping of talk in music videos, hiding of explicit songs, the colour and
size of everything, and what happens when the window is closed or Windows starts.

## From the browser

`extension/` adds a "Send to RustTube" button to YouTube in Chrome and Edge. Open `chrome://extensions` (or `edge://extensions`),
switch on Developer mode, choose "Load unpacked" and pick the `extension` folder next to the installed program; the settings page has a
button that opens it. It also works in tabs that were open before, on thumbnails, on Shorts, in YouTube Music, by right click on a link, and
with its icon in the toolbar. The browser talks to the app only through its own native messaging, and only for this one extension.
After an update of the app press the reload arrow of the extension on that page once.

## Discord

While a song plays, the Discord app on the same PC shows it on your profile: cover, title, artist, album and progress. A switch in
the settings turns that off. The name after "Listening to" belongs to the application whose ID is `APP` in `src/discord.rs`; make your
own at discord.com/developers to change it.

## What leaves your PC

Besides YouTube Music itself, with your own account:

- **lrclib.net** gets the title, artist, album and length of a song when you open its lyrics. Off: the switch "Lyrics that follow the song".
- **sponsor.ajax.app** (SponsorBlock) gets the first four hex digits of a hash of the video's id, which thousands of videos share. Off: the
  switch "Skip talking in music videos".
- **Discord** gets what plays, through its app on the same PC. Off: the switch "Show songs on Discord".

Nothing else: no statistics, no crash reports, no update check.

## Build and install

```sh
cargo +stable-x86_64-pc-windows-gnu build --release     # needs windres (MSYS2) for the icon
cp target/release/build/webview2-com-sys/*/out/x64/WebView2Loader.dll target/release/
powershell -ExecutionPolicy Bypass -File tools/install.ps1            # -Remove takes it away, -Remove -Data also signs out
```

Tests: `cargo +stable-x86_64-pc-windows-gnu test` and `node --test tools/extension.test.mjs`. The scripts in `tools/` drive a muted test copy outside the screen; it uses your real
account, so what it plays ends up in your history.

## What it keeps

`%LOCALAPPDATA%\Afterglow` (the app's first name): the sign-in and data of the YouTube Music page (`WebView`), covers (`art`, at most
400 MB), your settings, the last home page and library so that the next start shows them at once, and the queue you left.

## Credits

Font: Onest (SIL Open Font License). Icons: Phosphor (MIT). WebView2 bindings: webview2-com (MIT).
