# Worship Presenter (WorshipPresenter)

> Formerly WorshipCue. Cue sheets, settings and data from 1.x carry over.

[한국어](README.md) | **English**

A **worship cue-sheet presentation app** for churches, for Windows 10/11 and Apple-silicon Macs.

Build the order of service ahead of time. During the service you just press **F9 to go live and F6 for the next slide**: Bible passages, song lyrics, hymn PowerPoints, announcements, images and videos go out in order to the sanctuary screen (second monitor) and to OBS.
Based on the Bible presentation app [BibleCast](https://github.com/hahadark/BibleCast).

- **Download**: [latest 2.x](https://github.com/hahadark/WorshipPresenter/releases/latest) — `WorshipPresenter-X.Y.Z-Setup.exe` (installer, recommended) or `WorshipPresenter-X.Y.Z-Portable.zip` (unzip and run).
- **macOS**: `WorshipPresenter-X.Y.Z-mac-arm64.dmg` (Apple silicon only, macOS 11+). Drag it to Applications. It is not signed with an Apple developer certificate, so the first time Control-click the app → Open → Open (macOS 15+: System Settings → Privacy & Security → Open Anyway). Ctrl shortcuts are ⌘ on the Mac. Updates are manual (download the new dmg). From 2.0.3 the Mac stores AI keys and the OBS password in the Keychain. Global shortcuts and PowerPoint-based features are not available on the Mac.
- **English edition**: there is no English-only 2.x build yet; switch the 2.x interface with **View → Language · 언어**. English 1.x: [1.14.1](https://github.com/hahadark/WorshipPresenter/releases/tag/v1.14.1). The 1.x guide is in [docs/v1](docs/v1/README.en.md).
- 2.x can show its interface in English (**View → Language · 언어 → English**), but it ships only with the Korean Revised Version (개역한글). Import an English translation via **File → Import Bible translation…** (JSON, CSV/TSV, Zefania XML, Bethlehem .bdb).

![Worship Presenter control screen (English UI)](docs/images/v2/readme-main-en.png)

<sub>2.2.0. Top: 9 menus (File · Edit · View · Cue sheet · Screen · Connect · Go live · AI · Help) and the control bar · left: cue sheet · middle: Next (yellow) and Live (red) viewers with the text/editor below · right: inspector · bottom: service timeline. The cue sheet shown is an example.</sub>

## What's new in 2.x

- **2.2.0**: the menu bar is now File · Edit · View · Cue sheet · Screen · Connect · Go live · AI · Help (the old Tools menu was split into Connect, Cue sheet and AI; output settings, templates, themes and layouts moved from View to Screen). **Turning the sanctuary screen off now takes Esc twice** (within 1.2 s). The warning band for direct go-live is gone, stage timer/message controls live in the inspector **Stage** tab, and the phone remote, phone camera and web editor were redesigned (remote **All off is a long press**; tapping an item puts it in Next first).
- The control screen was rebuilt in Rust (no Electron), so it starts quickly and uses less memory. The sanctuary screen and OBS pages are the same web output as 1.x.
- On first launch it copies your 1.x data (Bibles, cue sheets, settings) to `%APPDATA%\WorshipPresenter-rs\data`. The 1.x folder is left untouched. **File → Re-import 1.x data…** copies it again.
- OBS browser-source URLs are unchanged.
- 2.0.3 restores 1.x features that were missing: the **AI cue-sheet builder** (File menu; paste order / OpenRouter API / chat-AI answer or result file, with a review card before opening), **drag and drop of files and folders**, **pasting copied files**, **print options** for the cue sheet, hymn-folder filtering and more. Extra windows such as Settings now **close when you click the main window outside them**. On the Mac, AI keys and the OBS password are now stored in the **Keychain**.
- 2.0.2 adds a **Settings center** (9 categories, search, current/default values, reset per item or category, save status, shortcut conflict check), **Output themes** manager (save current design as your own theme, duplicate, rename, delete, import/export, apply to selected outputs and undo), **template duplicate** in the Quick settings bar, and the sanctuary screen now appears **all at once** when turned on instead of flashing white first.

![Output themes (English UI)](docs/images/v2/readme-themes-en.png)

## Install and update

1. Download and run `WorshipPresenter-X.Y.Z-Setup.exe` from [Releases](https://github.com/hahadark/WorshipPresenter/releases/latest).
2. A 1.x installation is replaced in place when you close 1.x; shortcuts are kept.
3. To update 2.x: **Help → Check for a new version → [Download and verify] → [Request installation now (close application)]**. The app closes and the new version is installed. It never restarts on its own during a service.

The app sends an anonymous daily ping (random install ID, version, UI language, OS) to count installations. Turn it off in **Settings → About · Updates**.

## Quick start

1. Connect the projector/TV and turn on the Sanctuary screen (the Sanctuary screen button in the top bar, or **[Turn on now]** on the live viewer; Ctrl+Shift+F). Choose the monitor in **Screen → Output settings**.
2. Add items with the buttons at the bottom left (Hymn·PPT, Bible, Song, Lyrics, Announcement, Title).
3. During the service: click an item to preview it, press **F9** to go live, then **F6** for each next slide. **F5** goes back, **F10** hides the text.
4. Unplanned verse: type `John 3:16` in the search box (Ctrl+K) and press **Ctrl+Enter**.
5. One-off line (announcement fix, parking notice): **Ctrl+T** quick text.

## Default shortcuts

| Key | Action |
|---|---|
| F5 / F6 | Previous / next slide (LIVE) |
| F9 | Send preview live |
| Ctrl+Enter | Send the searched passage live immediately |
| F10 | Hide / restore output text |
| Ctrl+K | Focus search |
| Ctrl+B | Bible book list |
| PageUp / PageDown | Previous / next preview slide |
| Alt+← / Alt+→ | Previous / next verse in preview |
| Ctrl+Home | Preview: start of current chapter |
| Ctrl+↑ / Ctrl+↓ | Preview previous / next cue item |
| F2 | Edit selected item |
| Ctrl+Shift+E | Show / hide editor |
| Ctrl+Shift+F | Turn sanctuary screen on / off |
| Esc twice (within 1.2 s) | Turn sanctuary screen off (a different key turns it off with one press) |
| Ctrl+T / Ctrl+M | Quick text / congregation message |
| Ctrl+L | Find lyrics on the web |
| Ctrl+H / Ctrl+P | Go-live history / print cue sheet |

All of these can be changed in **Settings → Shortcuts**. Fixed keys: Space, ← →, Enter, Alt+1–9 (macros), Ctrl+Z / Ctrl+Y, Ctrl+E, Ctrl+,.

## OBS

Add a **Browser source** (1920×1080) with:

| URL | Output |
|---|---|
| `http://127.0.0.1:37528/outputs/main` | Same as the sanctuary screen |
| `http://127.0.0.1:37528/outputs/overlay` | Transparent lower-third captions |
| `http://127.0.0.1:37528/outputs/stage` | Stage / preacher screen |

If port 37528 is busy the app uses the next free port; copy the exact URL from **Settings → OBS · Broadcast captions**. For a separate streaming PC, turn on **Connect → LAN output** and use the address it shows (`http://192.168.x.x:37550/outputs/overlay?key=…`).

## Not yet

- No English-only 2.x build yet (use 1.14.1 or switch the interface language). The macOS 2.x build is new in 2.0.2 and has not yet had long real-world use.
- Testing with real OBS setups, cameras, Companion/audio gear and multi-monitor rigs is still limited. Do a rehearsal before an important service.
- The control-screen preview shows video/camera backgrounds by name only (they play on the sanctuary screen and in OBS).

## Bible data and copyright

Only the Korean Revised Version (개역한글, public domain) is included. Other Bible texts, commentaries, hymnals, scores, lyrics and song PowerPoints are not included; use them within the permission of their rights holders. The Salvation Army Red Shield and Crest logos are trademarks of The Salvation Army, included for worship presentation by Salvation Army corps and centres.

## License

GPL-3.0-or-later — [LICENSE](LICENSE). Third-party code, fonts, logos and Bible data follow their own terms — [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
The 2.x (Rust) source is on the [`rust` branch](https://github.com/hahadark/WorshipPresenter/tree/rust); this `main` branch keeps the 1.x (Electron) source.
