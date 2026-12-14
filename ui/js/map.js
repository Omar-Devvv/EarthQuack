import { ageBucket, magRadius } from "./format.js";

const RIPPLE_DURATION_MS = 1200;

function readPalette() {
  const s = getComputedStyle(document.documentElement);
  const get = (name) => s.getPropertyValue(name).trim();
  return {
    ocean: get("--map-ocean"),
    land: get("--map-land"),
    coast: get("--map-coast"),
    grid: get("--map-grid"),
    outline: get("--map-outline"),
    textPrimary: get("--text-primary"),
    textMuted: get("--text-muted"),
    hour: get("--quake-hour"),
    day: get("--quake-day"),
    older: get("--quake-older"),
    accent: get("--accent"),
  };
}

function easeOutCubic(t) {
  return 1 - Math.pow(1 - t, 3);
}

export class WorldMap {
  constructor(canvas, legendCanvas, callbacks) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.legendCanvas = legendCanvas;
    this.callbacks = callbacks;

    this.baseCanvas = document.createElement("canvas");
    this.baseCtx = this.baseCanvas.getContext("2d");

    this.geom = null;
    this.quakes = [];
    this.drawOrder = [];
    this.nowMs = Date.now();
    this.selectedId = null;
    this.hoveredId = null;

    this.width = 0;
    this.height = 0;
    this.dpr = 1;
    this.rect = { x: 0, y: 0, w: 0, h: 0 };

    this.palette = readPalette();
    this.ripples = [];
    this.rafId = null;
    this.reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

    this.bindEvents();
    this.resize();
    this.drawLegend();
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
      this.rebuildBase();
      this.drawLegend();
      this.render();
    });

    this.canvas.addEventListener("pointermove", (e) => {
      const hit = this.hitTest(e.offsetX, e.offsetY);
      const nextId = hit ? hit.id : null;
      this.canvas.classList.toggle("is-pointer", Boolean(hit));
      if (nextId !== this.hoveredId) {
        this.hoveredId = nextId;
        this.callbacks.onHover(hit, e.offsetX, e.offsetY);
        this.render();
      } else if (hit) {
        this.callbacks.onHoverMove(hit, e.offsetX, e.offsetY);
      }
    });

    this.canvas.addEventListener("pointerleave", () => {
      this.canvas.classList.remove("is-pointer");
      if (this.hoveredId !== null) {
        this.hoveredId = null;
        this.callbacks.onHover(null, 0, 0);
        this.render();
      }
    });

    this.canvas.addEventListener("click", (e) => {
      const hit = this.hitTest(e.offsetX, e.offsetY);
      this.callbacks.onSelect(hit ? hit.id : null);
    });
  }

  setGeometry(geom) {
    this.geom = geom;
    this.computeRect();
    this.rebuildBase();
    this.render();
  }

  setQuakes(quakes, newIds, nowMs) {
    this.quakes = quakes;
    this.nowMs = nowMs;
    // Draw smaller/older quakes first so stronger and fresher ones sit on top.
    this.drawOrder = [...quakes].sort((a, b) => a.mag - b.mag || a.time - b.time);

    if (newIds && newIds.length > 0 && !this.reduceMotion.matches) {
      const newSet = new Set(newIds);
      const start = performance.now();
      for (const q of quakes) {
        if (newSet.has(q.id)) {
          this.ripples.push({ x: q.x, y: q.y, mag: q.mag, start });
        }
      }
      this.scheduleFrame();
    } else {
      this.render();
    }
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
    this.baseCanvas.width = this.canvas.width;
    this.baseCanvas.height = this.canvas.height;

    this.computeRect();
    this.rebuildBase();
  }

  computeRect() {
    const aspect = this.geom ? this.geom.aspect : 1.92;
    const padX = 24;
    const padTop = 16;
    const padBottom = 56;
    const availW = Math.max(100, this.width - padX * 2);
    const availH = Math.max(100, this.height - padTop - padBottom);

    let w = availW;
    let h = w / aspect;
    if (h > availH) {
      h = availH;
      w = h * aspect;
    }
    this.rect = {
      x: (this.width - w) / 2,
      y: padTop + (availH - h) / 2,
      w,
      h,
    };
  }

  toScreen(ux, uy) {
    return [this.rect.x + ux * this.rect.w, this.rect.y + uy * this.rect.h];
  }

  rebuildBase() {
    const ctx = this.baseCtx;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.clearRect(0, 0, this.width, this.height);

    if (!this.geom) return;

    const { x, y, w, h } = this.rect;
    const traceFlat = (flat, close) => {
      if (flat.length < 4) return;
      ctx.moveTo(x + flat[0] * w, y + flat[1] * h);
      for (let i = 2; i < flat.length; i += 2) {
        ctx.lineTo(x + flat[i] * w, y + flat[i + 1] * h);
      }
      if (close) ctx.closePath();
    };

    // Clip to the Natural Earth projection outline
    ctx.save();
    ctx.beginPath();
    traceFlat(this.geom.outline, true);
    ctx.clip();

    // Graticule lines
    ctx.beginPath();
    for (const line of this.geom.graticule) {
      traceFlat(line, false);
    }
    ctx.strokeStyle = this.palette.grid;
    ctx.lineWidth = 1;
    ctx.stroke();

    // Land polygons (fill first, then stroke skipping antimeridian wrap jumps)
    ctx.beginPath();
    for (const ring of this.geom.land) {
      traceFlat(ring, true);
    }
    ctx.fillStyle = this.palette.land;
    ctx.fill();

    ctx.beginPath();
    for (const ring of this.geom.land) {
      if (ring.length < 4) continue;
      ctx.moveTo(x + ring[0] * w, y + ring[1] * h);
      for (let i = 2; i < ring.length; i += 2) {
        if (Math.abs(ring[i] - ring[i - 2]) > 0.5) {
          ctx.moveTo(x + ring[i] * w, y + ring[i + 1] * h);
        } else {
          ctx.lineTo(x + ring[i] * w, y + ring[i + 1] * h);
        }
      }
      if (Math.abs(ring[0] - ring[ring.length - 2]) <= 0.5) {
        ctx.lineTo(x + ring[0] * w, y + ring[1] * h);
      }
    }
    ctx.strokeStyle = this.palette.coast;
    ctx.lineWidth = 0.8;
    ctx.stroke();

    ctx.restore();

    // Crisp outer boundary of the projection
    ctx.beginPath();
    traceFlat(this.geom.outline, true);
    ctx.strokeStyle = this.palette.outline;
    ctx.lineWidth = 1;
    ctx.stroke();
  }

  colorFor(quake) {
    const bucket = ageBucket(quake.time, this.nowMs);
    if (bucket === "hour") return this.palette.hour;
    if (bucket === "day") return this.palette.day;
    return this.palette.older;
  }

  hitTest(px, py) {
    for (let i = this.drawOrder.length - 1; i >= 0; i--) {
      const q = this.drawOrder[i];
      const [sx, sy] = this.toScreen(q.x, q.y);
      const r = Math.max(9, magRadius(q.mag) + 3);
      const dx = px - sx;
      const dy = py - sy;
      if (dx * dx + dy * dy <= r * r) {
        return q;
      }
    }
    return null;
  }

  scheduleFrame() {
    if (this.rafId !== null) return;
    const tick = (now) => {
      this.rafId = null;
      this.ripples = this.ripples.filter((r) => now - r.start < RIPPLE_DURATION_MS);
      this.render(now);
      if (this.ripples.length > 0) {
        this.rafId = requestAnimationFrame(tick);
      }
    };
    this.rafId = requestAnimationFrame(tick);
  }

  render(frameTime = performance.now()) {
    const ctx = this.ctx;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    ctx.drawImage(this.baseCanvas, 0, 0);

    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);

    // One-shot arrival ripples for newly polled quakes
    for (const r of this.ripples) {
      const t = Math.min(1, Math.max(0, (frameTime - r.start) / RIPPLE_DURATION_MS));
      const [sx, sy] = this.toScreen(r.x, r.y);
      const baseR = magRadius(r.mag);
      const radius = baseR + easeOutCubic(t) * (18 + baseR * 1.4);
      ctx.beginPath();
      ctx.arc(sx, sy, radius, 0, Math.PI * 2);
      ctx.strokeStyle = this.palette.hour;
      ctx.globalAlpha = (1 - t) * 0.75;
      ctx.lineWidth = 1.5;
      ctx.stroke();
    }
    ctx.globalAlpha = 1;

    // Earthquake circles
    let selectedQuake = null;
    let hoveredQuake = null;

    for (const q of this.drawOrder) {
      if (q.id === this.selectedId) selectedQuake = q;
      if (q.id === this.hoveredId) hoveredQuake = q;

      const [sx, sy] = this.toScreen(q.x, q.y);
      const r = magRadius(q.mag);
      const color = this.colorFor(q);

      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.fillStyle = color;
      ctx.globalAlpha = q.mag >= 4.5 ? 0.34 : 0.28;
      ctx.fill();

      ctx.globalAlpha = q.mag >= 4.5 ? 0.95 : 0.8;
      ctx.lineWidth = q.mag >= 5.0 ? 1.5 : 1;
      ctx.strokeStyle = color;
      ctx.stroke();
    }

    ctx.globalAlpha = 1;

    // Hover ring
    if (hoveredQuake && hoveredQuake.id !== this.selectedId) {
      const [sx, sy] = this.toScreen(hoveredQuake.x, hoveredQuake.y);
      const r = magRadius(hoveredQuake.mag) + 3.5;
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.strokeStyle = this.palette.textPrimary;
      ctx.globalAlpha = 0.7;
      ctx.lineWidth = 1.25;
      ctx.stroke();
      ctx.globalAlpha = 1;
    }

    // Selected quake marker: crisp ring + short observatory crosshair ticks
    if (selectedQuake) {
      const [sx, sy] = this.toScreen(selectedQuake.x, selectedQuake.y);
      const r = magRadius(selectedQuake.mag) + 4.5;
      const tick = 5;

      ctx.strokeStyle = this.palette.textPrimary;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.moveTo(sx - r - tick, sy);
      ctx.lineTo(sx - r - 1.5, sy);
      ctx.moveTo(sx + r + 1.5, sy);
      ctx.lineTo(sx + r + tick, sy);
      ctx.moveTo(sx, sy - r - tick);
      ctx.lineTo(sx, sy - r - 1.5);
      ctx.moveTo(sx, sy + r + 1.5);
      ctx.lineTo(sx, sy + r + tick);
      ctx.stroke();
    }
  }

  drawLegend() {
    if (!this.legendCanvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = 132;
    const h = 40;
    this.legendCanvas.width = w * dpr;
    this.legendCanvas.height = h * dpr;
    const ctx = this.legendCanvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const samples = [
      { mag: 2, x: 16 },
      { mag: 4, x: 56 },
      { mag: 6, x: 108 },
    ];
    const baseline = 26;

    ctx.font = '11px "IBM Plex Mono", monospace';
    ctx.textAlign = "center";
    ctx.textBaseline = "top";

    for (const s of samples) {
      const r = magRadius(s.mag);
      ctx.beginPath();
      ctx.arc(s.x, baseline - r, r, 0, Math.PI * 2);
      ctx.fillStyle = this.palette.textMuted;
      ctx.globalAlpha = 0.22;
      ctx.fill();
      ctx.globalAlpha = 0.85;
      ctx.strokeStyle = this.palette.textMuted;
      ctx.lineWidth = 1;
      ctx.stroke();

      ctx.globalAlpha = 1;
      ctx.fillStyle = this.palette.textMuted;
      ctx.fillText(`M${s.mag}`, s.x, 28);
    }
  }
}
