# Just Another Bad PC Launcher Hub

One library for every PC launcher, plus your console games, themed after
[the1azreen.neocities.org](https://the1azreen.neocities.org/).

Built with [Tauri 2](https://tauri.app): Rust does the scanning and launching,
and the page in `ui/` is plain HTML, CSS and JavaScript (no bundler).

## What it does

- **Scans Steam, Epic, GOG and Ubisoft Connect** for installed games, with
  cover art (Steam's own cache or CDN, Epic's catalog cache, and GOG Galaxy's
  database for GOG and Ubisoft games). GOG games launch through Galaxy when it
  is installed, otherwise straight from their exe.
- **Every game you own, installed or not.** Games on the accounts linked in
  GOG Galaxy (GOG, Epic, PlayStation, Xbox, Amazon, Ubisoft, EA) come from
  Galaxy's local database; Steam games come from the official Steam Web API
  with your own key (set both up under **Accounts...**). Owned games show
  faded, with a button that installs them through Steam or opens them in
  Galaxy. Copies of one game on several stores share one card, and an
  installed copy always wins.
- **Custom entries** for anything else: an emulator with arguments, any .exe,
  a launcher link, or nothing at all (a catalogue entry for a PS5 or Switch
  game you own). Each can have its own cover image, platform and notes.
- **Game pages**: playtime and last played (from Steam's own files, GOG
  Galaxy, the Steam Web API, and sessions the hub times for custom games),
  your completion status, genres, developer, publisher, release year, critic
  score and a description (from Galaxy, or Steam's store for Steam games).
- A **Continue playing** row, a 🎲 random pick, and sorting by recently
  played, most played, release year or critic score.
- Favourites, search, filters by launcher, platform, status or genre, and
  multi-select for changing many games at once.
- Double-click a cover to play; single-click for details.

Your custom entries and favourites are saved in
`%APPDATA%\com.the1azreen.launcherhub\library.json`; covers you pick are copied
into `covers\` next to it.

## Running it

You need Rust, Node.js and (already on Windows 11) WebView2.

```sh
npm install
npm run dev      # run with a console for logs
npm run build    # installer in src-tauri/target/release/bundle/nsis/
```

`cd src-tauri && cargo test` runs the tests. To see what the scanners find on
your PC: `cargo test print_local_scan -- --ignored --nocapture`.

## Layout

| Path | What's there |
|---|---|
| `ui/` | The page: `index.html`, `css/theme.css` (the site's theme), `css/app.css` (layout), `js/app.js` |
| `ui/assets/` | Fonts, button skins, cursors and window chrome from the site |
| `src-tauri/src/main.rs` | Commands the page calls: scan, save/delete custom games, favourite, launch, open folder |
| `src-tauri/src/scanners/` | One file per launcher; `vdf.rs` reads Steam's file format |
| `src-tauri/src/library.rs` | Loads and saves `library.json` |
| `src-tauri/src/launch.rs` | Starts programs and opens launcher links |

## Adding a launcher

Write `src-tauri/src/scanners/<name>.rs` with a `pub fn scan() -> Result<Vec<Game>, String>`
(return an empty list when that launcher is not installed), then add it to
`SCANNERS` in `scanners/mod.rs`. Still to do:

- **EA app**: uninstall registry entries and `__Installer\installerdata.xml`
- **Xbox / Microsoft Store**: installed packages and the `XboxGames` folder, launch `shell:AppsFolder\<PFN>!App`
