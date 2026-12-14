// Formatting and scale helpers shared by the map, drum and sidebar.

const HOUR_MS = 3_600_000;
const DAY_MS = 86_400_000;

export const FEED_SCOPE = {
  hour: "All magnitudes, past hour",
  day: "All magnitudes, past 24 hours",
  week: "M 2.5 and above, past 7 days",
  month: "M 4.5 and above, past 30 days",
};

export const FEED_WINDOW_MS = {
  hour: HOUR_MS,
  day: DAY_MS,
  week: 7 * DAY_MS,
  month: 30 * DAY_MS,
};

/**
 * Circle radius in CSS pixels from magnitude.
 * Exponential curve so M 6.0 clearly dominates M 2.0 without swallowing the map.
 */
export function magRadius(mag) {
  const clamped = Math.max(0, Math.min(9.5, mag));
  return 2.6 + Math.pow(1.48, clamped) * 0.72;
}

export function ageBucket(timeMs, nowMs) {
  const age = Math.max(0, nowMs - timeMs);
  if (age <= HOUR_MS) return "hour";
  if (age <= DAY_MS) return "day";
  return "older";
}

export function formatMag(mag) {
  return Number.isFinite(mag) ? mag.toFixed(1) : "—";
}

export function formatDepth(depthKm) {
  if (depthKm === null || depthKm === undefined || !Number.isFinite(depthKm)) {
    return "Unknown";
  }
  return `${depthKm.toFixed(1)} km`;
}

export function formatCoords(lat, lon) {
  const ns = lat >= 0 ? "N" : "S";
  const ew = lon >= 0 ? "E" : "W";
  return `${Math.abs(lat).toFixed(2)}° ${ns}, ${Math.abs(lon).toFixed(2)}° ${ew}`;
}

export function formatAgo(timeMs, nowMs) {
  const diff = Math.max(0, nowMs - timeMs);
  const mins = Math.floor(diff / 60_000);
  if (mins < 1) return "Just now";
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}

const timeFmt = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

export function formatClock(timeMs) {
  return timeFmt.format(new Date(timeMs));
}
