// The launcher's page. Talks to the Rust side through window.__TAURI__
// (enabled by "withGlobalTauri" in tauri.conf.json), so no bundler is needed.

const { invoke, convertFileSrc } = window.__TAURI__.core;
const appWindow = window.__TAURI__.window.getCurrentWindow();
const dialogApi = window.__TAURI__.dialog;

const SOURCE_NAMES = {
  steam: "Steam", epic: "Epic", gog: "GOG", ubisoft: "Ubisoft", ea: "EA",
  xbox: "Xbox", psn: "PlayStation", amazon: "Amazon", galaxy: "Galaxy", custom: "Custom",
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
    hiddenCount > 0 && item("Hidden", "hidden", null, hiddenCount),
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
    card.append(cover, el("div", { class: "card-title", text: g.title }));
    return card;
}

function finishGrid(games) {
  const empty = $("#empty");
  empty.hidden = games.length > 0;
  if (!games.length) {
    empty.textContent = state.filter.kind === "hidden"
      ? "Nothing hidden. Hide a game from its details to tidy your library."
      : state.games.length
      ? "No games match. Try another filter or search."
      : "No games found yet. Install some games and press Rescan, link your accounts under Accounts, or add your own with + Add a game (console games welcome).";
  }

  const label = state.filter.kind === "all" ? "Library"
    : state.filter.kind === "installed" ? "Installed"
    : state.filter.kind === "hidden" ? "Hidden"
    : state.filter.kind === "fav" ? "Favourites"
    : state.filter.kind === "source" ? sourceName(state.filter.value) : state.filter.value;
  $("#library-title").textContent = `${label} (${games.length})`;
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
  renderGrid();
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
    el("div", { class: "details" },
      el("div", {}, coverBox(g),
        el("p", { class: "stat", text: `⏱ ${fmtPlaytime(g.playtimeMinutes)}` }),
        g.lastPlayed && el("p", { class: "stat", text: `Last played ${fmtAgo(g.lastPlayed)}` }),
      ),
      el("div", {},
        el("h2", { text: g.title }),
        el("p", { class: "meta", text: `${g.platform} · ${sourceName(g.source)} · ${g.installed ? "Installed" : "Not installed"}`
          + (g.customized ? " · Edited" : "") + (g.hidden ? " · Hidden" : "") }),
        g.alsoOn?.length && el("p", { class: "meta", text: `Also owned on ${g.alsoOn.map(sourceName).join(", ")}` }),
        el("div", { class: "status-row" }, el("label", { text: "Status" }), statusInput),
        facts.length && el("dl", { class: "facts" }, facts.map(([k, v]) => [el("dt", { text: k }), el("dd", { text: v })])),
        info.genres?.length && el("p", { class: "chips" }, info.genres.map((genre) => el("button", {
          class: "chip", text: genre, title: `Show all ${genre} games`,
          onclick: () => { close(); state.genre = genre; render(); },
        }))),
        description,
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

// ---------- Accounts dialog ----------

async function openAccounts() {
  const s = await invoke("get_settings");
  $("#a-galaxy").checked = s.useGalaxy;
  $("#a-steam-key").value = s.steamApiKey;
  $("#a-steam-profile").value = s.steamProfile;
  $("#accounts-error").hidden = true;
  $("#accounts-dialog").showModal();
}

async function saveAccounts(e) {
  e.preventDefault();
  const settings = {
    useGalaxy: $("#a-galaxy").checked,
    steamApiKey: $("#a-steam-key").value.trim(),
    steamProfile: $("#a-steam-profile").value.trim(),
  };
  const err = $("#accounts-error");
  if (!!settings.steamApiKey !== !!settings.steamProfile) {
    err.textContent = "Steam needs both the API key and your profile, or neither.";
    err.hidden = false;
    return;
  }
  try {
    await invoke("save_settings", { settings });
    $("#accounts-dialog").close();
    await scan();
  } catch (e2) {
    err.textContent = String(e2);
    err.hidden = false;
  }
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
  $("#statuses").replaceChildren(...STATUSES.map((s) => el("option", { value: s })));
  // A timed session of a custom game ended: show its new playtime.
  window.__TAURI__.event.listen("library-changed", async () => setGames(await invoke("current_library")));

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
}

init();
