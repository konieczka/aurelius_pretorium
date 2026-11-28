import { expect, test } from "bun:test";
import { bests, fmtDur, heatmap, summarize, today, type Span, type Stats } from "./activityStats";

const at = (day: number, hour: number, min = 0) => new Date(2026, 10, day, hour, min).getTime(); // local time
const now = at(29, 18);
const span = (kind: Span["kind"], start: number, end: number, tab = "", key = "claude", dir = "/dev/app"): Span => ({ kind, tab, key, dir, start, end });
const stats = (p: Partial<Stats>): Stats => ({ spans: [], minutes: [], days: [], record: null, longest: null, ...p });

test("today's totals: overlapping presence merges, waiting counts only while you were away", () => {
  const s = stats({
    spans: [
      span("present", at(29, 9), at(29, 10)),
      span("present", at(29, 9, 30), at(29, 11)), // overlaps the first
      span("agent", at(29, 9), at(29, 12), "t1"),
      span("agent", at(29, 10), at(29, 13), "t2"),
      span("asking", at(29, 10, 50), at(29, 11, 20), "t1"), // 10 min while you were there, 20 away
      span("focus", at(29, 9), at(29, 10), "", "/dev/app"),
      span("focus", at(29, 10), at(29, 10, 30), "", "/dev/api"),
      span("agent", at(27, 9), at(27, 12), "old"), // before today
    ],
    minutes: [{ minute: at(29, 10), keys: 4, active: true, peak: 2 }, { minute: at(27, 10), keys: 0, active: false, peak: 5 }],
  });
  const t = summarize(s, 1, now);
  expect(t.you).toBe(2 * 3600_000);
  expect(t.agents).toBe(6 * 3600_000);
  expect(t.sessions).toBe(2);
  expect(t.leverage).toBe(3);
  expect(t.waited).toBe(20 * 60_000);
  expect(t.peak).toBe(2);
  expect(t.focus.map((f) => [f.name, f.ms])).toEqual([["app", 3600_000], ["api", 1800_000]]);
  expect(summarize(s, 7, now).peak).toBe(5);
});

test("the timeline starts on the hour of the first thing today, one lane per agent tab", () => {
  const s = stats({ spans: [span("agent", at(29, 9, 40), at(29, 10), "t1"), span("asking", at(29, 10), at(29, 10, 5), "t1"), span("present", at(29, 9, 45), at(29, 11))] });
  const tl = today(s, now)!;
  expect(tl.from).toBe(at(29, 9));
  expect(tl.lanes).toHaveLength(1);
  expect(tl.lanes[0].name).toBe("claude · app");
  expect(tl.lanes[0].spans.map((x) => x.asking)).toEqual([false, true]);
  expect(today(stats({}), now)).toBeNull();
});

test("streaks count days in a row up to today or yesterday; bests pick the top day", () => {
  const day = (d: string, active: number, agent = 0) => ({ day: d, active, peak: 0, agent });
  const s = stats({ days: [day("2026-11-20", 30), day("2026-11-21", 10, 9e6), day("2026-11-22", 5), day("2026-11-27", 3), day("2026-11-28", 40, 2e6)], record: [6, at(27, 14)], longest: [at(18, 9), at(18, 10, 48)] });
  const b = bests(s, now);
  expect(b.streak).toBe(2); // 27th and 28th; nothing yet today
  expect(b.bestStreak).toBe(3);
  expect(b.mostAgent).toEqual({ ms: 9e6, day: "2026-11-21" });
  expect(b.record).toEqual({ count: 6, at: at(27, 14) });
  expect(fmtDur(b.longest!.ms)).toBe("1h 48m");
  expect(bests(stats({ days: [day("2026-11-25", 9)] }), now).streak).toBe(0);
});

test("the heatmap averages over 4 weeks, Monday first", () => {
  const mon = at(23, 10); // Nov 23, 2026 is a Monday
  const g = heatmap(stats({ minutes: [{ minute: mon, keys: 0, active: true, peak: 0 }] }), "you", now);
  expect(g[0][10]).toBe(0.25);
  const a = heatmap(stats({ spans: [span("agent", at(23, 10, 30), at(23, 11, 30), "t")] }), "agents", now);
  expect([a[0][10], a[0][11]]).toEqual([7.5, 7.5]);
});
