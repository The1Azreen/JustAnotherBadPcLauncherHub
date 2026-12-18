// The Stats page: what's in the library and where the hours went. Loaded
// after app.js and drawn from the same games (hidden ones left out). Every
// chart is one hue, since nothing here needs series told apart; each bar
// shows its number, explains itself on hover or focus, and opens that
// slice of the library when clicked.

const fmtHours = (minutes) => minutes < 60 ? `${minutes} min` : `${Math.round(minutes / 60).toLocaleString()} h`;
const fmtCount = (n) => n.toLocaleString();
const pct = (part, whole) => whole ? Math.round((part / whole) * 100) : 0;

/** Sums a number per key; returns [key, total] pairs, largest first. */
function tally(games, keysOf, valueOf = () => 1) {
  const totals = new Map();
  for (const g of games) {
    const v = valueOf(g);
    if (!v) continue;
    for (const k of [keysOf(g)].flat()) if (k) totals.set(k, (totals.get(k) || 0) + v);
  }
  return [...totals.entries()].sort((a, b) => b[1] - a[1] || String(a[0]).localeCompare(String(b[0])));
}

/** The first `n` rows, the rest folded into one "Other" row. */
function topWithOther(rows, n) {
  if (rows.length <= n + 1) return rows;
  const rest = rows.slice(n).reduce((sum, [, v]) => sum + v, 0);
  return [...rows.slice(0, n), [`Other (${rows.length - n})`, rest, true]];
}

// ---------- Tooltip ----------

function statsTip() {
  return $("#stats-tip");
}

/** Shows a tooltip by a mark: the value first and strong, then what it is. */
function showTip(target, value, label, extra) {
  const tip = statsTip();
  tip.replaceChildren(...[
    el("strong", { text: value }),
    el("span", { text: label }),
    extra && el("span", { class: "tip-extra", text: extra }),
  ].filter(Boolean));
  tip.hidden = false;
  const r = target.getBoundingClientRect();
  const t = tip.getBoundingClientRect();
  const left = Math.min(window.innerWidth - t.width - 8, Math.max(8, r.left + r.width / 2 - t.width / 2));
  const top = r.top - t.height - 8 < 8 ? r.bottom + 8 : r.top - t.height - 8;
  tip.style.left = `${left}px`;
  tip.style.top = `${top}px`;
}

function hideTip() {
  statsTip().hidden = true;
}

/** Hover and keyboard focus both explain a mark. */
function withTip(node, value, label, extra) {
  const show = () => showTip(node, value, label, extra);
  node.addEventListener("pointerenter", show);
  node.addEventListener("focus", show);
  node.addEventListener("pointerleave", hideTip);
  node.addEventListener("blur", hideTip);
  return node;
}

// ---------- Pieces ----------

function card(title, subtitle, ...body) {
  return el("section", { class: "stat-card" },
    el("h3", { text: title }),
    subtitle && el("p", { class: "stat-sub", text: subtitle }),
    ...body,
  );
}

function tile(label, value, note) {
  return el("div", { class: "tile" },
    el("div", { class: "tile-label", text: label }),
    el("div", { class: "tile-value", text: value }),
    note && el("div", { class: "tile-note", text: note }),
  );
}

/**
 * Ranked horizontal bars, one per row, on one baseline: the name, the bar,
 * and its number at the tip. `rows` are [name, value, isOther?].
 */
function barList(rows, { format = fmtCount, total, onPick, tipExtra } = {}) {
  if (!rows.length) return el("p", { class: "stat-empty", text: "Nothing to show yet." });
  const max = Math.max(...rows.map((r) => r[1]));
  return el("div", { class: "bars", role: "list" }, rows.map(([name, value, isOther]) => {
    const extra = tipExtra?.(name, value) ?? (total ? `${pct(value, total)}% of the total` : null);
    const pick = !isOther && onPick ? () => { hideTip(); onPick(name); } : null;
    const row = el(pick ? "button" : "div", {
      class: "bar-row" + (pick ? " pickable" : ""), role: "listitem",
      tabindex: pick ? null : "0",
      onclick: pick,
    },
      el("span", { class: "bar-name", text: name }),
      el("span", { class: "bar-track" }, el("span", { class: "bar", style: `width:${Math.max(0.5, (value / max) * 100)}%` })),
      el("span", { class: "bar-value", text: format(value) }),
    );
    return withTip(row, format(value), name, extra);
  }));
}

/**
 * One ratio per row against its own whole, such as installed of owned per
 * launcher. `tip(name, part, whole)` gives the tooltip's value and extra line.
 */
function meterList(rows, onPick, tip = (name, part, whole) => [`${pct(part, whole)}% installed`, `${fmtCount(part)} of ${fmtCount(whole)} games`]) {
  return el("div", { class: "meters", role: "list" }, rows.map(([name, part, whole]) => {
    const row = el("button", { class: "meter-row pickable", role: "listitem", onclick: () => { hideTip(); onPick(name); } },
      el("span", { class: "bar-name", text: name }),
      el("span", { class: "meter-track" }, el("span", { class: "meter-fill", style: `width:${whole ? (part / whole) * 100 : 0}%` })),
      el("span", { class: "bar-value", text: `${fmtCount(part)} of ${fmtCount(whole)}` }),
    );
    const [value, extra] = tip(name, part, whole);
    return withTip(row, value, name, extra);
  }));
}

/** Clean axis steps (1, 2 or 5 times a power of ten) up to at least `max`. */
function niceTicks(max, count = 3) {
  const raw = max / count;
  const pow = 10 ** Math.floor(Math.log10(raw || 1));
  const step = [1, 2, 5, 10].map((m) => m * pow).find((s) => s >= raw) || pow;
  const ticks = [];
  for (let v = 0; v <= max + step * 0.001; v += step) ticks.push(v);
  if (ticks[ticks.length - 1] < max) ticks.push(ticks[ticks.length - 1] + step);
  return ticks;
}

/** Games per release year: columns on one baseline, with a table view. */
function yearChart(games) {
  const counts = new Map();
  for (const g of games) if (g.info?.year) counts.set(g.info.year, (counts.get(g.info.year) || 0) + 1);
  if (!counts.size) return el("p", { class: "stat-empty", text: "No release years known yet. Opening a Steam game's details fetches its year." });
  const years = [...counts.keys()];
  const first = Math.min(...years), last = Math.max(...years);
  const span = [];
  for (let y = first; y <= last; y++) span.push([y, counts.get(y) || 0]);
  const max = Math.max(...span.map(([, n]) => n));
  const ticks = niceTicks(max);
  const top = ticks[ticks.length - 1];
  const peak = span.find(([, n]) => n === max)[0];

  const chart = el("div", { class: "cols-chart" },
    el("div", { class: "cols-axis" }, [...ticks].reverse().map((t) => el("span", { text: fmtCount(t) }))),
    el("div", { class: "cols-plot" },
      ticks.map((t) => el("span", { class: "gridline", style: `bottom:${(t / top) * 100}%` })),
      el("div", { class: "cols" }, span.map(([y, n]) => {
        const col = el("span", { class: "col-hit", tabindex: "0", "aria-label": `${y}: ${n} games` },
          el("span", { class: "col", style: `height:${(n / top) * 100}%` }),
          y === peak && el("span", { class: "col-label", style: `bottom:${(n / top) * 100}%`, text: fmtCount(n) }),
        );
        return withTip(col, `${fmtCount(n)} game${n === 1 ? "" : "s"}`, `Released in ${y}`);
      })),
    ),
    el("div", { class: "cols-years" }, span.map(([y]) => el("span", { text: y % 5 === 0 || y === first || y === last ? String(y) : "" }))),
  );
  const table = el("table", { class: "stat-table", hidden: true },
    el("thead", {}, el("tr", {}, el("th", { text: "Year" }), el("th", { text: "Games" }))),
    el("tbody", {}, span.filter(([, n]) => n).reverse().map(([y, n]) => el("tr", {}, el("td", { text: String(y) }), el("td", { text: fmtCount(n) })))),
  );
  const toggle = el("button", {
    class: "button stat-toggle", text: "Show as table",
    onclick: () => {
      table.hidden = !table.hidden;
      chart.hidden = !table.hidden;
      toggle.textContent = table.hidden ? "Show as table" : "Show as chart";
    },
  });
  const known = [...counts.values()].reduce((a, b) => a + b, 0);
  return [el("p", { class: "stat-sub", text: `${fmtCount(known)} of ${fmtCount(games.length)} games have a known year; most came out in ${peak}.` }), chart, table, toggle];
}

// ---------- Playtime over time ----------

/** "weeks" or "months", once you pick; until then it follows the history's length. */
let historyUnit = null;
/** Whether the history shows as a table instead of a chart. */
let historyTable = false;

const DAY = 86_400_000;
const monthName = (d, style = "short") => d.toLocaleDateString(undefined, { month: style });
const dayMonth = (d) => d.toLocaleDateString(undefined, { day: "numeric", month: "short" });

/** The start of the week (Monday) or month holding `d`, local time. */
function periodStart(d, unit) {
  const x = new Date(d.getFullYear(), d.getMonth(), unit === "months" ? 1 : d.getDate());
  if (unit === "weeks") x.setDate(x.getDate() - ((x.getDay() + 6) % 7));
  return x;
}

function nextPeriod(d, unit) {
  return unit === "months" ? new Date(d.getFullYear(), d.getMonth() + 1, 1) : new Date(d.getFullYear(), d.getMonth(), d.getDate() + 7);
}

/** The last 12 weeks or months: minutes per game in each, and whether the hub was keeping track yet. */
function periods(history, unit, count = 12) {
  const since = history.since ? new Date(history.since * 1000) : new Date();
  const list = [];
  let start = periodStart(new Date(), unit);
  for (let i = 0; i < count; i++) {
    list.unshift({ start, end: nextPeriod(start, unit), minutes: 0, games: new Map() });
    start = unit === "months" ? new Date(start.getFullYear(), start.getMonth() - 1, 1) : new Date(start.getTime() - 7 * DAY);
  }
  for (const p of list) p.tracked = p.end > since;
  for (const e of history.entries) {
    const t = new Date(e.t * 1000);
    const p = list.find((x) => t >= x.start && t < x.end);
    if (!p) continue;
    p.minutes += e.m;
    p.games.set(e.id, (p.games.get(e.id) || 0) + e.m);
  }
  return list;
}

function periodName(p, unit) {
  return unit === "months"
    ? p.start.toLocaleDateString(undefined, { month: "long", year: "numeric" })
    : `Week of ${dayMonth(p.start)}${p.start.getFullYear() === new Date().getFullYear() ? "" : ` ${p.start.getFullYear()}`}`;
}

/** The games most played in a period, for its tooltip and table row. */
function topGamesOf(p, n = 3) {
  const title = (id) => state.games.find((g) => g.id === id)?.title ?? "A removed game";
  return [...p.games.entries()].sort((a, b) => b[1] - a[1]).slice(0, n).map(([id, m]) => `${title(id)} ${fmtHours(m)}`).join(" · ");
}

/** Hours per week or month: columns on one baseline, with a table view. */
function historyChart(history) {
  const box = el("div", { class: "history" });
  const draw = () => {
    const span = history.since ? Date.now() - history.since * 1000 : 0;
    const unit = historyUnit ?? (span < 90 * DAY ? "weeks" : "months");
    const list = periods(history, unit);
    const max = Math.max(...list.map((p) => p.minutes / 60), 0);
    const ticks = niceTicks(Math.max(max, 1));
    const top = ticks[ticks.length - 1];
    const peak = list.reduce((a, b) => (b.minutes > a.minutes ? b : a), list[0]);
    const thisPeriod = list[list.length - 1];
    const label = (p, i) => unit === "months"
      ? (p.start.getMonth() === 0 || i === 0 ? `${monthName(p.start)} ${String(p.start.getFullYear()).slice(2)}` : monthName(p.start))
      : dayMonth(p.start);

    const chart = el("div", { class: "cols-chart periods" },
      el("div", { class: "cols-axis" }, [...ticks].reverse().map((t) => el("span", { text: `${fmtCount(t)} h` }))),
      el("div", { class: "cols-plot" },
        ticks.map((t) => el("span", { class: "gridline", style: `bottom:${(t / top) * 100}%` })),
        el("div", { class: "cols" }, list.map((p) => {
          const name = periodName(p, unit);
          if (!p.tracked) {
            const gap = el("span", { class: "col-hit untracked", tabindex: "0", "aria-label": `${name}: before the hub kept track` });
            return withTip(gap, "Not tracked", name, `The hub has kept history since ${dayMonth(new Date(history.since * 1000))}`);
          }
          const col = el("span", { class: "col-hit", tabindex: "0", "aria-label": `${name}: ${fmtHours(p.minutes)}` },
            p.minutes > 0 && el("span", { class: "col", style: `height:${Math.max(1, (p.minutes / 60 / top) * 100)}%` }),
            p === peak && p.minutes > 0 && el("span", { class: "col-label", style: `bottom:${(p.minutes / 60 / top) * 100}%`, text: fmtHours(p.minutes) }),
          );
          return withTip(col, p.minutes ? fmtHours(p.minutes) : "Nothing played", name, topGamesOf(p) || null);
        })),
      ),
      el("div", { class: "cols-years" }, list.map((p, i) => el("span", { text: label(p, i) }))),
    );
    const rows = list.filter((p) => p.tracked).reverse();
    const table = el("table", { class: "stat-table", hidden: !historyTable },
      el("thead", {}, el("tr", {}, el("th", { text: unit === "months" ? "Month" : "Week" }), el("th", { text: "Played" }), el("th", { text: "Most played" }))),
      el("tbody", {}, rows.map((p) => el("tr", {},
        el("td", { text: periodName(p, unit) }), el("td", { text: p.minutes ? fmtHours(p.minutes) : "-" }), el("td", { text: topGamesOf(p) })))),
    );
    chart.hidden = !table.hidden;
    const pick = (u) => el("button", {
      class: "button" + (u === unit ? " primary" : ""), text: u === "weeks" ? "Weeks" : "Months", "aria-pressed": String(u === unit),
      onclick: () => { historyUnit = u; draw(); },
    });
    const toggle = el("button", {
      class: "button", text: table.hidden ? "Show as table" : "Show as chart",
      onclick: () => { historyTable = !historyTable; draw(); },
    });
    const since = new Date(history.since * 1000);
    const note = history.since
      ? `${fmtHours(thisPeriod.minutes)} this ${unit === "months" ? "month" : "week"} · history kept since ${dayMonth(since)} ${since.getFullYear()}`
      : "History starts with the next scan.";
    box.replaceChildren(
      el("p", { class: "stat-sub", text: note }),
      chart, table,
      el("div", { class: "history-controls" }, pick("weeks"), pick("months"), el("span", { class: "spacer" }), toggle),
    );
  };
  draw();
  return box;
}

/** Fetches the history and fills its card; the rest of the page doesn't wait. */
function historyCard() {
  const body = el("div", {}, el("p", { class: "stat-sub", text: "Loading..." }));
  invoke("playtime_history")
    .then((h) => body.replaceChildren(historyChart(h)))
    .catch((err) => body.replaceChildren(el("p", { class: "stat-empty", text: `Couldn't load the history: ${err}` })));
  const c = card("Playtime over time",
    "Launchers keep only totals, so the hub keeps its own history: what each total grew by between scans, plus the sessions it times. It fills in as you play.",
    body);
  c.classList.add("wide");
  return c;
}

// ---------- The page ----------

/** Leaves Stats for the library, filtered to what was clicked. */
function showInLibrary(kind, value) {
  state.filter = { kind, value };
  render();
  $("#library .content").scrollTop = 0;
}

function renderStats() {
  const games = shown();
  const box = $("#stats");
  if (!games.length) {
    box.replaceChildren(el("p", { class: "stat-empty", text: "No games yet. Rescan, or link your accounts, and the numbers show up here." }));
    return;
  }
  const minutes = games.reduce((sum, g) => sum + (g.playtimeMinutes || 0), 0);
  const played = games.filter((g) => g.playtimeMinutes > 0 || g.lastPlayed);
  const installed = games.filter((g) => g.installed);
  const untouched = installed.filter((g) => !g.playtimeMinutes && !g.lastPlayed);
  const finished = games.filter((g) => ["Beaten", "Completed"].includes(g.status));
  const sourceOf = (name) => Object.keys(SOURCE_NAMES).find((s) => sourceName(s) === name) ?? name;

  const topGames = [...games].filter((g) => g.playtimeMinutes > 0).sort((a, b) => b.playtimeMinutes - a.playtimeMinutes).slice(0, 10);
  const byLauncher = tally(games, (g) => sourceName(g.source), (g) => g.playtimeMinutes || 0);
  const byGenre = topWithOther(tally(games, (g) => g.info?.genres ?? [], (g) => g.playtimeMinutes || 0), 8);
  const byPlatform = topWithOther(tally(games, (g) => g.platform), 8);
  const statusOrder = (s) => (STATUSES.indexOf(s) + 1) || 99;
  const byStatus = tally(games, (g) => g.status).sort((a, b) => statusOrder(a[0]) - statusOrder(b[0]));
  const withAch = games.filter((g) => g.achievements?.total);
  const unlocked = withAch.reduce((sum, g) => sum + g.achievements.unlocked, 0);
  const possible = withAch.reduce((sum, g) => sum + g.achievements.total, 0);
  const started = withAch.filter((g) => g.achievements.unlocked > 0);
  const perfect = started.filter((g) => g.achievements.unlocked === g.achievements.total);
  const ratio = (g) => g.achievements.unlocked / g.achievements.total;
  const nearest = [...started].sort((a, b) => ratio(b) - ratio(a) || b.achievements.unlocked - a.achievements.unlocked).slice(0, 10);
  const installedBySource = tally(games, (g) => sourceName(g.source))
    .map(([name, owned]) => [name, games.filter((g) => sourceName(g.source) === name && g.installed).length, owned]);

  box.replaceChildren(
    el("div", { class: "stats-head" },
      el("div", { class: "hero" },
        el("div", { class: "tile-label", text: "Time played, all launchers" }),
        el("div", { class: "hero-value", text: fmtHours(minutes) }),
        el("div", { class: "tile-note", text: `about ${fmtCount(Math.round(minutes / 60 / 24))} days, across ${fmtCount(played.length)} games` }),
      ),
      el("div", { class: "tiles" },
        tile("Games in your library", fmtCount(games.length), `${fmtCount(installed.length)} installed`),
        tile("Played at least once", `${pct(played.length, games.length)}%`, `${fmtCount(played.length)} of ${fmtCount(games.length)}`),
        tile("Installed, never played", fmtCount(untouched.length), "your backlog on this PC"),
        tile("Beaten or completed", fmtCount(finished.length), finished.length ? null : "set a status on a game's page"),
      ),
    ),
    el("div", { class: "stat-grid" },
      historyCard(),
      card("Most played", "Your ten games with the most hours", barList(
        topGames.map((g) => [g.title, g.playtimeMinutes]),
        {
          format: fmtHours,
          onPick: (title) => { const g = topGames.find((x) => x.title === title); if (g) openDetails(g.id); },
          tipExtra: (title) => {
            const g = topGames.find((x) => x.title === title);
            return [sourceName(g.source), g.lastPlayed && `last played ${fmtAgo(g.lastPlayed)}`].filter(Boolean).join(" · ");
          },
        },
      )),
      card("Hours by launcher", "Playtime as each launcher records it", barList(byLauncher, {
        format: fmtHours, total: minutes, onPick: (name) => showInLibrary("source", sourceOf(name)),
      })),
      card("Hours by genre", "A game counts toward each of its genres", barList(byGenre, {
        format: fmtHours, onPick: (genre) => { state.genre = genre; showInLibrary("all", null); },
      })),
      card("Games by platform", null, barList(byPlatform, {
        total: games.length, onPick: (p) => showInLibrary("platform", p),
      })),
      card("Installed by launcher", "Installed on this PC, of the games you own there", meterList(installedBySource, (name) => showInLibrary("source", sourceOf(name)))),
      card("Completion status", byStatus.length ? null : "Set a status on any game's page to track it here", barList(byStatus, {
        total: games.length, onPick: (s) => showInLibrary("status", s),
      })),
      card("Achievements", withAch.length
        ? `${fmtCount(unlocked)} of ${fmtCount(possible)} unlocked across ${fmtCount(started.length)} games` + (perfect.length ? `; ${fmtCount(perfect.length)} at 100%` : "")
        : "Unlocks show up here from Steam on this PC and from GOG Galaxy's synced launchers",
        started.length
          ? meterList(
            nearest.map((g) => [g.title, g.achievements.unlocked, g.achievements.total]),
            (title) => { const g = nearest.find((x) => x.title === title); if (g) openDetails(g.id); },
            (title, part, whole) => [`${pct(part, whole)}% unlocked`, `${fmtCount(part)} of ${fmtCount(whole)} achievements`],
          )
          : el("p", { class: "stat-empty", text: "No achievements unlocked yet." })),
      card("Release years", null, yearChart(games)),
    ),
  );
}
