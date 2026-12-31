# Afterglow

A native YouTube Music player for Windows, written in Rust. The window takes its colours from the cover that is playing.

It draws its own interface with Direct2D and plays through the official YouTube Music page, which runs hidden in the app with
your own account. It needs whatever that page needs: in countries where YouTube Music is not offered, that means Premium.
This is an unofficial client. YouTube does not endorse it, and a change on their side can break parts of it.

## Use

| Key | Does |
|---|---|
| Space | play / pause |
| Ctrl + Right / Left | next / previous song |
| Right / Left | jump 5 seconds |
| Ctrl + Up / Down | volume |
| Ctrl + K | search |
| Alt + Left / Right, mouse side buttons | back / forward |
| Esc | close the full-window player |

Closing the window stops the music. Minimising does not.

## Build and install

```sh
cargo +stable-x86_64-pc-windows-gnu build --release     # needs windres (MSYS2) for the icon
cp target/release/build/webview2-com-sys/*/out/x64/WebView2Loader.dll target/release/
powershell -ExecutionPolicy Bypass -File tools/install.ps1            # -Remove takes it away, -Remove -Data also signs out
```

Tests: `cargo +stable-x86_64-pc-windows-gnu test`. The scripts in `tools/` drive a muted test copy outside the screen; it uses your real
account, so what it plays ends up in your history.

## Discord

While a song plays, the Discord app on the same PC shows it on your profile: cover, title, artist, album and progress. Discord's own
"Share my activity" switch turns that off. The name after "Listening to" belongs to the application whose ID is `APP` in
`src/discord.rs`; make your own at discord.com/developers to change it.

## What it keeps

`%LOCALAPPDATA%\Afterglow`: the sign-in and data of the YouTube Music page (`WebView`) and covers (`art`, at most 400 MB).

## Credits

Font: Onest (SIL Open Font License). Icons: Phosphor (MIT). WebView2 bindings: webview2-com (MIT).
