# Just Another Bad PC Launcher Hub

One library for every PC launcher, plus your console games, themed after
[the1azreen.neocities.org](https://the1azreen.neocities.org/).

Built with [Tauri 2](https://tauri.app): Rust does the scanning and launching,
and the page in `ui/` is plain HTML, CSS and JavaScript (no bundler).

![The library: Steam, Epic, GOG, Ubisoft, PlayStation and emulated games together, with a Continue playing row](docs/screenshots/library.jpg)

## Install

Download `Launcher Hub_x.y.z_x64-setup.exe` from the
[latest release](https://github.com/The1Azreen/JustAnotherBadPcLauncherHub/releases/latest)
and run it. It installs for your user only, with no admin prompt. The installer
isn't code-signed yet, so Windows SmartScreen may warn you first: choose
**More info**, then **Run anyway**.

The hub checks for a new version each time it starts. When there is one, an
**Update** button appears in the sidebar; click the version number on the
taskbar to check by hand. Updates are signed, and the hub refuses any download
that isn't.

## What it does

- **Scans Steam, Epic, GOG, Ubisoft Connect, the EA app, the Xbox app,
  Amazon Games, Battle.net, the Rockstar Games Launcher, the Riot Client and
  the itch app** for installed games, with cover art (Steam's own cache or
  CDN, Epic's catalog cache, itch's covers, and GOG Galaxy's database for the
  rest; Battle.net, Rockstar and Riot games get theirs from **Art...**). GOG games launch
  through Galaxy when it is installed, otherwise straight from their exe; Xbox
  games start the way the Start menu starts them. Installed EA and Xbox games
  share a card with the copy GOG Galaxy lists as owned.
- **Every game you own, installed or not.** Games on the accounts linked in
  GOG Galaxy (GOG, Epic, PlayStation, Xbox, Amazon, Ubisoft, EA) come from
  Galaxy's local database; Steam games come from the official Steam Web API
  with your own key (set both up under **Settings...**). Owned games show
  faded, with a button that installs them through Steam or opens them in
  Galaxy. Copies of one game on several stores share one card, and an
  installed copy always wins.
- **Custom entries** for anything else: an emulator with arguments, any .exe,
  a launcher link, or nothing at all (a catalogue entry for a PS5 or Switch
  game you own). Each can have its own cover image, platform and notes.
- **Emulators** (under **Emulators...**): set each one up once with its
  program and ROM folders, and every rescan lists the games in them. Known
  emulators (DuckStation, PCSX2, RPCS3, shadPS4, PPSSPP, Dolphin, Cemu,
  Ryujinx, Azahar, melonDS, mGBA, Flycast, RetroArch per system and more)
  fill in their own command line and file types. Tracks a .cue, .gdi or .m3u
  lists are not shown as separate games, PS3/PS4 games kept as folders are
  found by their PARAM.SFO (RPCS3's own installed games too), and box art
  comes from the libretro thumbnail project, matched by name.
- **Game pages**: playtime and last played (from Steam's own files, GOG
  Galaxy, the Steam Web API, and sessions the hub times itself),
  your completion status, genres, developer, publisher, release year, critic
  score and a description (from Galaxy, or Steam's store for Steam games).
- **Covers and banners**: game pages open with a wide banner (Steam's and
  GOG Galaxy's own art, for almost every game). **Art...** on a game's page
  picks another cover or banner from [SteamGridDB](https://www.steamgriddb.com)'s
  community art (add a free API key under **Settings**) or from an image file.
  Fullscreen mode shows the banner behind the grid.
- **Session tracking for every launcher**: an installed game is timed while
  anything from its install folder runs, whether you started it from the hub,
  Steam, a desktop shortcut or anywhere else (while the hub runs, in the tray too). So EA,
  Xbox, Epic and Ubisoft games get playtime too. A session a launcher already
  counts (Steam, GOG Galaxy) isn't added twice, and the card shows ▶ PLAYING
  meanwhile. Turn it off under **Settings**, or untick "Time when started
  elsewhere" on the page of a tool that runs all day. Emulated games are
  timed only when started from the hub.
- **Achievements**: progress on each game's page, and the full list with
  icons, unlock dates and how rare each one is. Steam's come from its files
  on this PC; Xbox, EA, GOG and PlayStation ones from GOG Galaxy, for the
  launchers you've linked there.
- A **Continue playing** row, a 🎲 random pick, and sorting by recently
  played, most played, release year, critic score or achievements.
- **Collections**: your own shelves, like "Co-op with friends" or "Short
  games", in the sidebar and as tabs in fullscreen mode. Add a game from its
  page, or many at once with Select.
- Favourites, search, filters by launcher, platform, status or genre, and
  multi-select for changing many games at once.
- Double-click a cover to play; single-click for details.
- **Stats**: playtime over time by week or month, total time played, the most played games, hours by launcher
  and genre, games per platform, how much of each store is installed, your
  completion statuses, achievements and the release years of your library. Click a bar to
  open that part of the library. Launchers keep only lifetime totals, so the
  hub keeps its own history from the day you install it: what each total grew
  by between scans (games started anywhere count), plus the sessions it times
  for games whose launcher keeps no playtime.
- **Fullscreen controller mode** for the couch: big covers, tabs for recently
  played, installed, favourites and each platform, and a details sheet with
  Play. Open it with **🎮 Fullscreen mode**, F11, or Start on a controller;
  its menu can make the hub start in it.
- **Tray icon and start with Windows**: closing the window keeps the hub in
  the tray, still timing games you start anywhere. Click the icon to open it;
  right-click for fullscreen mode, your recently played games (one click
  plays) and Quit. Under **Settings**, the hub can start with Windows, quietly
  in the tray, and closing can quit it instead. Opening the hub again brings
  back the copy that's already running.

## Screenshots

**Game pages** show a banner, playtime, last played, your status, collections, facts, genres and a description.

![Details of Halo: The Master Chief Collection: a banner, playtime, status, developer, publisher, critic score, description and achievements](docs/screenshots/details.jpg)

**Achievements** open from a game's page: unlocked first, newest first, with how many players have each.

![Halo: The Master Chief Collection at 143 of 700 achievements, with icons, unlock dates and rarity](docs/screenshots/achievements.jpg)

**Emulated games** get box art from the libretro thumbnail project.

![N64 games from a ROM folder, each with its box art](docs/screenshots/emulated.jpg)

**Emulators** are set up once; known ones fill in their own command line and file types.

| Your emulators | Setting one up |
| --- | --- |
| ![The Emulators dialog listing Dolphin, melonDS, RetroArch, RPCS3 and Flycast](docs/screenshots/emulators.jpg) | ![Editing Dolphin: program, platform, arguments, file types and folders](docs/screenshots/emulator-edit.jpg) |

**Collections** sit in the sidebar; a game's page shows which it's in, and adds it to more with a click.

| A collection | On a game's page |
| --- | --- |
| ![The Co-op with friends collection holding three games](docs/screenshots/collections.jpg) | ![Collection chips on Halo: The Master Chief Collection's page](docs/screenshots/collection-details.jpg) |

**Multi-select** changes the platform, status, collections, favourite or hidden state of many games at once.

![Four games selected, with the bulk change bar above the grid](docs/screenshots/select.jpg)

**Stats** sums up the library; hover a bar for details, click it to see those games.

![Stats: 4,992 hours played, most played games, hours by launcher, genre and platform](docs/screenshots/stats.jpg)

![Stats: the games closest to every achievement, next to release years](docs/screenshots/stats-achievements.jpg)

**Fullscreen controller mode** puts one game in focus at a time, over its own blurred cover art.

| Browsing | A game's sheet |
| --- | --- |
| ![Fullscreen mode: tabs along the top, a grid of large covers with Half-Life in focus](docs/screenshots/big-grid.jpg) | ![Fullscreen mode details: cover, playtime, description and Play, Favourite and Back](docs/screenshots/big-details.jpg) |

| Controller | Keyboard | Does |
| --- | --- | --- |
| D-pad, left stick | Arrow keys | Move |
| A | Enter | Open a game, choose |
| B | Escape | Back |
| Y | F | Favourite |
| X | R | Random game in this tab |
| LB / RB | Q / E | Previous / next tab |
| LT / RT | Page Up / Page Down | A page up / down |
| Start | M | Menu: rescan, start in this mode, leave, close |
| View | F11 | Leave fullscreen mode |

The controller is only read while the hub has focus, so buttons pressed in a
game never reach it.

Your custom entries and favourites are saved in
`%APPDATA%\com.the1azreen.launcherhub\library.json`; covers you pick are copied
into `covers\` next to it.

## Running it

You need Rust, Node.js and (already on Windows 11) WebView2.

```sh
npm install
npm run dev                    # run with a console for logs
npm run build -- --no-bundle   # just the app, in src-tauri/target/release/
```

A full `npm run build` also makes the installer and its update signature, so
it needs the signing key: set `TAURI_SIGNING_PRIVATE_KEY` (the key file's
contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

`cd src-tauri && cargo test` runs the tests. To see what the scanners find on
your PC: `cargo test print_local_scan -- --ignored --nocapture`.

## Releasing

1. Bump `version` in `src-tauri/Cargo.toml` (the app's only version number)
   and commit.
2. Tag it with the notes people see in the update dialog, and push the tag:
   ```sh
   git tag -a v0.2.0 -m "Collections, session tracking for every launcher"
   git push origin v0.2.0
   ```
3. The **Release** workflow builds the installer, signs the update and
   publishes the release with the `latest.json` installed copies read.

The workflow needs the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Keep a backup of the key: without it,
installed copies can't be sent updates.

## Layout

| Path | What's there |
|---|---|
| `ui/` | The page: `index.html`, `css/theme.css` (the site's theme), `css/app.css` (layout), `js/app.js` |
| `ui/assets/` | Fonts, button skins, cursors and window chrome from the site |
| `src-tauri/src/main.rs` | Commands the page calls: scan, save/delete custom games, favourite, launch, open folder |
| `src-tauri/src/scanners/` | One file per launcher; `vdf.rs` reads Steam's file formats; `achievements.rs` reads unlocks |
| `src-tauri/src/library.rs` | Loads and saves `library.json` |
| `src-tauri/src/launch.rs` | Starts programs and opens launcher links |
| `src-tauri/src/sessions.rs` | Times play sessions by watching the game's folder |
| `src-tauri/src/art.rs` | Finds covers and banners on SteamGridDB |
| `src-tauri/src/history.rs` | Keeps the playtime history behind playtime over time |

## Adding a launcher

Write `src-tauri/src/scanners/<name>.rs` with a `pub fn scan() -> Result<Vec<Game>, String>`
(return an empty list when that launcher is not installed), then add it to
`SCANNERS` in `scanners/mod.rs`. A new store also needs a `Source` in
`model.rs`, a name in `SOURCE_NAMES` (`ui/js/app.js`) and a badge colour in
`ui/css/app.css`. `uninstall_entries()` in `scanners/mod.rs` lists Windows'
installed programs, where many launchers leave everything needed. If two
launchers list one folder, the first in `SCANNERS` keeps it. An installed game meets its owned entry by
id, by GOG Galaxy's grouping, or by title on the same store.
