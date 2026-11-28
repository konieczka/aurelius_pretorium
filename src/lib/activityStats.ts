// Activity view math: what `activity_stats` returns -> what the Usage page's Activity section shows.
import { rangeStart } from "./usageStats";

export type Span = { kind: "agent" | "asking" | "present" | "focus"; tab: string; key: string; dir: string; start: number; end: number };
export type Minute = { minute: number; keys: number; active: boolean; peak: number };
export type Day = { day: string; active: number; peak: number; agent: number };
export type Stats = { spans: Span[]; minutes: Minute[]; days: Day[]; record: [number, number] | null; longest: [number, number] | null };

const MIN = 60_000;
const DAY = 86_400_000;

/** Merge spans into non-overlapping [start, end) intervals, clipped to [from, to). */
function union(spans: Span[], from: number, to: number): [number, number][] {
  const out: [number, number][] = [];
  for (const s of spans.map((s) => [Math.max(s.start, from), Math.min(s.end, to)] as [number, number]).filter(([a, b]) => b > a).sort((x, y) => x[0] - y[0])) {
    const last = out[out.length - 1];
    if (last && s[0] <= last[1]) last[1] = Math.max(last[1], s[1]);
    else out.push(s);
  }
  return out;
}
const total = (iv: [number, number][]) => iv.reduce((n, [a, b]) => n + b - a, 0);
/** How much of [a, b) falls outside `iv` (sorted, non-overlapping). */
function outside(a: number, b: number, iv: [number, number][]) {
  let inside = 0;
  for (const [x, y] of iv) inside += Math.max(0, Math.min(b, y) - Math.max(a, x));
  return b - a - inside;
}
const base = (p: string) => p.slice(p.lastIndexOf("/") + 1) || p;

export type Summary = {
  you: number; // ms you were active
  agents: number; // ms agents worked, summed over agents
  sessions: number; // agent tabs that worked
  leverage: number | null; // agents / you, once you were active 15 minutes
  waited: number; // ms agents waited on you while you were away
  peak: number; // most agents at once in the range
  focus: { name: string; path: string; ms: number }[]; // most first; "Other" last
};

export function summarize(s: Stats, days: number, now = Date.now()): Summary {
  const from = rangeStart(days, now);
  const of = (k: Span["kind"]) => s.spans.filter((x) => x.kind === k);
  const present = union(of("present"), from, now);
  const you = total(present);
  const working = of("agent").map((x) => [Math.max(x.start, from), Math.min(x.end, now), x.tab] as const).filter(([a, b]) => b > a);
  const agents = working.reduce((n, [a, b]) => n + b - a, 0);
  let waited = 0;
  for (const x of of("asking")) {
    const a = Math.max(x.start, from), b = Math.min(x.end, now);
    if (b > a) waited += outside(a, b, present);
  }
  const byFolder = new Map<string, number>();
  for (const x of of("focus")) {
    const ms = Math.min(x.end, now) - Math.max(x.start, from);
    if (ms > 0) byFolder.set(x.key, (byFolder.get(x.key) ?? 0) + ms);
  }
  const sorted = [...byFolder].filter(([, ms]) => ms >= MIN).sort((a, b) => b[1] - a[1]);
  const focus = sorted.slice(0, 5).map(([path, ms]) => ({ name: base(path), path, ms }));
  const rest = sorted.slice(5).reduce((n, [, ms]) => n + ms, 0);
  if (rest) focus.push({ name: "Other", path: "", ms: rest });
  return {
    you,
    agents,
    sessions: new Set(working.map(([, , tab]) => tab)).size,
    leverage: you >= 15 * MIN ? agents / you : null, // a few minutes of yours make a meaningless ratio
    waited,
    peak: s.minutes.reduce((n, m) => (m.minute >= from ? Math.max(n, m.peak) : n), 0),
    focus,
  };
}

export type Lane = { tab: string; name: string; spans: { start: number; end: number; asking: boolean }[] };
export type Timeline = { from: number; to: number; you: [number, number][]; lanes: Lane[]; conc: { minute: number; peak: number }[] };

/** Today from the first thing recorded (on the hour) to now: you, one lane per agent tab, and agents at once each minute. */
export function today(s: Stats, now = Date.now()): Timeline | null {
  const midnight = rangeStart(1, now);
  const spans = s.spans.filter((x) => x.end > midnight && x.end > x.start && x.kind !== "focus");
  if (!spans.length) return null;
  const first = Math.max(midnight, Math.min(...spans.map((x) => x.start)));
  const from = new Date(first).setMinutes(0, 0, 0);
  const lanes = new Map<string, Lane>();
  for (const x of spans) {
    if (x.kind !== "agent" && x.kind !== "asking") continue;
    const l = lanes.get(x.tab) ?? lanes.set(x.tab, { tab: x.tab, name: `${x.key} · ${base(x.dir)}`, spans: [] }).get(x.tab)!;
    l.spans.push({ start: Math.max(x.start, from), end: Math.min(x.end, now), asking: x.kind === "asking" });
  }
  return {
    from,
    to: now,
    you: union(spans.filter((x) => x.kind === "present"), from, now),
    lanes: [...lanes.values()].sort((a, b) => a.spans[0].start - b.spans[0].start),
    conc: s.minutes.filter((m) => m.minute >= from).map((m) => ({ minute: m.minute, peak: m.peak })),
  };
}

/** 7 days (Mon first) x 24 hours: average active minutes per hour over the 4 weeks before now, for you or the agents. */
export function heatmap(s: Stats, who: "you" | "agents", now = Date.now()): number[][] {
  const from = rangeStart(28, now);
  const grid = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
  const add = (t: number, ms: number) => {
    const d = new Date(t);
    grid[(d.getDay() + 6) % 7][d.getHours()] += ms / MIN / 4;
  };
  if (who === "you") {
    for (const m of s.minutes) if (m.active && m.minute >= from) add(m.minute, MIN);
  } else {
    for (const x of s.spans) {
      if (x.kind !== "agent") continue;
      // Walk it minute by minute, so a long stretch lands in each hour it covers.
      for (let t = Math.max(x.start, from); t < x.end; t += MIN) add(t, Math.min(MIN, x.end - t));
    }
  }
  return grid;
}

export type Bests = {
  record: { count: number; at: number } | null;
  streak: number; // days in a row you were active, up to today (or yesterday, if today has nothing yet)
  bestStreak: number;
  longest: { ms: number; at: number } | null; // your longest active stretch
  mostAgent: { ms: number; day: string } | null; // the day agents worked longest
};

const dayNum = (d: string) => Date.UTC(+d.slice(0, 4), +d.slice(5, 7) - 1, +d.slice(8, 10)) / DAY;
const localDay = (t: number) => {
  const d = new Date(t);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

export function bests(s: Stats, now = Date.now()): Bests {
  const active = s.days.filter((d) => d.active > 0).map((d) => dayNum(d.day));
  let best = 0, run = 0, prev = NaN;
  for (const n of active) {
    run = n === prev + 1 ? run + 1 : 1;
    best = Math.max(best, run);
    prev = n;
  }
  const t = dayNum(localDay(now));
  const streak = prev === t || prev === t - 1 ? run : 0;
  const most = s.days.reduce<Day | null>((m, d) => (d.agent > (m?.agent ?? 0) ? d : m), null);
  return {
    record: s.record ? { count: s.record[0], at: s.record[1] } : null,
    streak,
    bestStreak: best,
    longest: s.longest ? { ms: s.longest[1] - s.longest[0], at: s.longest[0] } : null,
    mostAgent: most ? { ms: most.agent, day: most.day } : null,
  };
}

/** 1h 05m, 12m, 0m. */
export function fmtDur(ms: number) {
  const m = Math.round(ms / MIN);
  return m >= 60 ? `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m` : `${m}m`;
}
