import { ageBucket, FEED_WINDOW_MS } from "./format.js";

function readPalette() {
  const s = getComputedStyle(document.documentElement);
  const get = (name) => s.getPropertyValue(name).trim();
  return {
    bg: get("--bg-deep"),
    grid: get("--map-grid"),
    border: get("--border"),
    textPrimary: get("--text-primary"),
    textMuted: get("--text-muted"),
    hour: get("--quake-hour"),
    day: get("--quake-day"),
    older: get("--quake-older"),
  };
}

const PAD_L = 16;
const PAD_R = 16;

export class SeismogramDrum {
  constructor(canvas, callbacks) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.callbacks = callbacks;

    this.feed = "day";
    this.quakes = [];
    this.nowMs = Date.now();
    this.selectedId = null;
    this.hoveredId = null;

    this.width = 0;
    this.height = 0;
    this.dpr = 1;
    this.palette = readPalette();

    this.bindEvents();
    this.resize();
  }

  bindEvents() {
    const ro = new ResizeObserver(() => {
      this.resize();
      this.render();
    });
    ro.observe(this.canvas.parentElement);

    const scheme = window.matchMedia("(prefers-color-scheme: light)");
    scheme.addEventListener("change", () => {
      this.palette = readPalette();
      this.render();
    });

    this.canvas.addEventListener("pointermove", (e) => {
      const hit = this.hitTest(e.offsetX);
      const nextId = hit ? hit.id : null;
      if (nextId !== this.hoveredId) {
        this.hoveredId = nextId;
        this.callbacks.onHover(hit);
        this.render();
      }
    });

    this.canvas.addEventListener("pointerleave", () => {
      if (this.hoveredId !== null) {
        this.hoveredId = null;
        this.callbacks.onHover(null);
        this.render();
      }
    });

    this.canvas.addEventListener("click", (e) => {
      const hit = this.hitTest(e.offsetX);
      this.callbacks.onSelect(hit ? hit.id : null);
    });
  }

  setData(feed, quakes, nowMs) {
    this.feed = feed;
    this.quakes = quakes;
    this.nowMs = nowMs;
    this.render();
  }

  setSelected(id) {
    if (this.selectedId === id) return;
    this.selectedId = id;
    this.render();
  }

  setHovered(id) {
    if (this.hoveredId === id) return;
    this.hoveredId = id;
    this.render();
  }

  setNow(nowMs) {
    this.nowMs = nowMs;
    this.render();
  }

  resize() {
    const parent = this.canvas.parentElement;
    if (!parent) return;
    this.width = parent.clientWidth;
    this.height = parent.clientHeight;
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.canvas.width = Math.max(1, Math.round(this.width * this.dpr));
    this.canvas.height = Math.max(1, Math.round(this.height * this.dpr));
  }

  windowBounds() {
    const span = FEED_WINDOW_MS[this.feed] || FEED_WINDOW_MS.day;
    const end = this.nowMs;
    const start = end - span;
    return { start, end, span };
  }

  xForTime(timeMs, start, span) {
    const plotW = Math.max(1, this.width - PAD_L - PAD_R);
    const t = Math.max(0, Math.min(1, (timeMs - start) / span));
    return PAD_L + t * plotW;
  }

  hitTest(px) {
    if (this.quakes.length === 0) return null;
    const { start, span } = this.windowBounds();
    let best = null;
    let bestScore = Infinity;

    for (const q of this.quakes) {
      const x = this.xForTime(q.time, start, span);
      const dist = Math.abs(px - x);
      if (dist <= 7) {
        // Prefer closer, tie-break by stronger magnitude
        const score = dist - q.mag * 0.25;
        if (score < bestScore) {
          bestScore = score;
          best = q;
        }
      }
    }
    return best;
  }

  colorFor(q) {
    const b = ageBucket(q.time, this.nowMs);
    if (b === "hour") return this.palette.hour;
    if (b === "day") return this.palette.day;
    return this.palette.older;
  }

  render() {
    const ctx = this.ctx;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.clearRect(0, 0, this.width, this.height);

    const midY = Math.round(this.height * 0.48) + 0.5;
    const maxAmp = Math.max(10, this.height * 0.34);
    const plotW = Math.max(1, this.width - PAD_L - PAD_R);

    // Subtle vertical time divisions
    const divisions = 6;
    ctx.strokeStyle = this.palette.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let i = 0; i <= divisions; i++) {
      const x = Math.round(PAD_L + (plotW * i) / divisions) + 0.5;
      ctx.moveTo(x, 8);
      ctx.lineTo(x, this.height - 20);
    }
    ctx.stroke();

    // Baseline trace
    ctx.strokeStyle = this.palette.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(PAD_L, midY);
    ctx.lineTo(this.width - PAD_R, midY);
    ctx.stroke();

    // Quake needles
    const { start, span } = this.windowBounds();
    let activeQuake = null;

    for (const q of this.quakes) {
      if (q.id === this.selectedId || q.id === this.hoveredId) {
        if (q.id === this.selectedId || !activeQuake) activeQuake = q;
      }
      const x = this.xForTime(q.time, start, span);
      const norm = Math.max(0.08, Math.min(1, (Math.max(0, q.mag) / 7.5) ** 1.25));
      const amp = norm * maxAmp;

      ctx.strokeStyle = this.colorFor(q);
      ctx.globalAlpha = q.mag >= 4.5 ? 0.92 : 0.68;
      ctx.lineWidth = q.mag >= 5.0 ? 1.75 : 1.1;
      ctx.beginPath();
      ctx.moveTo(x, midY - amp);
      ctx.lineTo(x, midY + amp * 0.85);
      ctx.stroke();
    }

    ctx.globalAlpha = 1;

    // Highlight active (selected or hovered) needle
    if (activeQuake) {
      const x = this.xForTime(activeQuake.time, start, span);
      const norm = Math.max(0.14, Math.min(1, (Math.max(0, activeQuake.mag) / 7.5) ** 1.25));
      const amp = Math.max(8, norm * maxAmp);

      ctx.strokeStyle = this.palette.textPrimary;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(x, midY - amp - 3);
      ctx.lineTo(x, midY + amp * 0.85 + 3);
      ctx.stroke();
    }

    // Time axis labels
    const startLabel =
      this.feed === "hour"
        ? "60m ago"
        : this.feed === "day"
          ? "24h ago"
          : this.feed === "week"
            ? "7d ago"
            : "30d ago";

    ctx.font = '11px "IBM Plex Mono", monospace';
    ctx.fillStyle = this.palette.textMuted;
    ctx.textBaseline = "bottom";

    ctx.textAlign = "left";
    ctx.fillText(startLabel, PAD_L, this.height - 5);

    ctx.textAlign = "center";
    ctx.fillText("Seismogram", PAD_L + plotW / 2, this.height - 5);

    ctx.textAlign = "right";
    ctx.fillText("Now", this.width - PAD_R, this.height - 5);
  }
}
