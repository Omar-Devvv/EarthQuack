import { SeismogramDrum } from "./drum.js";
import {
  ageBucket,
  FEED_SCOPE,
  formatAgo,
  formatClock,
  formatCoords,
  formatDepth,
  formatMag,
} from "./format.js";
import { WorldMap } from "./map.js";

if (/Mac|Macintosh/i.test(navigator.userAgent)) {
  document.documentElement.classList.add("is-mac");
}

const tauriCore = window.__TAURI__?.core;
const tauriEvent = window.__TAURI__?.event;

const dom = {
  feeds: document.getElementById("feeds"),
  sorts: document.getElementById("sorts"),
  status: document.getElementById("status"),
  refresh: document.getElementById("refresh"),
  mapFrame: document.getElementById("map-frame"),
  mapCanvas: document.getElementById("map"),
  legendSizes: document.getElementById("legend-sizes"),
  drumCanvas: document.getElementById("drum"),
  notice: document.getElementById("notice"),
  noticeTitle: document.getElementById("notice-title"),
  noticeBody: document.getElementById("notice-body"),
  noticeAction: document.getElementById("notice-action"),
  tip: document.getElementById("tip"),
  tipMag: document.getElementById("tip-mag"),
  tipPlace: document.getElementById("tip-place"),
  tipMeta: document.getElementById("tip-meta"),
  count: document.getElementById("count"),
  scope: document.getElementById("scope"),
  detail: document.getElementById("detail"),
  dMag: document.getElementById("d-mag"),
  dMagType: document.getElementById("d-magtype"),
  dClose: document.getElementById("d-close"),
  dPlace: document.getElementById("d-place"),
  dFlag: document.getElementById("d-flag"),
  dTime: document.getElementById("d-time"),
  dAgo: document.getElementById("d-ago"),
  dDepth: document.getElementById("d-depth"),
  dCoords: document.getElementById("d-coords"),
  dFeltRow: document.getElementById("d-felt-row"),
  dFelt: document.getElementById("d-felt"),
  dStatus: document.getElementById("d-status"),
  dOpen: document.getElementById("d-open"),
  list: document.getElementById("list"),
  empty: document.getElementById("empty"),
  emptyTitle: document.getElementById("empty-title"),
  emptyBody: document.getElementById("empty-body"),
  emptyAction: document.getElementById("empty-action"),
};

const state = {
  feed: "day",
  sort: "mag",
  quakes: [],
  sorted: [],
  byId: new Map(),
  selectedId: null,
  hoveredId: null,
  status: { feed: "day", phase: "loading", message: null, checkedAt: null, nextCheckAt: null },
  nowMs: Date.now(),
};

// ---- Segmented control sliding thumb ---------------------------------------

function syncSegmented(groupEl, instant = false) {
  const thumb = groupEl.querySelector(".segmented-thumb");
  const active = groupEl.querySelector('button[aria-checked="true"]');
  if (!thumb || !active) return;

  if (instant) {
    thumb.style.transition = "none";
  }
  thumb.style.width = `${active.offsetWidth}px`;
  thumb.style.transform = `translateX(${active.offsetLeft}px)`;
  thumb.style.opacity = "1";
  if (instant) {
    // Force layout flush before re-enabling transition
    void thumb.offsetWidth;
    thumb.style.transition = "";
  }
}

// ---- Tooltip ---------------------------------------------------------------

function showTip(quake, x, y) {
  if (!quake) {
    dom.tip.classList.remove("is-visible");
    dom.tip.hidden = true;
    return;
  }

  dom.tipMag.textContent = `M ${formatMag(quake.mag)}`;
  dom.tipPlace.textContent = quake.place;
  dom.tipMeta.textContent = `${formatDepth(quake.depthKm)}, ${formatAgo(quake.time, state.nowMs)}`;

  dom.tip.hidden = false;
  const frameW = dom.mapFrame.clientWidth;
  const frameH = dom.mapFrame.clientHeight;
  const tipW = dom.tip.offsetWidth || 200;
  const tipH = dom.tip.offsetHeight || 48;

  let tx = x + 14;
  let ty = y - tipH - 10;
  if (tx + tipW > frameW - 12) tx = x - tipW - 14;
  if (tx < 12) tx = 12;
  if (ty < 12) ty = y + 14;
  if (ty + tipH > frameH - 12) ty = frameH - tipH - 12;

  dom.tip.style.transform = `translate3d(${Math.round(tx)}px, ${Math.round(ty)}px, 0)`;
  dom.tip.classList.add("is-visible");
}

// ---- Canvas views ----------------------------------------------------------

const worldMap = new WorldMap(dom.mapCanvas, dom.legendSizes, {
  onHover(quake, x, y) {
    state.hoveredId = quake ? quake.id : null;
    drum.setHovered(state.hoveredId);
    showTip(quake, x, y);
  },
  onHoverMove(quake, x, y) {
    showTip(quake, x, y);
  },
  onSelect(id) {
    selectQuake(id, { scrollIntoView: true });
  },
});

const drum = new SeismogramDrum(dom.drumCanvas, {
  onHover(quake) {
    state.hoveredId = quake ? quake.id : null;
    worldMap.setHovered(state.hoveredId);
  },
  onSelect(id) {
    selectQuake(id, { scrollIntoView: true });
  },
});

// ---- Rendering -------------------------------------------------------------

function sortQuakes() {
  const copy = [...state.quakes];
  if (state.sort === "mag") {
    copy.sort((a, b) => b.mag - a.mag || b.time - a.time);
  } else {
    copy.sort((a, b) => b.time - a.time || b.mag - a.mag);
  }
  state.sorted = copy;
}

function renderHeader() {
  const n = state.quakes.length;
  if (state.status.phase === "loading" && n === 0) {
    dom.count.textContent = "Earthquakes";
    dom.scope.textContent = "Loading the USGS feed";
    return;
  }
  dom.count.textContent = n === 1 ? "1 earthquake" : `${n.toLocaleString()} earthquakes`;
  dom.scope.textContent = FEED_SCOPE[state.feed] || "";
}

function renderStatus() {
  const { phase, checkedAt, message } = state.status;
  dom.status.dataset.phase = phase;
  dom.refresh.classList.toggle("is-spinning", phase === "loading");

  if (phase === "loading") {
    dom.status.textContent = "Checking USGS";
  } else if (phase === "error") {
    dom.status.textContent = "Feed unavailable";
  } else if (checkedAt) {
    const ago = formatAgo(checkedAt, state.nowMs);
    dom.status.textContent = `Live, checked ${ago === "Just now" ? "just now" : ago}`;
  } else {
    dom.status.textContent = "Live";
  }

  if (phase === "error" && message) {
    dom.noticeTitle.textContent = "Could not update feed";
    dom.noticeBody.textContent = message;
    dom.notice.hidden = false;
  } else {
    dom.notice.hidden = true;
  }
}

function renderDetail() {
  const quake = state.selectedId ? state.byId.get(state.selectedId) : null;
  if (!quake) {
    dom.detail.hidden = true;
    return;
  }

  dom.dMag.textContent = `M ${formatMag(quake.mag)}`;
  dom.dMagType.textContent = quake.magType || "";
  dom.dPlace.textContent = quake.place;

  const flags = [];
  if (quake.tsunami) flags.push("Tsunami advisory issued");
  if (quake.alert) flags.push(`PAGER alert: ${quake.alert}`);
  if (quake.kind) flags.push(`Event type: ${quake.kind}`);
  if (flags.length > 0) {
    dom.dFlag.textContent = flags.join(", ");
    dom.dFlag.dataset.level = quake.tsunami ? "red" : quake.alert || "";
    dom.dFlag.hidden = false;
  } else {
    dom.dFlag.hidden = true;
  }

  dom.dTime.textContent = formatClock(quake.time);
  dom.dAgo.textContent = formatAgo(quake.time, state.nowMs);
  dom.dDepth.textContent = formatDepth(quake.depthKm);
  dom.dCoords.textContent = formatCoords(quake.lat, quake.lon);

  if (quake.felt && quake.felt > 0) {
    dom.dFelt.textContent = `${quake.felt.toLocaleString()} reports`;
    dom.dFeltRow.hidden = false;
  } else {
    dom.dFeltRow.hidden = true;
  }

  dom.dStatus.textContent = quake.reviewed ? "Reviewed by seismologist" : "Automatic";
  dom.detail.hidden = false;
}

function renderList() {
  const frag = document.createDocumentFragment();
  const showEmpty = state.status.phase !== "loading" && state.sorted.length === 0;

  dom.list.hidden = showEmpty;
  dom.empty.hidden = !showEmpty;

  if (showEmpty) {
    dom.emptyTitle.textContent = "No earthquakes in this window";
    dom.emptyBody.textContent =
      state.feed === "hour"
        ? "Nothing was recorded by USGS in the past hour."
        : "No events matched this feed window.";
    dom.emptyAction.hidden = state.feed === "day";
    return;
  }

  for (const q of state.sorted) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "row";
    btn.role = "option";
    btn.dataset.id = q.id;
    btn.setAttribute("aria-selected", String(q.id === state.selectedId));

    const magWrap = document.createElement("span");
    magWrap.className = "row-mag";
    const dot = document.createElement("span");
    dot.className = "row-dot";
    dot.dataset.age = ageBucket(q.time, state.nowMs);
    magWrap.appendChild(dot);
    magWrap.appendChild(document.createTextNode(formatMag(q.mag)));

    const body = document.createElement("span");
    body.className = "row-body";
    const place = document.createElement("span");
    place.className = "row-place";
    place.textContent = q.place;
    const sub = document.createElement("span");
    sub.className = "row-sub";
    sub.textContent = q.depthKm !== null && q.depthKm !== undefined ? `${q.depthKm.toFixed(0)} km deep` : "Depth unknown";
    body.appendChild(place);
    body.appendChild(sub);

    const time = document.createElement("span");
    time.className = "row-time";
    time.textContent = formatAgo(q.time, state.nowMs);

    btn.appendChild(magWrap);
    btn.appendChild(body);
    btn.appendChild(time);
    frag.appendChild(btn);
  }

  dom.list.replaceChildren(frag);
}

function selectQuake(id, { scrollIntoView = false } = {}) {
  const validId = id && state.byId.has(id) ? id : null;
  state.selectedId = validId;

  worldMap.setSelected(validId);
  drum.setSelected(validId);
  renderDetail();

  for (const row of dom.list.children) {
    const isSel = row.dataset.id === validId;
    row.setAttribute("aria-selected", String(isSel));
    if (isSel && scrollIntoView) {
      row.scrollIntoView({ block: "nearest" });
    }
  }
}

function applySnapshot(snapshot) {
  if (!snapshot) return;
  state.feed = snapshot.feed;
  state.quakes = snapshot.quakes || [];
  state.byId = new Map(state.quakes.map((q) => [q.id, q]));
  state.nowMs = Date.now();

  if (state.selectedId && !state.byId.has(state.selectedId)) {
    state.selectedId = null;
  }

  syncFeedButtons(state.feed);
  sortQuakes();
  renderHeader();
  renderDetail();
  renderList();

  worldMap.setQuakes(state.quakes, snapshot.newIds, state.nowMs);
  worldMap.setSelected(state.selectedId);
  drum.setData(state.feed, state.quakes, state.nowMs);
  drum.setSelected(state.selectedId);
}

function applyStatus(status) {
  if (!status) return;
  state.status = status;
  if (status.feed && status.feed !== state.feed) {
    state.feed = status.feed;
    syncFeedButtons(state.feed);
  }
  renderHeader();
  renderStatus();
}

function syncFeedButtons(feed) {
  for (const btn of dom.feeds.querySelectorAll("button[data-feed]")) {
    btn.setAttribute("aria-checked", String(btn.dataset.feed === feed));
  }
  syncSegmented(dom.feeds);
}

// ---- Interactions ----------------------------------------------------------

dom.feeds.addEventListener("click", (e) => {
  const btn = e.target.closest("button[data-feed]");
  if (!btn) return;
  const next = btn.dataset.feed;
  if (next === state.feed) return;
  state.feed = next;
  state.selectedId = null;
  syncFeedButtons(next);
  tauriCore?.invoke("set_feed", { feed: next });
});

dom.sorts.addEventListener("click", (e) => {
  const btn = e.target.closest("button[data-sort]");
  if (!btn) return;
  const next = btn.dataset.sort;
  if (next === state.sort) return;
  state.sort = next;
  for (const b of dom.sorts.querySelectorAll("button[data-sort]")) {
    b.setAttribute("aria-checked", String(b.dataset.sort === next));
  }
  syncSegmented(dom.sorts);
  sortQuakes();
  renderList();
});

dom.refresh.addEventListener("click", () => {
  tauriCore?.invoke("refresh_now");
});

dom.noticeAction.addEventListener("click", () => {
  tauriCore?.invoke("refresh_now");
});

dom.emptyAction.addEventListener("click", () => {
  state.feed = "day";
  syncFeedButtons("day");
  tauriCore?.invoke("set_feed", { feed: "day" });
});

dom.dClose.addEventListener("click", () => {
  selectQuake(null);
});

dom.dOpen.addEventListener("click", () => {
  if (!state.selectedId) return;
  tauriCore?.invoke("open_event", { id: state.selectedId });
});

dom.list.addEventListener("click", (e) => {
  const row = e.target.closest(".row");
  if (!row) return;
  selectQuake(row.dataset.id);
});

dom.list.addEventListener("pointerover", (e) => {
  const row = e.target.closest(".row");
  const id = row ? row.dataset.id : null;
  if (id !== state.hoveredId) {
    state.hoveredId = id;
    worldMap.setHovered(id);
    drum.setHovered(id);
  }
});

dom.list.addEventListener("pointerleave", () => {
  if (state.hoveredId !== null) {
    state.hoveredId = null;
    worldMap.setHovered(null);
    drum.setHovered(null);
  }
});

// Keyboard navigation: instant, zero animation (100+/day tier)
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && state.selectedId) {
    selectQuake(null);
    return;
  }
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  if (state.sorted.length === 0) return;

  e.preventDefault();
  const idx = state.selectedId ? state.sorted.findIndex((q) => q.id === state.selectedId) : -1;
  const nextIdx =
    e.key === "ArrowDown"
      ? idx < 0
        ? 0
        : Math.min(state.sorted.length - 1, idx + 1)
      : idx <= 0
        ? 0
        : idx - 1;
  selectQuake(state.sorted[nextIdx].id, { scrollIntoView: true });
});

window.addEventListener("resize", () => {
  syncSegmented(dom.feeds, true);
  syncSegmented(dom.sorts, true);
});

// Keep relative timestamps fresh between polls
setInterval(() => {
  state.nowMs = Date.now();
  renderStatus();
  if (state.quakes.length > 0) {
    renderList();
    renderDetail();
    worldMap.setNow(state.nowMs);
    drum.setNow(state.nowMs);
  }
}, 30_000);

// ---- Boot ------------------------------------------------------------------

async function boot() {
  await document.fonts.ready;
  syncSegmented(dom.feeds, true);
  syncSegmented(dom.sorts, true);

  if (!tauriCore || !tauriEvent) {
    dom.status.textContent = "Run inside Earthquack desktop app";
    return;
  }

  await tauriEvent.listen("quakes", (event) => applySnapshot(event.payload));
  await tauriEvent.listen("feed-status", (event) => applyStatus(event.payload));

  const [mapRaw, current] = await Promise.all([
    tauriCore.invoke("get_map"),
    tauriCore.invoke("get_snapshot"),
  ]);

  const geom = typeof mapRaw === "string" ? JSON.parse(mapRaw) : mapRaw;
  worldMap.setGeometry(geom);

  if (current?.status) applyStatus(current.status);
  if (current?.snapshot) applySnapshot(current.snapshot);
}

boot();
