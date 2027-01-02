# HoldTheAlt

![HoldTheAlt: hold the Alt key and speak. TinyASR on Windows, 75 languages](docs/holdthealt.png)

Dictation for Windows that stays on your PC. Hold the **left Alt** key, speak, let go, and the text appears at your cursor.
No account and no cloud. Recognition is by [tinyasr](https://github.com/dkaraush/tinyasr), and the idea comes from
[TinyDictate](https://github.com/caliperdynamics/TinyDictate) for the Mac.

**[Download for Windows](https://github.com/adamgdoura6/holdthealt/releases/latest/download/HoldTheAlt-Setup.exe)** or
[try it in your browser](https://adamgdoura6.github.io/holdthealt/) first.

This is an early version. The installer needs no administrator rights.
It is not signed yet, so Windows may warn you: choose **More info > Run anyway**.

## Use

- Press **Ctrl+Alt+H**, or open HoldTheAlt from the Start menu, to change the language, microphone, shortcut and your
  own word list.
- All of tinyasr's 75 languages, and their variants, are in the **Language** list. English, Russian and Ukrainian are
  included. The others download once when you choose them, and then work offline.
- To talk without holding, tap Alt twice. Tap it once more to stop. It stops by itself after 10 minutes.
- To switch between up to three languages, add them in the settings, then press **Alt+1**, **Alt+2** or **Alt+3** (left Alt).
  Until there are two, these keys do nothing special.
- Alt+Tab, AltGr and a quick tap of Alt work as usual. Listening starts once Alt is held for a moment.
- Words appear at the cursor while you speak, a word or so behind you, and the ending is corrected when you let go. If
  there is nowhere to type, they appear above the capsule instead. Turn this off with **Show words while speaking**.
- Press any other key while holding the shortcut to cancel.
- If you type, click or switch windows before the text arrives, nothing is pasted. Choose **Copy last dictation**.
- It does not work while an app running as administrator is in front: Windows hides the keyboard from it.

To update, run the newer installer. To remove it, use Settings > Apps. Your settings and vocabulary stay in
`%APPDATA%\HoldTheAlt` until you delete them.

## Privacy

The only time HoldTheAlt goes online is to download a language you chose, from tinyasr's page on GitHub. The settings
window is drawn by Windows' own WebView2, a part of Microsoft Edge, which may contact Microsoft while it is open. It
never sees what you say.

Audio is only held in memory and is never saved. To spell names correctly, HoldTheAlt reads the title of the window you
are in and up to 500 characters before the cursor, except in password fields. None of it leaves your PC or is saved. The
log (`%LOCALAPPDATA%\HoldTheAlt\holdthealt.log`) records timings and errors, never your words.

## Build

You need [Rust](https://rustup.rs) and [uv](https://docs.astral.sh/uv/).

```sh
uv run --no-project scripts/fetch_models.py
cargo run --release -p holdthealt
```

`crates/core` holds everything that does not need Windows and can be tested anywhere with
`cargo test -p holdthealt-core --release`. `crates/windows` talks to Windows, and `crates/app` ties them together.

`site` is the website. Get its speech files with `uv run --no-project scripts/fetch_site_speech.py`, then serve the folder
with any web server.

## Licence

GPL-3.0-or-later. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
