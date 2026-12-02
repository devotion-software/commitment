/** Compact relative time for a unix-seconds timestamp: `5m ago`, `3d ago`. */
export function relTime(epochSeconds: number, now = Date.now()): string {
  const secs = Math.floor(now / 1000) - epochSeconds;
  if (secs < 60) return 'just now';
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  if (days < 30) return `${days}d ago`;
  const months = Math.floor(days / 30);
  if (months < 12) return `${months}mo ago`;
  return `${Math.floor(months / 12)}y ago`;
}

/** A short clock-style time: `10:42` today, `3 Dec` this year, else
 *  `3 Dec 2025`. */
export function shortTime(epochSeconds: number, now = new Date()): string {
  const d = new Date(epochSeconds * 1000);
  if (d.toDateString() === now.toDateString()) {
    return d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  }
  const sameYear = d.getFullYear() === now.getFullYear();
  return d.toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    ...(sameYear ? {} : { year: 'numeric' }),
  });
}

/** History's "when" column: `10:42` today, `Yesterday`, a weekday within
 *  the week (`Mon`), else a short date. */
export function historyTime(epochSeconds: number, now = new Date()): string {
  const d = new Date(epochSeconds * 1000);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(now) - day(d)) / 86_400_000);
  if (days <= 0) return shortTime(epochSeconds, now);
  if (days === 1) return 'Yesterday';
  if (days < 7) return d.toLocaleDateString(undefined, { weekday: 'short' });
  return shortTime(epochSeconds, now);
}

/** Exact local date and time for a tooltip: `DD/MM/YYYY HH:mm`. */
export function fullTime(epochSeconds: number): string {
  const d = new Date(epochSeconds * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
