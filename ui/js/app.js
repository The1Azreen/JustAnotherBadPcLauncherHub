// The launcher's page. Talks to the Rust side through window.__TAURI__
// (enabled by "withGlobalTauri" in tauri.conf.json), so no bundler is needed.

const { invoke, convertFileSrc } = window.__TAURI__.core;
const appWindow = window.__TAURI__.window.getCurrentWindow();
const dialogApi = window.__TAURI__.dialog;

const SOURCE_NAMES = {
  steam: "Steam", epic: "Epic", gog: "GOG", ubisoft: "Ubisoft", ea: "EA",
  xbox: "Xbox", psn: "PlayStation", amazon: "Amazon", battlenet: "Battle.net", rockstar: "Rockstar",
  riot: "Riot", itch: "itch.io", galaxy: "Galaxy", emulator: "Emulators", custom: "Custom",
};
const sourceName = (s) => SOURCE_NAMES[s] || s;

/** Suggested completion statuses; any other text works too. */
const STATUSES = ["Plan to play", "Playing", "On hold", "Beaten", "Completed", "Abandoned"];

function fmtPlaytime(minutes) {
  if (!minutes) return "Not played yet";
  if (minutes < 60) return `${minutes} min played`;
  const h = Math.floor(minutes / 60), m = minutes % 60;
  return `${h.toLocaleString()} h${m ? ` ${m} min` : ""} played`;
}

function fmtAgo(unix) {
  if (!unix) return "";
  const days = Math.floor((Date.now() / 1000 - unix) / 86400);
  if (days < 1) return "today";
  if (days < 2) return "yesterday";
  if (days < 31) return `${days} days ago`;
  return new Date(unix * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

const hasInfo = (i) => !!(i && (i.genres?.length || i.developers?.length || i.year || i.criticScore));

/** What the main button does for a game, or null when it can do nothing. */
function action(g) {
  if (g.launch.kind === "none") {
    return g.installed || g.source === "custom" ? null : { label: "Console game", hint: "Not playable on this PC" };
  }
  if (g.installed) return { label: "▶ Play", run: true };
  const uri = g.launch.uri || "";
  if (uri.startsWith("steam://")) return { label: "⤓ Install with Steam", run: true };
  if (uri.startsWith("goggalaxy://")) return { label: "⤓ Open in GOG Galaxy", run: true };
  return { label: "⤓ Install", run: true };
}

const state = {
  games: [],
  /** Your collections: { id, name, games }. */
  collections: [],
  /** Whether games started outside the hub are timed (a setting). */
  trackOutside: true,
  /** Ids of games running now, whose sessions the hub is timing. */
  playing: new Set(),
  warnings: [],
  filter: { kind: "all", value: null },
  search: "",
  sort: "installed",
  genre: "",
  // Multi-select: on while choosing games for a bulk change.
  selecting: false,
  selection: new Set(),
  /** Ids in the order the grid shows them, for Shift+click ranges. */
  visibleIds: [],
  /** The last card clicked while selecting: one end of a Shift+click range. */
  anchor: null,
};

/** The card element for each visible game, so selection updates in place. */
const cardEls = new Map();

const $ = (sel) => document.querySelector(sel);

/** Builds an element; text goes through textContent, never innerHTML. */
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") node.className = v;
    else if (k === "text") node.textContent = v;
    else if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else if (v !== undefined && v !== null && v !== false) node.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat(Infinity)) if (c) node.append(c);
  return node;
}

// ---------- Status bar ----------

function setStatus(text) {
  const track = $("#status");
  track.textContent = text;
  // Restart the scroll so a new message starts from the right edge.
  track.style.animation = "none";
  void track.offsetWidth;
  track.style.animation = "";
}

/** Games not hidden: what every view except "Hidden" works from. */
const shown = () => state.games.filter((g) => !g.hidden);

function summary() {
  const counts = {};
  const games = shown();
  for (const g of games) counts[g.source] = (counts[g.source] || 0) + 1;
  const parts = Object.entries(counts).sort((a, b) => b[1] - a[1]).map(([s, n]) => `${sourceName(s)} ${n}`);
  const installed = games.filter((g) => g.installed).length;
  let text = `★ ${games.length} games in your library, ${installed} installed` + (parts.length ? ` · ${parts.join(" · ")}` : "");
  if (state.warnings.length) text += ` · ⚠ ${state.warnings.join(" · ")}`;
  return text;
}

function tickClock() {
  $("#clock").textContent = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

// ---------- Covers ----------

function coverSrc(c) {
  return /^https?:\/\//i.test(c) ? c : convertFileSrc(c);
}

/** A cover box that tries each image in turn and falls back to the title. */
function coverBox(game) {
  const box = el("div", { class: "cover" });
  const candidates = [...game.covers];
  const showPlaceholder = () => box.replaceChildren(el("div", { class: "placeholder", text: game.title }));
  const tryNext = () => {
    const next = candidates.shift();
    if (!next) return showPlaceholder();
    const img = el("img", { alt: "", loading: "lazy", draggable: "false" });
    img.addEventListener("error", tryNext, { once: true });
    img.src = coverSrc(next);
    box.replaceChildren(img);
  };
  tryNext();
  return box;
}

/** A game's banner, trying each candidate; removes itself if none loads. */
function bannerBox(game) {
  if (!game.banners?.length) return null;
  const box = el("div", { class: "details-banner" });
  const candidates = [...game.banners];
  const tryNext = () => {
    const next = candidates.shift();
    if (!next) return box.remove();
    const img = el("img", { alt: "", draggable: "false" });
    img.addEventListener("error", tryNext, { once: true });
    img.src = coverSrc(next);
    box.replaceChildren(img);
  };
  tryNext();
  return box;
}

// ---------- Sidebar ----------

function renderFilters() {
  const nav = $("#filters");
  const visible = shown();
  const count = (pred) => visible.filter(pred).length;
  const hiddenCount = state.games.length - visible.length;
  const item = (label, kind, value, n) => {
    const selected = state.filter.kind === kind && state.filter.value === value;
    return el("button", {
      class: "filter" + (selected ? " selected" : ""),
      "aria-pressed": selected ? "true" : "false",
      onclick: () => { state.filter = { kind, value }; render(); },
    }, el("span", { text: label }), el("span", { class: "count", text: String(n) }));
  };

  const sources = [...new Set(visible.map((g) => g.source))].sort((a, b) => sourceName(a).localeCompare(sourceName(b)));
  const platforms = [...new Set(visible.map((g) => g.platform))].sort((a, b) => a.localeCompare(b));
  const statuses = [...new Set(visible.map((g) => g.status).filter(Boolean))]
    .sort((a, b) => (STATUSES.indexOf(a) + 1 || 99) - (STATUSES.indexOf(b) + 1 || 99) || a.localeCompare(b));

  nav.replaceChildren(...[
    item("All games", "all", null, visible.length),
    item("Installed", "installed", null, count((g) => g.installed)),
    item("★ Favourites", "fav", null, count((g) => g.favorite)),
    item("📊 Stats", "stats", null, ""),
    hiddenCount > 0 && item("Hidden", "hidden", null, hiddenCount),
    el("p", { class: "subtitle", text: "Collections" }),
    sortedCollections().map((c) => item(c.name, "collection", c.id, count((g) => g.collections?.includes(c.id)))),
    el("button", {
      class: "filter new-collection", text: "+ New collection",
      onclick: () => newCollection([], (id) => { state.filter = { kind: "collection", value: id }; render(); }),
    }),
    statuses.length ? el("p", { class: "subtitle", text: "Status" }) : null,
    statuses.map((s) => item(s, "status", s, count((g) => g.status === s))),
    sources.length ? el("p", { class: "subtitle", text: "Launchers" }) : null,
    sources.map((s) => item(sourceName(s), "source", s, count((g) => g.source === s))),
    platforms.length ? el("p", { class: "subtitle", text: "Platforms" }) : null,
    platforms.map((p) => item(p, "platform", p, count((g) => g.platform === p))),
  ].flat().filter(Boolean));
}

// ---------- Grid ----------

/** Games in the current sidebar filter and search, before the genre filter
 * (the genre list offers what is in this view). */
function filteredGames({ genre = true } = {}) {
  const { kind, value } = state.filter;
  const q = state.search.trim().toLowerCase();
  return state.games.filter((g) => {
    if (genre && state.genre && !(g.info?.genres || []).includes(state.genre)) return false;
    if (g.hidden !== (kind === "hidden")) return false;
    if (kind === "fav" && !g.favorite) return false;
    if (kind === "installed" && !g.installed) return false;
    if (kind === "source" && g.source !== value) return false;
    if (kind === "platform" && g.platform !== value) return false;
    if (kind === "status" && g.status !== value) return false;
    if (kind === "collection" && !g.collections?.includes(value)) return false;
    return !q || g.title.toLowerCase().includes(q) || g.platform.toLowerCase().includes(q)
      || (g.info?.developers || []).some((d) => d.toLowerCase().includes(q));
  });
}

function visibleGames() {
  const list = filteredGames();
  const byTitle = (a, b) => a.title.localeCompare(b.title, undefined, { sensitivity: "base" });
  const text = state.sort === "source" ? (g) => sourceName(g.source)
    : state.sort === "platform" ? (g) => g.platform
    : state.sort === "installed" ? (g) => (g.installed ? "0" : "1")
    : null;
  // Number sorts put the biggest first and games without a value last.
  const num = state.sort === "recent" ? (g) => g.lastPlayed
    : state.sort === "playtime" ? (g) => g.playtimeMinutes || null
    : state.sort === "year" ? (g) => g.info?.year
    : state.sort === "score" ? (g) => g.info?.criticScore
    : state.sort === "achievements" ? (g) => (g.achievements?.total ? g.achievements.unlocked / g.achievements.total : null)
    : null;
  list.sort((a, b) => {
    if (num) {
      const x = num(a) ?? -Infinity, y = num(b) ?? -Infinity;
      if (x !== y) return y - x;
    } else if (text) {
      const c = text(a).localeCompare(text(b));
      if (c) return c;
    }
    return byTitle(a, b);
  });
  return list;
}

function renderGenres() {
  const counts = new Map();
  for (const g of filteredGames({ genre: false })) for (const genre of g.info?.genres || []) counts.set(genre, (counts.get(genre) || 0) + 1);
  if (state.genre && !counts.has(state.genre)) counts.set(state.genre, 0);
  const select = $("#genre");
  select.replaceChildren(
    el("option", { value: "", text: "All genres" }),
    ...[...counts].sort((a, b) => a[0].localeCompare(b[0])).map(([genre, n]) => el("option", { value: genre, text: `${genre} (${n})` })),
  );
  select.value = state.genre;
}

/** Recently played games, at the top of the main views. */
function renderRecent() {
  const box = $("#recent");
  const show = ["all", "installed"].includes(state.filter.kind) && !state.search.trim() && !state.genre && !state.selecting;
  const recent = show
    ? shown().filter((g) => g.lastPlayed).sort((a, b) => b.lastPlayed - a.lastPlayed).slice(0, 10)
    : [];
  box.hidden = recent.length === 0;
  if (!recent.length) return;
  box.replaceChildren(
    el("p", { class: "subtitle", text: "Continue playing" }),
    el("div", { class: "recent-row" }, recent.map((g) => {
      const card = makeCard(g);
      card.append(el("div", { class: "card-sub", text: fmtAgo(g.lastPlayed) }));
      return card;
    })),
  );
}

function renderGrid() {
  const games = visibleGames();
  const grid = $("#grid");
  state.visibleIds = games.map((g) => g.id);
  // Only games still on screen stay selected, so a bulk change never touches
  // games the current filter or search has hidden from view.
  const onScreen = new Set(state.visibleIds);
  for (const id of state.selection) if (!onScreen.has(id)) state.selection.delete(id);
  cardEls.clear();

  grid.replaceChildren(...games.map((g) => {
    const card = makeCard(g);
    cardEls.set(g.id, card);
    return card;
  }));
  renderGenres();
  renderRecent();
  finishGrid(games);
}

function makeCard(g) {
    const card = el("div", {
      class: "card" + (g.installed ? "" : " not-installed") + (state.selection.has(g.id) ? " selected" : ""),
      role: "listitem", tabindex: "0", "data-id": g.id,
      title: g.installed ? `${g.title} (double-click to play)` : `${g.title} (not installed)`,
      onclick: (e) => cardClick(e, g.id),
      // Double-click only ever plays; it never starts an install.
      ondblclick: () => { if (g.installed && !state.selecting) play(g.id); },
      onkeydown: (e) => {
        if (e.key === "Enter" && !state.selecting) openDetails(g.id);
        if ((e.key === " " || e.key === "Enter") && state.selecting) { e.preventDefault(); cardClick(e, g.id); }
      },
    });
    const cover = coverBox(g);
    cover.append(el("span", { class: `badge src-${g.source}`, text: sourceName(g.source).toUpperCase() }));
    if (g.platform !== "PC") cover.append(el("span", { class: "badge", style: "top:auto;bottom:6px", text: g.platform }));
    if (g.favorite) cover.append(el("span", { class: "fav", text: "★", "aria-label": "Favourite" }));
    if (state.playing.has(g.id)) cover.append(el("span", { class: "playing-badge", text: "▶ PLAYING" }));
    card.append(cover, el("div", { class: "card-title", text: g.title }));
    return card;
}

function finishGrid(games) {
  const empty = $("#empty");
  empty.hidden = games.length > 0;
  if (!games.length) {
    empty.textContent = state.filter.kind === "hidden"
      ? "Nothing hidden. Hide a game from its details to tidy your library."
      : state.filter.kind === "collection" && !state.search.trim() && !state.genre
      ? "This collection is empty. Add games from a game's page, or pick several with Select and use Add to."
      : state.games.length
      ? "No games match. Try another filter or search."
      : "No games found yet. Install some games and press Rescan, link your accounts under Settings, or add your own with + Add a game (console games welcome).";
  }

  const label = state.filter.kind === "all" ? "Library"
    : state.filter.kind === "installed" ? "Installed"
    : state.filter.kind === "hidden" ? "Hidden"
    : state.filter.kind === "fav" ? "Favourites"
    : state.filter.kind === "source" ? sourceName(state.filter.value)
    : state.filter.kind === "collection" ? collectionName(state.filter.value)
    : state.filter.value;
  $("#library-title").textContent = `${label} (${games.length})`;
  renderCollectionBar();
  renderSelectionBar();
}

// ---------- Random pick ----------

function pickRandom() {
  const pool = visibleGames();
  // Prefer something you can start right now, if this view has any.
  const playable = pool.filter((g) => g.installed && g.launch.kind !== "none");
  const from = playable.length ? playable : pool;
  if (!from.length) return setStatus("Nothing to pick from in this view.");
  const g = from[Math.floor(Math.random() * from.length)];
  setStatus(`🎲 How about ${g.title}?`);
  openDetails(g.id);
}

// ---------- Multi-select ----------

function cardClick(e, id) {
  if (!state.selecting && (e.ctrlKey || e.metaKey)) setSelecting(true);
  if (!state.selecting) return openDetails(id);

  if (e.shiftKey && state.anchor && state.visibleIds.includes(state.anchor)) {
    const a = state.visibleIds.indexOf(state.anchor);
    const b = state.visibleIds.indexOf(id);
    for (const rid of state.visibleIds.slice(Math.min(a, b), Math.max(a, b) + 1)) state.selection.add(rid);
  } else if (state.selection.has(id)) {
    state.selection.delete(id);
  } else {
    state.selection.add(id);
  }
  state.anchor = id;
  paintSelection();
}

/** Updates the cards' ticks without rebuilding the grid (and reloading covers). */
function paintSelection() {
  for (const [id, card] of cardEls) card.classList.toggle("selected", state.selection.has(id));
  renderSelectionBar();
}

function setSelecting(on) {
  state.selecting = on;
  if (!on) { state.selection.clear(); state.anchor = null; }
  document.body.classList.toggle("selecting", on);
  $("#btn-select").textContent = on ? "Done" : "Select";
  $("#btn-select").classList.toggle("primary", on);
  paintSelection();
}

function selectAllVisible() {
  for (const id of state.visibleIds) state.selection.add(id);
  paintSelection();
}

function renderSelectionBar() {
  const bar = $("#selbar");
  bar.hidden = !state.selecting;
  if (!state.selecting) return;
  const n = state.selection.size;
  $("#sel-count").textContent = n ? `${n} selected` : "Click covers to select (Shift for a range)";
  const inHidden = state.filter.kind === "hidden";
  $("#sel-hide").textContent = inHidden ? "Unhide" : "Hide";
  bar.querySelectorAll("[data-needs-selection]").forEach((b) => { b.disabled = n === 0; });
  $("#sel-platform-apply").disabled = n === 0 || !$("#sel-platform").value.trim();
  renderCollectionPicker();
  $("#sel-coll-remove").disabled = n === 0 || !$("#sel-coll").value;
}

async function bulk(change, message) {
  const ids = [...state.selection];
  if (!ids.length) return;
  try {
    await update("bulk_update", { ids, change });
    setStatus(message(ids.length));
  } catch (err) {
    setStatus(`⚠ ${err}`);
    alert(err);
  }
}

const plural = (n) => `${n} game${n === 1 ? "" : "s"}`;

function render() {
  renderFilters();
  // Stats replaces the grid; the toolbar, rows and covers wait underneath.
  const stats = state.filter.kind === "stats";
  document.body.classList.toggle("show-stats", stats);
  $("#stats").hidden = !stats;
  if (stats) {
    if (state.selecting) setSelecting(false);
    $("#library-title").textContent = "Stats";
    renderStats();
  } else {
    renderGrid();
  }
  // The fullscreen controller view (big.js) follows the same library.
  if (typeof refreshBig === "function") refreshBig();
}

// ---------- Actions ----------

/** Sets the game list, redrawing only if it changed (a rescan usually finds
 * the same games, and redrawing would reset hover states and reload covers). */
function setGames(games) {
  const sig = JSON.stringify(games);
  if (sig === state.sig) return;
  state.sig = sig;
  state.games = games;
  render();
}

async function scan() {
  $("#btn-rescan").disabled = true;
  // With a library already on screen, scanning is quiet: no "Scanning" message
  // pushing the counts off the taskbar, just the result.
  if (!state.games.length) setStatus("Scanning your launchers...");
  try {
    const result = await invoke("scan_library");
    state.warnings = result.warnings;
    achievementCache.clear();
    setGames(result.games);
    setStatus(summary());
  } catch (err) {
    setStatus(`⚠ Scan failed: ${err}`);
  } finally {
    $("#btn-rescan").disabled = false;
  }
}

/** Runs a command that returns the updated game list. */
async function update(command, args) {
  setGames(await invoke(command, args));
}

async function play(id) {
  const game = state.games.find((g) => g.id === id);
  try {
    await invoke("launch_game", { id });
    setStatus(game?.installed === false
      ? `⤓ Opening ${game.title} in its launcher to install...`
      : `▶ Launching ${game?.title ?? "game"}...`);
  } catch (err) {
    setStatus(`⚠ ${err}`);
    alert(err);
  }
}

// ---------- Collections ----------

const byName = (a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
const sortedCollections = () => [...state.collections].sort(byName);
const collectionName = (id) => state.collections.find((c) => c.id === id)?.name ?? "Collection";

/**
 * Runs a collection command, then reloads collections and games. Commands
 * that return the game list hand it back; the rest are followed by a fetch.
 */
async function changeCollections(command, args) {
  const result = await invoke(command, args);
  state.collections = await invoke("list_collections");
  // A collection deleted while open: back to the whole library.
  if (state.filter.kind === "collection" && !state.collections.some((c) => c.id === state.filter.value)) {
    state.filter = { kind: "all", value: null };
  }
  state.sig = null; // a rename changes no game, but the sidebar must redraw
  setGames(Array.isArray(result) ? result : await invoke("current_library"));
  return result;
}

/** The small "name it" dialog. `submit(name)` may throw to show an error. */
function askName({ heading, button, value = "" }, submit) {
  const dlg = $("#name-dialog");
  $("#name-heading").textContent = heading;
  $("#name-ok").textContent = button;
  $("#name-input").value = value;
  $("#name-error").hidden = true;
  $("#name-form").onsubmit = async (e) => {
    e.preventDefault();
    const name = $("#name-input").value.trim();
    if (!name) return;
    try {
      await submit(name);
      dlg.close();
    } catch (err) {
      $("#name-error").textContent = String(err);
      $("#name-error").hidden = false;
    }
  };
  dlg.showModal();
  $("#name-input").select();
}

/** Asks for a name and makes a collection holding `ids`; `then(id)` after. */
function newCollection(ids, then) {
  askName({ heading: "New collection", button: "Create" }, async (name) => {
    const id = await changeCollections("create_collection", { name, ids });
    setStatus(ids.length ? `Made ${name} with ${plural(ids.length)}.` : `Made ${name}. Add games from their pages, or with Select.`);
    then?.(id);
  });
}

async function toggleInCollection(g, c) {
  const add = !g.collections?.includes(c.id);
  try {
    await changeCollections("set_in_collection", { id: c.id, ids: [g.id], add });
    setStatus(add ? `Added ${g.title} to ${c.name}.` : `Took ${g.title} out of ${c.name}.`);
  } catch (err) {
    alert(err);
  }
}

/** Rename and delete, above the grid while a collection is open. */
function renderCollectionBar() {
  const open = state.filter.kind === "collection" && state.collections.find((c) => c.id === state.filter.value);
  $("#collbar").hidden = !open;
  if (!open) return;
  $("#collbar-hint").textContent = "Your collection. Sorting and search work here as anywhere.";
}

function renameOpenCollection() {
  const c = state.collections.find((x) => x.id === state.filter.value);
  if (!c) return;
  askName({ heading: `Rename ${c.name}`, button: "Rename", value: c.name }, async (name) => {
    await changeCollections("rename_collection", { id: c.id, name });
    setStatus(`Renamed ${c.name} to ${name}.`);
  });
}

async function deleteOpenCollection() {
  const c = state.collections.find((x) => x.id === state.filter.value);
  if (!c || !confirm(`Delete the collection "${c.name}"? Its games stay in your library.`)) return;
  await changeCollections("delete_collection", { id: c.id }).catch((e) => alert(e));
  setStatus(`Deleted the collection ${c.name}.`);
}

/** The collection chosen in the selection bar; "" is "New collection...". */
let pickedCollection = null;

/** The selection bar's collection list, keeping your choice. */
function renderCollectionPicker() {
  const pick = $("#sel-coll");
  const exists = (id) => state.collections.some((c) => c.id === id);
  const open = state.filter.kind === "collection" ? state.filter.value : null;
  const choice = pickedCollection === "" ? ""
    : exists(pickedCollection) ? pickedCollection
    : exists(open) ? open
    : sortedCollections()[0]?.id ?? "";
  pick.replaceChildren(
    ...sortedCollections().map((c) => el("option", { value: c.id, text: c.name })),
    el("option", { value: "", text: "New collection..." }),
  );
  pick.value = choice;
}

async function addSelectionToCollection(add) {
  const ids = [...state.selection];
  const id = $("#sel-coll").value;
  if (!ids.length) return;
  if (!id) {
    if (add) newCollection(ids, (made) => { pickedCollection = made; renderSelectionBar(); });
    return;
  }
  try {
    await changeCollections("set_in_collection", { id, ids, add });
    setStatus(add ? `Added ${plural(ids.length)} to ${collectionName(id)}.` : `Took ${plural(ids.length)} out of ${collectionName(id)}.`);
  } catch (err) {
    alert(err);
  }
}

// ---------- Updates ----------

/** What check_update last found: { version, current, notes, date } or null. */
let pendingUpdate = null;
let appVersion = "";

/**
 * Asks GitHub for a newer version. Quiet checks (at startup) only speak up
 * when there is one; a check you asked for always answers.
 */
async function checkForUpdates({ quiet = false } = {}) {
  if (!quiet) setStatus("Checking for updates...");
  try {
    pendingUpdate = await invoke("check_update");
  } catch (err) {
    if (!quiet) setStatus(`⚠ ${err}`);
    return;
  }
  const button = $("#btn-update");
  button.hidden = !pendingUpdate;
  if (pendingUpdate) {
    button.textContent = `⬆ Update to v${pendingUpdate.version}`;
    if (quiet) setStatus(`${summary()} · ⬆ Version ${pendingUpdate.version} is out: Update is at the top of the sidebar's buttons.`);
    else openUpdate();
  } else if (!quiet) {
    setStatus(`You have the latest version, v${appVersion}.`);
  }
}

function openUpdate() {
  const u = pendingUpdate;
  if (!u) return;
  $("#update-heading").textContent = `Update to v${u.version}`;
  const when = u.date ? `, released ${fmtAgo(u.date)}` : "";
  const playing = state.playing.size ? " A game session is being timed: updating now stops that timer, so it's best to finish playing first." : "";
  $("#update-summary").textContent = `You have v${u.current}. Version ${u.version} is out${when}. The hub closes, installs it, and opens again.${playing}`;
  $("#update-notes").textContent = u.notes || "";
  $("#update-notes").hidden = !u.notes;
  $("#update-progress").hidden = true;
  $("#update-error").hidden = true;
  setUpdateBusy(false);
  $("#update-dialog").showModal();
}

function setUpdateBusy(busy) {
  $("#update-install").disabled = busy;
  $("#update-later").disabled = busy;
  $("#update-install").textContent = busy ? "Downloading..." : "Install and restart";
}

async function installUpdate() {
  setUpdateBusy(true);
  const bar = $("#update-progress");
  bar.hidden = false;
  bar.removeAttribute("value"); // indeterminate until the size is known
  $("#update-error").hidden = true;
  try {
    await invoke("install_update"); // on success the hub closes and reopens
  } catch (err) {
    $("#update-error").textContent = String(err);
    $("#update-error").hidden = false;
    bar.hidden = true;
    setUpdateBusy(false);
    // The failed attempt used up the found update; look it up again to retry.
    invoke("check_update").then((u) => { pendingUpdate = u; }).catch(() => {});
  }
}

// ---------- Play sessions ----------

const titleOf = (id) => state.games.find((g) => g.id === id)?.title ?? "Game";

/** Redraws whatever shows a game's playing state or playtime. */
function refreshPlaying(id) {
  render();
  if (detailsShowing === id && $("#details-dialog").open) openDetails(id);
}

function listenForSessions() {
  const { listen } = window.__TAURI__.event;
  listen("session-started", ({ payload: id }) => {
    state.playing.add(id);
    setStatus(`▶ Playing ${titleOf(id)}. The hub is timing this session.`);
    refreshPlaying(id);
  });
  listen("session-ended", async ({ payload: { id, minutes } }) => {
    const wasPlaying = state.playing.delete(id);
    if (minutes > 0) {
      state.sig = null;
      setGames(await invoke("current_library"));
      setStatus(`⏱ Played ${titleOf(id)} for ${fmtPlaytime(minutes).replace(" played", "")}. Added to its playtime.`);
    } else if (wasPlaying) {
      setStatus(`${titleOf(id)} closed after less than a minute.`);
    }
    refreshPlaying(id);
  });
  // Sessions already running when the page loaded (a reload during play).
  invoke("playing_now").then((ids) => {
    if (!ids.length) return;
    ids.forEach((id) => state.playing.add(id));
    render();
  });
}

// ---------- Details dialog ----------

/** Fetched descriptions, by game id, for this session. */
const detailsCache = new Map();
let detailsShowing = null;

async function loadDescription(g, target) {
  let d = detailsCache.get(g.id);
  if (!d) {
    try {
      d = await invoke("game_details", { id: g.id });
      detailsCache.set(g.id, d);
    } catch (err) {
      if (detailsShowing === g.id) target.textContent = `Couldn't load the description: ${err}`;
      return;
    }
    // A Steam game's genres and year arrive with its first details fetch.
    if (!hasInfo(g.info) && hasInfo(d.info)) {
      setGames(await invoke("current_library"));
      if (detailsShowing === g.id) openDetails(g.id);
      return;
    }
  }
  if (detailsShowing !== g.id) return;
  target.textContent = d.description || "No description available.";
  target.classList.toggle("muted", !d.description);
}

// ---------- Achievements ----------

/** Fetched achievement lists, by game id, for this session. */
const achievementCache = new Map();

const achPct = (p) => (p.total ? Math.floor((p.unlocked / p.total) * 100) : 0);
const fmtDate = (unix) => new Date(unix * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
const fmtRarity = (r) => r < 0.1 ? "Under 0.1% of players" : `${r < 10 ? r.toFixed(1) : Math.round(r)}% of players`;

function meter(p) {
  return el("span", { class: "ach-meter", role: "presentation" },
    el("span", { class: "ach-meter-fill", style: `width: ${achPct(p)}%` }));
}

function achievementRow(a) {
  const secret = a.hidden && !a.unlocked;
  const icon = a.unlocked ? a.icon : a.iconLocked || a.icon;
  const when = a.unlocked && a.unlockTime ? `Unlocked ${fmtDate(a.unlockTime)}` : a.unlocked ? "Unlocked" : "";
  return el("li", { class: a.unlocked ? "ach unlocked" : "ach locked" },
    icon
      ? el("img", { class: "ach-icon", src: icon, alt: "", loading: "lazy", onerror: (e) => e.target.replaceWith(el("span", { class: "ach-icon" })) })
      : el("span", { class: "ach-icon" }),
    el("div", { class: "ach-text" },
      el("div", { class: "ach-name", text: a.name }),
      el("div", { class: "ach-desc", text: secret ? "Hidden achievement" : a.description || "" }),
    ),
    el("div", { class: "ach-side" },
      when && el("div", { text: when }),
      a.rarity != null && el("div", { class: a.rarity < 10 ? "rare" : "", text: fmtRarity(a.rarity) }),
    ),
  );
}

async function loadAchievements(g, target) {
  let list = achievementCache.get(g.id);
  if (!list) {
    try {
      list = await invoke("game_achievements", { id: g.id });
      achievementCache.set(g.id, list);
    } catch (err) {
      target.replaceChildren(el("p", { class: "muted", text: `Couldn't load the achievements: ${err}` }));
      return;
    }
  }
  if (!list.length) {
    target.replaceChildren(el("p", { class: "muted", text: "No achievement details found." }));
    return;
  }
  target.replaceChildren(el("ol", { class: "ach-list" }, list.map(achievementRow)));
}

/** The details dialog's 🏆 section: progress now, the list when opened. */
function achievementsBox(g) {
  const p = g.achievements;
  const list = el("div", {}, el("p", { class: "muted", text: "Loading the achievements..." }));
  let loaded = false;
  return el("details", {
    class: "achievements",
    ontoggle: (e) => { if (e.target.open && !loaded) { loaded = true; loadAchievements(g, list); } },
  },
    el("summary", {},
      el("span", { class: "ach-title", text: "🏆 Achievements" }),
      meter(p),
      el("span", { class: "ach-count", text: `${p.unlocked} / ${p.total} · ${achPct(p)}%` }),
    ),
    list,
  );
}

async function setStatusOf(id, status) {
  await update("bulk_update", { ids: [id], change: { status } }).catch((e) => alert(e));
}

function openDetails(id) {
  const g = state.games.find((x) => x.id === id);
  if (!g) return;
  detailsShowing = id;
  const dlg = $("#details-dialog");
  $("#details-heading").textContent = g.title;
  const act = action(g) ?? { label: "No launch target" };
  const hasFolder = g.installed && (!!g.installDir || g.launch.kind === "program");

  const close = () => dlg.close();
  const buttons = el("div", { class: "buttons" },
    el("button", {
      class: "button primary", text: act.label, title: act.hint, disabled: !act.run,
      onclick: () => { close(); play(g.id); },
    }),
    el("button", {
      class: "button", text: g.favorite ? "★ Unfavourite" : "☆ Favourite",
      onclick: async () => { await update("toggle_favorite", { id: g.id }); openDetails(g.id); },
    }),
    hasFolder && el("button", {
      class: "button", text: "Open folder",
      onclick: () => invoke("open_install_dir", { id: g.id }).catch((e) => alert(e)),
    }),
    el("span", { class: "spacer" }),
    el("button", { class: "button", text: "Art...", title: "Choose a cover or banner", onclick: () => openArt(g.id) }),
    el("button", { class: "button", text: "Edit", onclick: () => { close(); openEditor(g); } }),
    g.customized && g.source !== "custom" && el("button", {
      class: "button", text: "Reset", title: "Undo your edits and use the launcher's details again",
      onclick: async () => { await update("reset_override", { id: g.id }).catch((e) => alert(e)); openDetails(g.id); },
    }),
    el("button", {
      class: "button", text: g.hidden ? "Unhide" : "Hide",
      title: g.hidden ? "Show this game in your library again" : "Keep this game out of your library views",
      onclick: async () => {
        close();
        await update("set_hidden", { id: g.id, hidden: !g.hidden }).catch((e) => alert(e));
        setStatus(g.hidden ? `Unhid ${g.title}.` : `Hid ${g.title}. Find it again under Hidden.`);
      },
    }),
    g.source === "custom" && el("button", {
      class: "button", text: "Delete",
      onclick: async () => {
        if (!confirm(`Delete "${g.title}" from your library?`)) return;
        close();
        await update("delete_custom_game", { id: g.id }).catch((e) => alert(e));
        setStatus(`Deleted ${g.title}.`);
      },
    }),
    el("button", { class: "button", text: "Close", onclick: close }),
  );

  const info = g.info || {};
  const facts = [
    info.year && ["Released", String(info.year)],
    info.developers?.length && ["Developer", info.developers.join(", ")],
    info.publishers?.length && ["Publisher", info.publishers.join(", ")],
    info.criticScore && ["Critics", `${info.criticScore} / 100`],
  ].filter(Boolean);

  const statusInput = el("input", {
    type: "text", list: "statuses", value: g.status, placeholder: "Set a status...", "aria-label": "Completion status",
    onchange: async (e) => {
      await setStatusOf(g.id, e.target.value.trim());
      setStatus(e.target.value.trim() ? `${g.title}: ${e.target.value.trim()}.` : `Cleared the status of ${g.title}.`);
    },
  });
  const description = el("p", { class: "description muted", text: "Loading the description..." });

  $("#details-body").replaceChildren(
    ...[bannerBox(g)].filter(Boolean),
    el("div", { class: "details" },
      el("div", {}, coverBox(g),
        state.playing.has(g.id) && el("p", { class: "stat playing-now", text: "▶ Playing now" }),
        el("p", { class: "stat", text: `⏱ ${fmtPlaytime(g.playtimeMinutes)}` }),
        g.timedMinutes > 0 && g.source !== "custom" && g.source !== "emulator" && el("p", {
          class: "stat muted", title: "Sessions started from the hub. Ones your launcher has already counted aren't added twice.",
          text: `${fmtPlaytime(g.timedMinutes).replace(" played", "")} timed by the hub`,
        }),
        g.lastPlayed && el("p", { class: "stat", text: `Last played ${fmtAgo(g.lastPlayed)}` }),
        state.trackOutside && g.installed && g.source !== "emulator" && el("label", {
          class: "check track-toggle",
          title: "Time this game when it runs, even if it wasn't started from the hub. Untick it for tools that run all day.",
        },
          el("input", {
            type: "checkbox", checked: !g.untracked,
            onchange: async (e) => {
              await update("set_untracked", { id: g.id, untracked: !e.target.checked }).catch((err) => alert(err));
              setStatus(e.target.checked ? `${g.title} is timed whenever it runs.` : `${g.title} is timed only when started from the hub.`);
            },
          }),
          el("span", { text: "Time when started elsewhere" }),
        ),
      ),
      el("div", {},
        el("h2", { text: g.title }),
        el("p", { class: "meta", text: `${g.platform} · ${g.emulator ? `Plays in ${g.emulator}` : sourceName(g.source)}`
          + (g.emulator ? "" : ` · ${g.installed ? "Installed" : "Not installed"}`)
          + (g.customized ? " · Edited" : "") + (g.hidden ? " · Hidden" : "") }),
        g.alsoOn?.length && el("p", { class: "meta", text: `Also owned on ${g.alsoOn.map(sourceName).join(", ")}` }),
        el("div", { class: "status-row" }, el("label", { text: "Status" }), statusInput),
        el("div", { class: "coll-row" }, el("label", { text: "Collections" }), el("p", { class: "chips" },
          sortedCollections().map((c) => {
            const isIn = g.collections?.includes(c.id);
            return el("button", {
              class: "chip" + (isIn ? " in" : ""), text: (isIn ? "✓ " : "") + c.name,
              "aria-pressed": isIn ? "true" : "false",
              title: isIn ? `Take it out of ${c.name}` : `Add it to ${c.name}`,
              onclick: async () => { await toggleInCollection(g, c); openDetails(g.id); },
            });
          }),
          el("button", {
            class: "chip add", text: "+ New", title: "Make a collection with this game in it",
            onclick: () => newCollection([g.id], () => openDetails(g.id)),
          }),
        )),
        facts.length && el("dl", { class: "facts" }, facts.map(([k, v]) => [el("dt", { text: k }), el("dd", { text: v })])),
        info.genres?.length && el("p", { class: "chips" }, info.genres.map((genre) => el("button", {
          class: "chip", text: genre, title: `Show all ${genre} games`,
          onclick: () => { close(); state.genre = genre; render(); },
        }))),
        description,
        g.achievements?.total > 0 && achievementsBox(g),
        g.notes && el("p", { class: "notes", text: g.notes }),
        g.installDir && el("p", { class: "meta path", text: g.installDir }),
        buttons,
      ),
    ),
  );
  if (!dlg.open) dlg.showModal();
  loadDescription(g, description);
}

// ---------- Add / edit dialog ----------

let editingId = null;
/** "custom" edits a custom game fully; "override" edits a launcher's game. */
let editingMode = "custom";

function showKindFields() {
  const kind = editingMode === "override" ? "" : $("#f-kind").value;
  document.querySelectorAll("#edit-form [data-for]").forEach((n) => { n.hidden = n.dataset.for !== kind; });
  document.querySelectorAll("#edit-form [data-custom-only]").forEach((n) => { n.hidden = editingMode === "override"; });
  $("#override-hint").hidden = editingMode !== "override";
}

function openEditor(game = null) {
  editingId = game?.id ?? null;
  editingMode = game && game.source !== "custom" ? "override" : "custom";
  $("#edit-heading").textContent = game ? `Edit ${game.title}` : "Add a game";
  $("#override-hint").textContent = game
    ? `Changes are kept on top of what ${sourceName(game.source)} reports, so rescans won't undo them. Reset puts the original details back.`
    : "";
  $("#edit-error").hidden = true;
  const l = game?.launch ?? { kind: "none" };
  $("#f-title").value = game?.title ?? "";
  $("#f-platform").value = game?.platform ?? "";
  $("#f-kind").value = l.kind;
  $("#f-path").value = l.path ?? "";
  $("#f-args").value = l.args ?? "";
  $("#f-cwd").value = l.cwd ?? "";
  $("#f-uri").value = l.uri ?? "";
  $("#f-cover").value = game?.covers?.[0] ?? "";
  $("#f-notes").value = game?.notes ?? "";
  showKindFields();
  $("#edit-dialog").showModal();
  $("#f-title").focus();
}

async function saveEditor(e) {
  e.preventDefault();
  const err = $("#edit-error");
  if (editingMode === "override") {
    try {
      await update("save_override", {
        id: editingId,
        input: {
          title: $("#f-title").value,
          platform: $("#f-platform").value,
          cover: $("#f-cover").value,
          notes: $("#f-notes").value,
        },
      });
      $("#edit-dialog").close();
      setStatus(`Saved your changes to ${$("#f-title").value.trim()}.`);
    } catch (e2) {
      err.textContent = String(e2);
      err.hidden = false;
    }
    return;
  }
  const kind = $("#f-kind").value;
  const launch = kind === "program"
    ? { kind, path: $("#f-path").value.trim(), args: $("#f-args").value.trim(), cwd: $("#f-cwd").value.trim() }
    : kind === "uri" ? { kind, uri: $("#f-uri").value.trim() }
    : { kind: "none" };
  if ((kind === "program" && !launch.path) || (kind === "uri" && !launch.uri)) {
    err.textContent = kind === "program" ? "Pick the program to launch." : "Enter the link to open.";
    err.hidden = false;
    return;
  }
  try {
    await update("save_custom_game", {
      input: {
        id: editingId,
        title: $("#f-title").value,
        platform: $("#f-platform").value,
        launch,
        cover: $("#f-cover").value,
        notes: $("#f-notes").value,
      },
    });
    $("#edit-dialog").close();
    setStatus(`Saved ${$("#f-title").value.trim()}. ${summary()}`);
  } catch (e2) {
    err.textContent = String(e2);
    err.hidden = false;
  }
}

async function pickFile(input, filters) {
  const path = await dialogApi.open({ multiple: false, directory: false, filters });
  if (typeof path === "string") input.value = path;
}

// ---------- Art picker ----------

/** The art dialog's state: which game, cover or banner, and what's loaded. */
const art = { id: null, kind: "cover", games: [], gameId: null, images: new Map(), token: 0, hasKey: false };

const artGame = () => state.games.find((g) => g.id === art.id);

async function openArt(id) {
  art.id = id;
  art.games = [];
  art.gameId = null;
  art.images.clear();
  const g = artGame();
  $("#art-heading").textContent = `Art for ${g.title}`;
  $("#art-term").value = g.title;
  $("#art-error").hidden = true;
  $("#art-games").replaceChildren();
  art.hasKey = !!(await invoke("get_settings")).steamgriddbKey;
  $("#art-search").hidden = !art.hasKey;
  showArtKind(art.kind);
  $("#art-dialog").showModal();
  if (art.hasKey) searchArt(null);
  else showNoKey();
}

function showNoKey() {
  $("#art-grid").replaceChildren(el("p", { class: "muted" },
    "To browse community covers and banners, add a free SteamGridDB API key. ",
    el("button", { class: "button", text: "Add a key...", onclick: () => { $("#art-dialog").close(); openAccounts(); } }),
    " You can still use an image file of your own.",
  ));
}

function showArtKind(kind) {
  art.kind = kind;
  for (const k of ["cover", "banner"]) {
    const tab = $(`#art-tab-${k}`);
    tab.classList.toggle("primary", k === kind);
    tab.setAttribute("aria-selected", String(k === kind));
  }
  $("#art-grid").classList.toggle("banners", kind === "banner");
  showArtNow();
  if (art.gameId) loadArtImages();
}

/** The current cover or banner, as the library shows it. */
function showArtNow() {
  const g = artGame();
  const list = art.kind === "cover" ? g.covers : g.banners || [];
  const box = $("#art-now");
  if (!list.length) {
    box.replaceChildren(el("span", { class: "muted", text: art.kind === "cover" ? "No cover" : "No banner yet" }));
    return;
  }
  box.replaceChildren(art.kind === "cover" ? coverBox(g) : bannerBox(g) || el("span", { class: "muted", text: "No banner yet" }));
  box.querySelectorAll(".cover, .details-banner").forEach((n) => { n.className = ""; });
}

async function searchArt(term) {
  const token = ++art.token;
  $("#art-error").hidden = true;
  $("#art-grid").replaceChildren(el("p", { class: "muted", text: "Searching SteamGridDB..." }));
  try {
    const found = await invoke("art_search", { id: art.id, term });
    if (token !== art.token) return;
    art.games = found.games;
    renderArtGames();
    if (art.games.length) chooseArtGame(art.games[0].id);
    else $("#art-grid").replaceChildren(el("p", { class: "muted", text: `Nothing on SteamGridDB matches "${found.term}". Try another name.` }));
  } catch (err) {
    if (token === art.token) showArtError(err);
  }
}

function renderArtGames() {
  const year = (t) => (t ? ` (${new Date(t * 1000).getFullYear()})` : "");
  $("#art-games").replaceChildren(...art.games.slice(0, 8).map((x) => el("button", {
    class: "chip" + (x.id === art.gameId ? " in" : ""), text: x.name + year(x.releaseDate ?? x.release_date),
    onclick: () => chooseArtGame(x.id),
  })));
}

function chooseArtGame(gameId) {
  art.gameId = gameId;
  renderArtGames();
  loadArtImages();
}

async function loadArtImages() {
  const key = `${art.gameId}:${art.kind}`;
  const token = ++art.token;
  const grid = $("#art-grid");
  let images = art.images.get(key);
  if (!images) {
    grid.replaceChildren(el("p", { class: "muted", text: "Loading..." }));
    try {
      images = await invoke("art_images", { gameId: art.gameId, kind: art.kind });
    } catch (err) {
      if (token === art.token) showArtError(err);
      return;
    }
    art.images.set(key, images);
  }
  if (token !== art.token) return;
  $("#art-error").hidden = true;
  if (!images.length) {
    grid.replaceChildren(el("p", { class: "muted", text: `SteamGridDB has no ${art.kind === "cover" ? "portrait covers" : "banners"} for this game yet.` }));
    return;
  }
  const current = artGame()[art.kind === "cover" ? "covers" : "banners"]?.[0];
  grid.replaceChildren(...images.map((img) => el("button", {
    class: "art-pick" + (img.url === current ? " chosen" : ""), role: "listitem",
    title: `${img.width}×${img.height}${img.author ? ` by ${img.author.name}` : ""}`,
    onclick: () => useArt(img.url),
  }, el("img", { src: img.thumb, alt: "", loading: "lazy", draggable: "false" }))));
}

function showArtError(err) {
  $("#art-grid").replaceChildren();
  $("#art-error").textContent = String(err);
  $("#art-error").hidden = false;
}

/** Sets the cover or banner to a URL or file; `null` goes back to the launcher's. */
async function useArt(image) {
  try {
    await update("set_art", { id: art.id, kind: art.kind, image });
  } catch (err) {
    return showArtError(err);
  }
  const g = artGame();
  const what = art.kind === "cover" ? "cover" : "banner";
  setStatus(image ? `New ${what} for ${g.title}.` : `${g.title} has its launcher's ${what} again.`);
  showArtNow();
  $("#art-grid").querySelectorAll(".art-pick").forEach((b) => b.classList.remove("chosen"));
  if (image && /^https?:/.test(image)) {
    const images = art.images.get(`${art.gameId}:${art.kind}`) || [];
    const i = images.findIndex((x) => x.url === image);
    $("#art-grid").children[i]?.classList.add("chosen");
  }
  if (detailsShowing === art.id && $("#details-dialog").open) openDetails(art.id);
}

async function useArtFile() {
  const path = await dialogApi.open({ multiple: false, directory: false, filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"] }] });
  if (typeof path === "string") useArt(path);
}

// ---------- Accounts dialog ----------

async function openAccounts() {
  const s = await invoke("get_settings");
  $("#a-galaxy").checked = s.useGalaxy;
  $("#a-steam-key").value = s.steamApiKey;
  $("#a-steam-profile").value = s.steamProfile;
  $("#a-sgdb-key").value = s.steamgriddbKey;
  $("#a-track-outside").checked = s.trackOutside;
  $("#a-close-to-tray").checked = s.closeToTray;
  $("#a-autostart").checked = await invoke("get_autostart");
  $("#accounts-error").hidden = true;
  $("#accounts-dialog").showModal();
}

async function saveAccounts(e) {
  e.preventDefault();
  const settings = {
    useGalaxy: $("#a-galaxy").checked,
    steamApiKey: $("#a-steam-key").value.trim(),
    steamProfile: $("#a-steam-profile").value.trim(),
    steamgriddbKey: $("#a-sgdb-key").value.trim(),
    trackOutside: $("#a-track-outside").checked,
    closeToTray: $("#a-close-to-tray").checked,
  };
  const err = $("#accounts-error");
  if (!!settings.steamApiKey !== !!settings.steamProfile) {
    err.textContent = "Steam needs both the API key and your profile, or neither.";
    err.hidden = false;
    return;
  }
  try {
    await invoke("save_settings", { settings });
    const autostart = $("#a-autostart").checked;
    if (autostart !== await invoke("get_autostart")) await invoke("set_autostart", { on: autostart });
    state.trackOutside = settings.trackOutside;
    $("#accounts-dialog").close();
    await scan();
  } catch (e2) {
    err.textContent = String(e2);
    err.hidden = false;
  }
}

// ---------- Emulators dialog ----------

const emu = { presets: [], list: [], editing: null, folders: [], changed: false };

async function openEmulators() {
  if (!emu.presets.length) emu.presets = await invoke("emulator_presets");
  emu.list = await invoke("get_emulators");
  emu.changed = false;
  $("#e-preset").replaceChildren(
    el("option", { value: "", text: "Other (fill in below)" }),
    ...emu.presets.map((p, i) => el("option", { value: String(i), text: p.name })),
  );
  showEmuList();
  $("#emulators-dialog").showModal();
}

function showEmuList() {
  $("#emu-heading").textContent = "Emulators";
  $("#emu-error").hidden = true;
  $("#emu-form").hidden = true;
  $("#emu-list-view").hidden = false;
  const games = (e) => state.games.filter((g) => g.source === "emulator" && g.emulator === e.name).length;
  $("#emu-list").replaceChildren(...[
    emu.list.length ? null : el("p", { class: "muted", text: "No emulators yet." }),
    ...emu.list.map((e) => el("div", { class: "emu-row" },
      el("div", { class: "emu-text" },
        el("div", { class: "emu-name", text: e.name }),
        el("div", {
          class: "emu-meta" + (e.folders.length || e.gameFolders ? "" : " missing"),
          text: [
            e.platform || "Platform from file type",
            e.folders.length ? `${e.folders.length} folder${e.folders.length === 1 ? "" : "s"}` : (e.gameFolders === "ps3" ? "RPCS3's own games" : "No folders yet"),
            emu.changed ? null : plural(games(e)),
          ].filter(Boolean).join(" · "),
          title: e.folders.join("\n"),
        }),
      ),
      el("button", { class: "button", text: "Edit", onclick: () => editEmulator(e) }),
      el("button", {
        class: "button", text: "Remove",
        onclick: async () => {
          if (!confirm(`Remove ${e.name}? Its games leave the library; the files stay where they are.`)) return;
          emu.list = await invoke("delete_emulator", { id: e.id });
          emu.changed = true;
          showEmuList();
        },
      }),
    )),
  ].filter(Boolean));
}

function fillFromPreset(p) {
  $("#e-name").value = p.name.replace(/ \((Wii|GameCube)\)$/, "");
  $("#e-platform").value = p.platform;
  $("#e-args").value = p.args;
  $("#e-exts").value = p.extensions.join(", ");
  $("#e-folder-games").value = p.gameFolders;
}

function editEmulator(e = null) {
  emu.editing = e;
  emu.folders = [...(e?.folders ?? [])];
  $("#emu-heading").textContent = e ? `Edit ${e.name}` : "Add an emulator";
  $("#emu-error").hidden = true;
  $("#emu-list-view").hidden = true;
  $("#emu-form").hidden = false;
  $("#e-preset").value = "";
  $("#e-exe").value = e?.exe ?? "";
  $("#e-name").value = e?.name ?? "";
  $("#e-platform").value = e?.platform ?? "";
  $("#e-args").value = e?.args ?? "";
  $("#e-exts").value = (e?.extensions ?? []).join(", ");
  $("#e-folder-games").value = e?.gameFolders ?? "";
  renderEmuFolders();
  (e ? $("#e-name") : $("#e-preset")).focus();
}

function renderEmuFolders() {
  $("#e-folders").replaceChildren(...emu.folders.map((f, i) => el("div", { class: "folder-row" },
    el("span", { text: f, title: f }),
    el("button", { type: "button", class: "button", text: "Remove", onclick: () => { emu.folders.splice(i, 1); renderEmuFolders(); } }),
  )));
}

/** The known emulators whose program has this file name. */
function presetsForExe(path) {
  const file = path.split(/[\\/]/).pop().toLowerCase();
  return emu.presets.map((p, i) => [p, i]).filter(([p]) => file.startsWith(p.exe));
}

async function pickEmuExe() {
  const path = await dialogApi.open({ multiple: false, directory: false, filters: [{ name: "Programs", extensions: ["exe", "bat", "cmd"] }] });
  if (typeof path !== "string") return;
  $("#e-exe").value = path;
  // Fill in the details for a known emulator, unless the chosen one already fits.
  const matches = presetsForExe(path);
  const current = emu.presets[Number($("#e-preset").value)];
  const fits = $("#e-preset").value !== "" && matches.some(([p]) => p === current);
  if (matches.length && !fits && !emu.editing) {
    $("#e-preset").value = String(matches[0][1]);
    fillFromPreset(matches[0][0]);
  }
}

async function addEmuFolder() {
  const dir = await dialogApi.open({ multiple: false, directory: true });
  if (typeof dir === "string" && !emu.folders.includes(dir)) {
    emu.folders.push(dir);
    renderEmuFolders();
  }
}

async function saveEmulator(e) {
  e.preventDefault();
  const emulator = {
    id: emu.editing?.id ?? "",
    name: $("#e-name").value,
    exe: $("#e-exe").value,
    args: $("#e-args").value,
    platform: $("#e-platform").value,
    extensions: $("#e-exts").value.split(/[\s,;]+/).filter(Boolean),
    folders: emu.folders,
    gameFolders: $("#e-folder-games").value,
  };
  try {
    emu.list = await invoke("save_emulator", { emulator });
    emu.changed = true;
    showEmuList();
  } catch (e2) {
    $("#emu-error").textContent = String(e2);
    $("#emu-error").hidden = false;
  }
}

/** Closing after a change rescans, so the games show up at once. */
async function closeEmulators() {
  $("#emulators-dialog").close();
  if (emu.changed) await scan();
}

// ---------- Wiring ----------

function init() {
  $("#win-min").addEventListener("click", () => appWindow.minimize());
  $("#win-max").addEventListener("click", () => appWindow.toggleMaximize());
  $("#win-close").addEventListener("click", () => appWindow.close());

  $("#btn-rescan").addEventListener("click", scan);
  $("#btn-add").addEventListener("click", () => openEditor());
  $("#btn-accounts").addEventListener("click", openAccounts);
  $("#accounts-form").addEventListener("submit", saveAccounts);
  $("#accounts-cancel").addEventListener("click", () => $("#accounts-dialog").close());
  $("#steam-key-page").addEventListener("click", () => invoke("open_steam_key_page"));
  $("#sgdb-key-page").addEventListener("click", () => invoke("open_sgdb_key_page"));
  $("#art-tab-cover").addEventListener("click", () => showArtKind("cover"));
  $("#art-tab-banner").addEventListener("click", () => showArtKind("banner"));
  $("#art-file").addEventListener("click", useArtFile);
  $("#art-reset").addEventListener("click", () => useArt(null));
  $("#art-close").addEventListener("click", () => $("#art-dialog").close());
  $("#art-search").addEventListener("submit", (e) => {
    e.preventDefault();
    if (art.hasKey) searchArt($("#art-term").value.trim());
  });
  $("#btn-emulators").addEventListener("click", openEmulators);
  $("#emu-add").addEventListener("click", () => editEmulator());
  $("#emu-close").addEventListener("click", closeEmulators);
  $("#emulators-dialog").addEventListener("cancel", (e) => { e.preventDefault(); closeEmulators(); });
  $("#emu-cancel").addEventListener("click", showEmuList);
  $("#emu-form").addEventListener("submit", saveEmulator);
  $("#e-pick-exe").addEventListener("click", pickEmuExe);
  $("#e-add-folder").addEventListener("click", addEmuFolder);
  $("#e-preset").addEventListener("change", (e) => {
    const p = emu.presets[Number(e.target.value)];
    if (e.target.value !== "" && p) fillFromPreset(p);
  });
  $("#btn-start").addEventListener("click", () => {
    state.filter = { kind: "all", value: null };
    state.search = "";
    state.genre = "";
    $("#search").value = "";
    render();
  });

  $("#search").addEventListener("input", (e) => { state.search = e.target.value; renderGrid(); });
  $("#genre").addEventListener("change", (e) => { state.genre = e.target.value; renderGrid(); });
  $("#btn-random").addEventListener("click", pickRandom);
  $("#coll-rename").addEventListener("click", renameOpenCollection);
  $("#btn-version").addEventListener("click", () => checkForUpdates());
  $("#btn-update").addEventListener("click", openUpdate);
  $("#update-install").addEventListener("click", installUpdate);
  $("#update-later").addEventListener("click", () => $("#update-dialog").close());
  // No closing with Esc while the installer is on its way.
  $("#update-dialog").addEventListener("cancel", (e) => { if ($("#update-install").disabled) e.preventDefault(); });
  window.__TAURI__.event.listen("update-progress", ({ payload: { done, total } }) => {
    const bar = $("#update-progress");
    if (!total) return;
    bar.max = total;
    bar.value = done;
    $("#update-install").textContent = done >= total ? "Installing..." : `Downloading ${Math.floor((done / total) * 100)}%`;
  });
  window.__TAURI__.app.getVersion().then((v) => {
    appVersion = v;
    $("#btn-version").textContent = `v${v}`;
  });
  $("#coll-delete").addEventListener("click", deleteOpenCollection);
  $("#name-cancel").addEventListener("click", () => $("#name-dialog").close());
  $("#sel-coll").addEventListener("change", (e) => { pickedCollection = e.target.value; renderSelectionBar(); });
  $("#sel-coll-add").addEventListener("click", () => addSelectionToCollection(true));
  $("#sel-coll-remove").addEventListener("click", () => addSelectionToCollection(false));
  $("#statuses").replaceChildren(...STATUSES.map((s) => el("option", { value: s })));
  listenForSessions();
  // The tray's menu: fullscreen mode, and games started from it.
  window.__TAURI__.event.listen("enter-fullscreen", () => { if (!big.active) enterBig(); });
  window.__TAURI__.event.listen("tray-status", ({ payload }) => setStatus(payload));

  $("#btn-select").addEventListener("click", () => setSelecting(!state.selecting));
  $("#sel-all").addEventListener("click", selectAllVisible);
  $("#sel-none").addEventListener("click", () => { state.selection.clear(); paintSelection(); });
  $("#sel-platform").addEventListener("input", renderSelectionBar);
  $("#sel-platform-apply").addEventListener("click", () => {
    const platform = $("#sel-platform").value.trim();
    bulk({ platform }, (n) => `Set the platform of ${plural(n)} to ${platform}.`);
  });
  $("#sel-status-apply").addEventListener("click", () => {
    const status = $("#sel-status").value.trim();
    bulk({ status }, (n) => status ? `Set ${plural(n)} to ${status}.` : `Cleared the status of ${plural(n)}.`);
  });
  $("#sel-platform").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !$("#sel-platform-apply").disabled) $("#sel-platform-apply").click();
  });
  $("#sel-hide").addEventListener("click", () => {
    const hide = state.filter.kind !== "hidden";
    bulk({ hidden: hide }, (n) => hide ? `Hid ${plural(n)}. Find them under Hidden.` : `Unhid ${plural(n)}.`);
  });
  $("#sel-fav").addEventListener("click", () => bulk({ favorite: true }, (n) => `Added ${plural(n)} to Favourites.`));
  $("#sel-unfav").addEventListener("click", () => bulk({ favorite: false }, (n) => `Removed ${plural(n)} from Favourites.`));
  $("#sort").addEventListener("change", (e) => { state.sort = e.target.value; renderGrid(); });

  $("#f-kind").addEventListener("change", showKindFields);
  $("#edit-form").addEventListener("submit", saveEditor);
  $("#edit-cancel").addEventListener("click", () => $("#edit-dialog").close());
  $("#pick-exe").addEventListener("click", () => pickFile($("#f-path"), [{ name: "Programs", extensions: ["exe", "bat", "cmd", "lnk"] }]));
  $("#pick-cover").addEventListener("click", () => pickFile($("#f-cover"), [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"] }]));

  // Ctrl+F focuses search, like a browser would.
  document.addEventListener("keydown", (e) => {
    const typing = e.target.matches("input, textarea, select");
    const dialogOpen = !!document.querySelector("dialog[open]");
    if (state.selecting && !typing && !dialogOpen) {
      if (e.ctrlKey && e.key.toLowerCase() === "a") { e.preventDefault(); selectAllVisible(); return; }
      if (e.key === "Escape") { setSelecting(false); return; }
    }
    if (e.ctrlKey && e.key.toLowerCase() === "f") { e.preventDefault(); $("#search").focus(); }
  });

  tickClock();
  setInterval(tickClock, 10_000);
  start();
}

/** Shows last launch's library at once, then rescans in the background. */
async function start() {
  state.collections = await invoke("list_collections").catch(() => []);
  state.trackOutside = (await invoke("get_settings").catch(() => ({ trackOutside: true }))).trackOutside;
  try {
    const cached = await invoke("cached_library");
    if (cached) {
      setGames(cached);
      setStatus(`${summary()} · checking for changes...`);
    }
  } catch (err) {
    console.warn("No cached library:", err);
  }
  await scan();
  checkForUpdates({ quiet: true });
}

init();
