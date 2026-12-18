// Fullscreen controller mode: the library as a couch view, driven by a game
// controller (or the keyboard). Loaded after app.js and uses its helpers
// (state, el, coverBox, play, update, invoke...).
//
// Controller (standard mapping)      Keyboard
//   D-pad / left stick: move           Arrow keys
//   A: open / choose                   Enter
//   B: back                            Escape, Backspace
//   Y: favourite                       F
//   X: random game in this tab         R
//   LB / RB: previous / next tab       Q / E, Page Up / Page Down
//   LT / RT: a page up / down          Home / End: first / last
//   Start (Menu): menu                 M
//   View (Back): leave this mode       F11 (also enters it)
// Pressing Start in the normal view enters this mode.

const big = {
  active: false,
  /** "grid", "details" or "menu": what the controller is moving through. */
  layer: "grid",
  tabs: [],
  tab: 0,
  list: [],
  focus: 0,
  /** Ids focused per tab, so switching back lands where you were. */
  focusIds: new Map(),
  buttons: [],
  button: 0,
  menuItems: [],
  menuItem: 0,
  /** Whether a controller was used last, for the button hints. */
  pad: false,
  descriptions: new Map(),
};

const bigEl = (id) => document.getElementById(id);

function buildBig() {
  document.body.append(
    el("div", { id: "big", hidden: true },
      el("div", { id: "big-backdrop" }),
      el("header", { class: "big-top" },
        el("span", { class: "big-key", "data-pad": "LB", "data-key": "Q" }),
        el("nav", { id: "big-tabs" }),
        el("span", { class: "big-key", "data-pad": "RB", "data-key": "E" }),
        el("span", { id: "big-clock" }),
      ),
      el("main", { id: "big-grid" }),
      el("footer", { class: "big-bottom" },
        el("div", { id: "big-info" }),
        el("div", { class: "big-hints" },
          hint("A", "Enter", "Details"),
          hint("Y", "F", "Favourite"),
          hint("X", "R", "Random"),
          hint("☰", "M", "Menu"),
          hint("⧉", "F11", "Exit"),
        ),
      ),
      el("div", { id: "big-panel", class: "big-layer", hidden: true }),
      el("div", { id: "big-menu", class: "big-layer", hidden: true }),
      el("div", { id: "big-toast", hidden: true }),
    ),
  );
}

function hint(pad, key, label) {
  return el("span", { class: "big-hint" }, el("span", { class: "big-key", "data-pad": pad, "data-key": key }), label);
}

// ---------- Entering and leaving ----------

async function enterBig() {
  if (big.active || document.querySelector("dialog[open]")) return;
  big.active = true;
  if (state.selecting) setSelecting(false);
  document.activeElement?.blur();
  document.body.classList.add("big-mode");
  bigEl("big").hidden = false;
  big.layer = "grid";
  refreshBig();
  try { await appWindow.setFullscreen(true); } catch (err) { console.warn("No fullscreen:", err); }
}

async function leaveBig() {
  if (!big.active) return;
  big.active = false;
  document.body.classList.remove("big-mode");
  bigEl("big").hidden = true;
  bigEl("big-panel").hidden = true;
  bigEl("big-menu").hidden = true;
  try { await appWindow.setFullscreen(false); } catch (err) { console.warn(err); }
}

// ---------- Tabs and grid ----------

const byRecentThenTitle = (a, b) => (b.lastPlayed || 0) - (a.lastPlayed || 0) || a.title.localeCompare(b.title);
const byTitle = (a, b) => a.title.localeCompare(b.title);

function makeTabs() {
  const games = shown();
  const tabs = [];
  const recent = games.filter((g) => g.lastPlayed).sort(byRecentThenTitle).slice(0, 40);
  if (recent.length) tabs.push({ key: "recent", label: "Continue", games: recent });
  tabs.push({ key: "installed", label: "Installed", games: games.filter((g) => g.installed).sort(byRecentThenTitle) });
  const favs = games.filter((g) => g.favorite).sort(byTitle);
  if (favs.length) tabs.push({ key: "fav", label: "★ Favourites", games: favs });
  for (const c of sortedCollections()) {
    const inside = games.filter((g) => g.collections?.includes(c.id)).sort(byTitle);
    if (inside.length) tabs.push({ key: `c:${c.id}`, label: c.name, games: inside });
  }
  tabs.push({ key: "all", label: "All games", games: [...games].sort(byTitle) });
  const platforms = new Map();
  for (const g of games) platforms.set(g.platform, (platforms.get(g.platform) || 0) + 1);
  [...platforms.entries()].sort((a, b) => b[1] - a[1]).forEach(([p]) => {
    tabs.push({ key: `p:${p}`, label: p, games: games.filter((g) => g.platform === p).sort(byTitle) });
  });
  return tabs;
}

/** Rebuilds the view from the library, keeping the tab and game in focus. */
function refreshBig() {
  if (!big.active) return;
  const tabKey = big.tabs[big.tab]?.key;
  const focusedId = big.list[big.focus]?.id;
  big.tabs = makeTabs();
  big.tab = Math.max(0, big.tabs.findIndex((t) => t.key === tabKey));
  if (tabKey === undefined) big.tab = big.tabs.findIndex((t) => t.key === "installed");
  showTab(big.tab, focusedId);
  if (big.layer === "details") renderPanel();
}

function showTab(i, focusId = null) {
  const old = big.tabs[big.tab];
  if (old && big.list[big.focus]) big.focusIds.set(old.key, big.list[big.focus].id);
  big.tab = (i + big.tabs.length) % big.tabs.length;
  const tab = big.tabs[big.tab];
  big.list = tab.games;
  const want = focusId ?? big.focusIds.get(tab.key);
  big.focus = Math.max(0, big.list.findIndex((g) => g.id === want));

  bigEl("big-tabs").replaceChildren(...big.tabs.map((t, n) => el("button", {
    class: "big-tab" + (n === big.tab ? " current" : ""), text: t.label,
    onclick: () => showTab(n),
  })));
  bigEl("big-tabs").querySelector(".current")?.scrollIntoView({ inline: "center", block: "nearest" });

  const grid = bigEl("big-grid");
  grid.replaceChildren(...big.list.map((g, n) => {
    const cover = coverBox(g);
    if (g.platform !== "PC") cover.append(el("span", { class: "badge", style: "top:auto;bottom:6px", text: g.platform }));
    if (g.favorite) cover.append(el("span", { class: "fav", text: "★" }));
    return el("div", {
      class: "big-card" + (g.installed ? "" : " not-installed"), "data-id": g.id,
      onclick: () => { setFocus(n); openPanel(); },
    }, cover, el("div", { class: "big-title", text: g.title }));
  }));
  if (!big.list.length) grid.append(el("p", { class: "big-empty", text: "Nothing here yet." }));
  grid.scrollTop = 0;
  setFocus(big.focus, false);
}

function setFocus(i, smooth = true) {
  const cards = bigEl("big-grid").children;
  if (!big.list.length) return showInfo(null);
  i = Math.max(0, Math.min(big.list.length - 1, i));
  cards[big.focus]?.classList.remove("focused");
  big.focus = i;
  const card = cards[i];
  card.classList.add("focused");
  card.scrollIntoView({ block: "center", behavior: smooth ? "smooth" : "auto" });
  showInfo(big.list[i]);
}

/** Columns in the grid, from where the cards actually landed. */
function columns() {
  const cards = bigEl("big-grid").children;
  if (cards.length < 2) return 1;
  const top = cards[0].offsetTop;
  let n = 1;
  while (n < cards.length && cards[n].offsetTop === top) n++;
  return n;
}

function moveFocus(dx, dy) {
  const cols = columns();
  const last = big.list.length - 1;
  let i = big.focus + dx + dy * cols;
  // Down from a short last row's neighbour lands on the last game.
  if (dy > 0 && i > last && Math.floor(big.focus / cols) < Math.floor(last / cols)) i = last;
  if (i < 0 || i > last) return;
  setFocus(i);
}

function pageFocus(dir) {
  const grid = bigEl("big-grid");
  const card = grid.children[0];
  const rows = card ? Math.max(1, Math.floor(grid.clientHeight / card.offsetHeight)) : 1;
  setFocus(big.focus + dir * rows * columns());
}

let backdropTimer = 0;

function showInfo(g) {
  const info = bigEl("big-info");
  if (!g) return info.replaceChildren();
  const where = g.emulator ? `Plays in ${g.emulator}` : sourceName(g.source);
  const facts = [state.playing.has(g.id) ? "▶ Playing now" : null, g.platform, where, g.installed ? null : "Not installed", g.playtimeMinutes ? fmtPlaytime(g.playtimeMinutes) : null,
    g.lastPlayed ? `Last played ${fmtAgo(g.lastPlayed)}` : null, g.status || null].filter(Boolean);
  info.replaceChildren(el("div", { class: "big-name", text: g.title }), el("div", { class: "big-facts", text: facts.join(" · ") }));
  // Behind everything, once you settle: the game's banner, softly blurred,
  // or else its cover, blurred heavily.
  clearTimeout(backdropTimer);
  backdropTimer = setTimeout(() => {
    const backdrop = bigEl("big-backdrop");
    const useCover = () => {
      const img = bigEl("big-grid").children[big.focus]?.querySelector("img");
      backdrop.classList.remove("banner");
      backdrop.style.backgroundImage = img?.complete && img.naturalWidth ? `url("${img.src}")` : "none";
    };
    const banners = [...(g.banners || [])];
    const tryBanner = () => {
      const next = banners.shift();
      if (!next) return useCover();
      const probe = new Image();
      probe.onload = () => {
        if (big.list[big.focus]?.id !== g.id) return;
        backdrop.classList.add("banner");
        backdrop.style.backgroundImage = `url("${probe.src}")`;
      };
      probe.onerror = tryBanner;
      probe.src = coverSrc(next);
    };
    tryBanner();
  }, 180);
}

function randomGame() {
  if (big.list.length > 1) setFocus(Math.floor(Math.random() * big.list.length));
}

async function toggleFavourite(g = big.list[big.focus]) {
  if (!g) return;
  await update("toggle_favorite", { id: g.id }).catch((e) => toast(String(e)));
  toast(g.favorite ? `Removed ${g.title} from Favourites` : `★ Added ${g.title} to Favourites`);
}

// ---------- Details panel ----------

function openPanel() {
  if (!big.list[big.focus]) return;
  big.layer = "details";
  big.button = 0;
  renderPanel();
  bigEl("big-panel").hidden = false;
}

function closeLayer() {
  big.layer = "grid";
  bigEl("big-panel").hidden = true;
  bigEl("big-menu").hidden = true;
}

function renderPanel() {
  const g = state.games.find((x) => x.id === big.list[big.focus]?.id);
  if (!g) return closeLayer();
  const act = action(g);
  big.buttons = [
    act?.run && { label: act.label, run: () => { closeLayer(); launchFromBig(g); } },
    { label: g.favorite ? "★ Unfavourite" : "☆ Favourite", run: () => toggleFavourite(g) },
    { label: "Back", run: closeLayer },
  ].filter(Boolean);
  big.button = Math.min(big.button, big.buttons.length - 1);

  const info = g.info || {};
  const facts = [
    info.year && ["Released", String(info.year)],
    info.developers?.length && ["Developer", info.developers.join(", ")],
    info.publishers?.length && ["Publisher", info.publishers.join(", ")],
    info.criticScore && ["Critics", `${info.criticScore} / 100`],
    g.status && ["Status", g.status],
  ].filter(Boolean);
  const description = el("p", { class: "big-desc", text: big.descriptions.get(g.id) ?? "Loading the description..." });

  bigEl("big-panel").replaceChildren(el("div", { class: "big-sheet" },
    el("div", { class: "big-sheet-cover" }, coverBox(g)),
    el("div", { class: "big-sheet-text" },
      el("h1", { text: g.title }),
      el("p", { class: "big-facts", text: [g.platform, g.emulator ? `Plays in ${g.emulator}` : sourceName(g.source),
        g.installed ? "Installed" : (act ? "Not installed" : "Not playable on this PC")].join(" · ") }),
      el("p", { class: "big-stat", text: `⏱ ${fmtPlaytime(g.playtimeMinutes)}` + (g.lastPlayed ? ` · last played ${fmtAgo(g.lastPlayed)}` : "") }),
      g.achievements?.total > 0 && el("p", { class: "big-ach" },
        el("span", { text: `🏆 ${g.achievements.unlocked} / ${g.achievements.total} achievements` }), meter(g.achievements)),
      facts.length && el("dl", { class: "facts" }, facts.map(([k, v]) => [el("dt", { text: k }), el("dd", { text: v })])),
      info.genres?.length && el("p", { class: "big-genres", text: info.genres.join(" · ") }),
      description,
      el("div", { class: "big-buttons" }, big.buttons.map((b, n) => el("button", {
        class: "big-button" + (n === big.button ? " focused" : ""), text: b.label,
        onclick: () => { big.button = n; b.run(); },
      }))),
    ),
  ));
  if (!big.descriptions.has(g.id)) {
    invoke("game_details", { id: g.id })
      .then((d) => big.descriptions.set(g.id, d.description || "No description available."))
      .catch(() => big.descriptions.set(g.id, "Couldn't load the description."))
      .finally(() => { if (big.layer === "details" && big.list[big.focus]?.id === g.id) description.textContent = big.descriptions.get(g.id); });
  }
}

function moveButton(dx) {
  big.button = Math.max(0, Math.min(big.buttons.length - 1, big.button + dx));
  bigEl("big-panel").querySelectorAll(".big-button").forEach((b, n) => b.classList.toggle("focused", n === big.button));
}

async function launchFromBig(g) {
  toast(g.installed ? `▶ Starting ${g.title}...` : `⤓ Opening ${g.title} in its launcher...`);
  await play(g.id);
}

// ---------- Menu ----------

function openMenu() {
  big.layer = "menu";
  big.menuItem = 0;
  renderMenu();
  bigEl("big-menu").hidden = false;
}

function renderMenu() {
  const onStart = localStorage.getItem("bigOnStart") === "1";
  big.menuItems = [
    { label: "Back to the library", run: closeLayer },
    { label: "Rescan launchers", run: async () => { closeLayer(); toast("Scanning..."); await scan(); toast(summary().split(" · ")[0]); } },
    { label: `Start in this mode: ${onStart ? "On" : "Off"}`, run: () => { localStorage.setItem("bigOnStart", onStart ? "0" : "1"); renderMenu(); } },
    { label: "Leave fullscreen mode", run: () => { closeLayer(); leaveBig(); } },
    { label: "Close the hub", run: () => appWindow.close() },
  ];
  bigEl("big-menu").replaceChildren(el("div", { class: "big-menu-box" },
    el("h2", { text: "Menu" }),
    big.menuItems.map((m, n) => el("button", {
      class: "big-button" + (n === big.menuItem ? " focused" : ""), text: m.label,
      onclick: () => { big.menuItem = n; m.run(); },
    })),
  ));
}

function moveMenu(dy) {
  big.menuItem = Math.max(0, Math.min(big.menuItems.length - 1, big.menuItem + dy));
  bigEl("big-menu").querySelectorAll(".big-button").forEach((b, n) => b.classList.toggle("focused", n === big.menuItem));
}

// ---------- Input ----------

/** One input, from either the controller or the keyboard. */
function bigInput(cmd) {
  if (!big.active) return;
  if (big.layer === "menu") {
    if (cmd === "up") moveMenu(-1);
    else if (cmd === "down") moveMenu(1);
    else if (cmd === "a") big.menuItems[big.menuItem]?.run();
    else if (cmd === "b" || cmd === "menu") closeLayer();
    return;
  }
  if (big.layer === "details") {
    if (cmd === "left") moveButton(-1);
    else if (cmd === "right") moveButton(1);
    else if (cmd === "a") big.buttons[big.button]?.run();
    else if (cmd === "b") closeLayer();
    else if (cmd === "y") toggleFavourite();
    else if (cmd === "menu") openMenu();
    return;
  }
  switch (cmd) {
    case "left": return moveFocus(-1, 0);
    case "right": return moveFocus(1, 0);
    case "up": return moveFocus(0, -1);
    case "down": return moveFocus(0, 1);
    case "lb": return showTab(big.tab - 1);
    case "rb": return showTab(big.tab + 1);
    case "lt": return pageFocus(-1);
    case "rt": return pageFocus(1);
    case "home": return setFocus(0);
    case "end": return setFocus(big.list.length - 1);
    case "a": return openPanel();
    case "y": return toggleFavourite();
    case "x": return randomGame();
    case "menu": return openMenu();
    case "view": return leaveBig();
  }
}

const KEYS = {
  ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down",
  Enter: "a", " ": "a", Escape: "b", Backspace: "b",
  f: "y", r: "x", m: "menu", ContextMenu: "menu",
  q: "lb", e: "rb", PageUp: "lt", PageDown: "rt", Home: "home", End: "end",
};

// Capture phase, so the normal view's shortcuts never see keys meant for this mode.
document.addEventListener("keydown", (e) => {
  if (e.key === "F11") {
    e.preventDefault();
    big.active ? leaveBig() : enterBig();
    return;
  }
  if (!big.active) return;
  e.preventDefault();
  e.stopPropagation();
  const cmd = KEYS[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (cmd) {
    if (big.pad) { big.pad = false; bigEl("big").classList.remove("pad"); }
    bigInput(cmd);
  }
}, true);

// Controllers: the Gamepad API has no events for buttons, so while one is
// connected the page reads it every frame. Held directions repeat.
const PAD_BUTTONS = { 0: "a", 1: "b", 2: "x", 3: "y", 4: "lb", 5: "rb", 6: "lt", 7: "rt", 8: "view", 9: "menu" };
const REPEATS = new Set(["left", "right", "up", "down", "lt", "rt"]);
const held = new Map();
let polling = false;

function padDown(name, down, now) {
  const h = held.get(name);
  if (!down) { held.delete(name); return false; }
  if (!h) { held.set(name, { since: now, last: now }); return true; }
  if (REPEATS.has(name) && now - h.since > 380 && now - h.last > 90) { h.last = now; return true; }
  return false;
}

function pollPads(now) {
  const pads = [...navigator.getGamepads()].filter(Boolean);
  if (!pads.length) { polling = false; held.clear(); return; }
  requestAnimationFrame(pollPads);
  // Only while the hub has focus: never while you are playing a game.
  if (!document.hasFocus()) { held.clear(); return; }
  const anyButton = (i) => pads.some((p) => p.buttons[i]?.pressed);
  const axis = (i) => pads.reduce((v, p) => (Math.abs(p.axes[i] ?? 0) > Math.abs(v) ? p.axes[i] : v), 0);
  const inputs = {
    up: anyButton(12) || axis(1) < -0.55,
    down: anyButton(13) || axis(1) > 0.55,
    left: anyButton(14) || axis(0) < -0.55,
    right: anyButton(15) || axis(0) > 0.55,
  };
  for (const [i, name] of Object.entries(PAD_BUTTONS)) inputs[name] = anyButton(Number(i));
  for (const [name, down] of Object.entries(inputs)) {
    if (!padDown(name, down, now)) continue;
    if (!big.active) {
      // In the normal view, Start opens this mode and nothing else is read.
      if (name === "menu") enterBig();
      continue;
    }
    if (!big.pad) { big.pad = true; bigEl("big").classList.add("pad"); }
    bigInput(name);
  }
}

function startPolling() {
  if (!polling) { polling = true; requestAnimationFrame(pollPads); }
}

window.addEventListener("gamepadconnected", () => {
  startPolling();
  toast("🎮 Controller connected" + (big.active ? "" : ": press Start for fullscreen mode"));
});

// ---------- Small things ----------

let toastTimer = 0;
function toast(text) {
  const t = bigEl("big-toast");
  if (!big.active) { setStatus(text); return; }
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, 2600);
}

function tickBigClock() {
  bigEl("big-clock").textContent = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

buildBig();
tickBigClock();
setInterval(tickBigClock, 10_000);
$("#btn-big").addEventListener("click", enterBig);
if ([...navigator.getGamepads()].some(Boolean)) startPolling();
if (localStorage.getItem("bigOnStart") === "1") enterBig();
