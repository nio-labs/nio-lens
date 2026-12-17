/**
 * Formats an epoch-second timestamp into a compact relative label for sidebar history.
 */
export function formatRelativeTime(epochSecs: number, nowSecs = Math.floor(Date.now() / 1000)): string {
  if (!epochSecs || epochSecs <= 0) return "";
  const diff = Math.max(0, nowSecs - epochSecs);
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 172800) return "yesterday";
  const date = new Date(epochSecs * 1000);
  return date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/**
 * Formats an epoch-second timestamp into a short time-of-day (plus date if not today).
 */
export function formatMessageTime(epochSecs: number, nowMs = Date.now()): string {
  if (!epochSecs || epochSecs <= 0) return "";
  const date = new Date(epochSecs * 1000);
  const now = new Date(nowMs);
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  const time = date.toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
  });
  if (sameDay) return time;
  const day = date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  return `${day}, ${time}`;
}

/**
 * Formats an epoch-second timestamp into a full local date-time string for headers/tooltips.
 */
export function formatFullTimestamp(epochSecs: number): string {
  if (!epochSecs || epochSecs <= 0) return "";
  return new Date(epochSecs * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
