// How times, sizes and addresses are written out. Nothing here knows about Nuxt, so that the tests
// can run it as it is.

const DAY = 24 * 60 * 60 * 1000;

function startOfDay(time: number): number {
  const date = new Date(time);
  date.setHours(0, 0, 0, 0);
  return date.getTime();
}

/** A moment as a list shows it: the time for today, then ever less as it gets older. */
export function listTime(seconds: number, locale: string, now = Date.now()): string {
  const time = seconds * 1000;
  const date = new Date(time);
  if (time >= startOfDay(now)) {
    return new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit', hour12: false }).format(date);
  }
  if (time >= startOfDay(now) - 6 * DAY) {
    return new Intl.DateTimeFormat(locale, { weekday: 'short' }).format(date);
  }
  if (date.getFullYear() === new Date(now).getFullYear()) {
    return new Intl.DateTimeFormat(locale, { month: 'numeric', day: 'numeric' }).format(date);
  }
  return new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'numeric', day: 'numeric' }).format(date);
}

/** A moment in full. */
export function fullTime(seconds: number, locale: string): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'medium', hour12: false }).format(
    new Date(seconds * 1000)
  );
}

/** A moment as a sentence names it: the day and the time, without the year. */
export function shortDateTime(seconds: number, locale: string): string {
  return new Intl.DateTimeFormat(locale, {
    month: 'numeric',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false
  }).format(new Date(seconds * 1000));
}

/** A day, without the time. */
export function dayOf(seconds: number, locale: string): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: 'medium' }).format(new Date(seconds * 1000));
}

/** A file's size, in the unit that keeps the number short. */
export function formatBytes(bytes: number, locale: string): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${new Intl.NumberFormat(locale, { maximumFractionDigits: digits }).format(value)} ${units[unit]}`;
}

/** A server's address without what every address has: `ntfy.sh` for `https://ntfy.sh`. */
export function hostOf(url: string): string {
  try {
    const { host, pathname } = new URL(url);
    return host + (pathname === '/' ? '' : pathname);
  } catch {
    return url;
  }
}

/** The first moment of today, in Unix seconds. */
export function todayStart(now = Date.now()): number {
  return Math.floor(startOfDay(now) / 1000);
}
