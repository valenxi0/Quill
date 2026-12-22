// Number and size formats used across Settings.

/** "12.3k" at 10,000 and above; otherwise grouped digits. */
export function compact(n: number): string {
  if (n >= 10_000) {
    const k = n / 1000;
    return `${k >= 100 ? Math.round(k) : k.toFixed(1).replace(/\.0$/, "")}k`;
  }
  return Math.round(n).toLocaleString("en-US");
}

/** "N min" under an hour, "H h M m" otherwise. */
export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} m`;
}

export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} KB`;
  return `${n} B`;
}

/** Noon that day, so no time zone moves it to another. */
const noon = (iso: string) => new Date(`${iso}T12:00:00`);

/** "March 3" from "yyyy-MM-dd". */
export const monthDay = (iso: string) => noon(iso).toLocaleDateString("en-US", { month: "long", day: "numeric" });

/** "Tue" from "yyyy-MM-dd". */
export const weekday = (iso: string) => noon(iso).toLocaleDateString("en-US", { weekday: "short" });

/** The time today, the weekday this past week, and the date before that. */
export function shortWhen(iso: string): string {
  const then = new Date(iso);
  const midnight = new Date().setHours(0, 0, 0, 0);
  if (then.getTime() >= midnight) return then.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const thisWeek = then.getTime() >= midnight - 6 * 86_400_000;
  return then.toLocaleDateString("en-US", thisWeek ? { weekday: "short" } : { month: "short", day: "numeric" });
}
