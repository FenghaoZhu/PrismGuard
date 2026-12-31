<p align="center"><img src="crates/app/assets/prismguard.svg" width="112" alt="PrismGuard"></p>

<h1 align="center">PrismGuard</h1>

<p align="center"><b>English</b> | <a href="README.zh-CN.md">简体中文</a></p>

See what the programs on your computer quietly do, and stop them. Windows 11 only.

- **Flare**: which program read your clipboard, which sites it went to, which files it touched, whether it used your camera or microphone or set itself to start with Windows, each in one plain sentence.
- **Net**: shut a program you don't trust in, so it can use only the folders you allow, and keep it offline if you like. It wears the mask from the start.
- **Mask**: show a program stand-in folders and a made-up computer: pick one, or fill in your own.

Records stay on your own computer, encrypted, and are never uploaded. The window speaks 简体中文, 繁體中文, English, 日本語, 한국어, Deutsch, Français, Español and Русский.

## A look

The programs and records in these pictures are made-up sample data.

![Overview](screenshots/overview-en.png)

Flare: today's activity at a glance; click a tile for all its records.

![Flare](screenshots/flare-en.png)

The flow chart: which sites each program went to; the thicker the line, the more often.

![Flow chart](screenshots/flow-en.png)

Net: what was stopped, and which program tried.

![Net](screenshots/net-en.png)

## Download and use

1. Open [Releases](https://github.com/FenghaoZhu/PrismGuard/releases), download `PrismGuardSetup-<version>.exe`, double-click it and click Install. (Or download the zip, unpack it and double-click `PrismGuard.exe`.)
2. PrismGuard then runs in the tray at the bottom right and keeps recording after you close the window.
3. To shut a program in: add it on the Net page, and start it from PrismGuard or its desktop shortcut from then on.

If Windows says it protected your PC the first time, click "More info", then "Run anyway". Buttons with 🛡 ask Windows to confirm: click Yes.

## Updates

The installed PrismGuard asks GitHub at most once a day whether there is a new version, and says so at the top of the Overview; "Update" downloads it, checks it, installs it and opens it again. Only GitHub is contacted and no records are sent; switch it off under Updates in Settings if you like. The portable zip doesn't check.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE): free for non-commercial use, **no commercial use** without the author's permission.

## Developers

Needs Rust and the Visual Studio C++ build tools: `cargo build --release`, `cargo test`; `tools/release.py` packs a release, `tools/i18n.py` keeps the language tables.
