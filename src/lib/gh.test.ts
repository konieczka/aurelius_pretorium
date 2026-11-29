import { expect, test } from "bun:test";
import { checkOutcome, labelInk, runIdOf, syncLine, writable, type GhView } from "./gh";

const view = (v: Partial<GhView>): GhView => ({ state: "live", message: "", remote: { name: "origin", host: "github.com", slug: "o/r" }, data: null, fetchedAt: 0, limitedUntil: 0, ...v });

test("the sync line says how fresh GitHub's side is, and what to do when it can't be", () => {
  expect(syncLine(view({ fetchedAt: 1_000 }), 5_000)).toEqual({ tone: "ok", text: "o/r · up to date" });
  expect(syncLine(view({ fetchedAt: 0 }), 600_000).tone).toBe("ok");
  expect(syncLine(view({ state: "noauth" })).tone).toBe("bad");
  expect(syncLine(view({ state: "stale", message: "offline" })).text).toContain("offline");
  expect(syncLine(view({ remote: { name: "o", host: "gh.acme.com", slug: "t/a" } }), 0).text.startsWith("gh.acme.com/t/a")).toBe(true);
  expect(syncLine(null).tone).toBe("warn");
  const reset = new Date(2026, 0, 1, 14, 30).getTime();
  expect(syncLine(view({ state: "limited", limitedUntil: reset }), reset - 60_000).text).toContain("until");
  expect(syncLine(view({ state: "limited", limitedUntil: reset }), reset + 1).text).not.toContain("until");
});

test("GitHub is written to only while it's reachable and signed in", () => {
  expect(writable(view({ state: "live" }))).toBe(true);
  expect(writable(view({ state: "limited" }))).toBe(true);
  for (const state of ["stale", "noauth", "nogh", "none"] as const) expect(writable(view({ state }))).toBe(false);
  expect(writable(null)).toBe(false);
});

test("checks of both kinds read as one word", () => {
  expect(checkOutcome({ conclusion: "SUCCESS", status: "COMPLETED" })).toBe("passed");
  expect(checkOutcome({ conclusion: "FAILURE" })).toBe("failed");
  expect(checkOutcome({ state: "ERROR" })).toBe("failed");
  expect(checkOutcome({ status: "IN_PROGRESS", conclusion: "" })).toBe("running");
  expect(checkOutcome({ conclusion: "SKIPPED" })).toBe("skipped");
});

test("a failed Actions check gives its run id to rerun", () => {
  expect(runIdOf("https://github.com/o/r/actions/runs/123456/job/789")).toBe("123456");
  expect(runIdOf("https://ci.example.com/build/1")).toBeNull();
});

test("label text stays readable on its color", () => {
  expect(labelInk("ffffff")).toBe("#1f2328");
  expect(labelInk("0e1116")).toBe("#ffffff");
});
