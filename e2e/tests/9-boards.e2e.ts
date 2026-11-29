// Phase 9: boards, a workspace's arrangements of panes. On the War Table's page (/e2e/war): the whole app on three
// workspaces, One, Two and Three, each with a Claude tab (t1, t2, t3), seeded in the storage format from before boards,
// so it also covers their migration to one board "Main" each.
import { test, type Browser } from "@e2e-dev/web";
import { expect } from "e2e";

/** The pills of the active workspace's boards, and the one shown. */
const pills = (browser: Browser) =>
  browser.evaluate(() => ({
    all: [...document.querySelectorAll(".boards .bd")].map((b) => b.textContent!.trim()),
    shown: document.querySelector(".boards .bd.on")?.textContent?.trim() ?? "",
  }));

/** Tab ids on each of workspace w1's boards, by board name, as stored. */
const stored = (browser: Browser) =>
  browser.evaluate(() => {
    const one = JSON.parse(localStorage.getItem("workspaces")!).find((m: { id: string }) => m.id === "w1");
    return Object.fromEntries(
      one.boards.map((b: { id: string; name: string }) => [b.name, (JSON.parse(localStorage.getItem("board:" + b.id) ?? "null")?.board.items ?? []).map((t: { id: string }) => t.id)]),
    ) as Record<string, string[]>;
  });

type App = Parameters<Parameters<typeof test>[1]>[0]["app"];
/** Open the page and wait for the app on it (it loads after the page, once Tauri's calls are mocked). */
async function open(app: App, browser: Browser, url = "/e2e/war") {
  await app.open(url);
  await expect(browser.locator(".ws.active")).toBeVisible();
}

/** Two quick presses on the shown board's pill: its name becomes editable. */
async function pressTwice(browser: Browser) {
  const at = await browser.evaluate(() => {
    const r = document.querySelector(".boards .bd.on")!.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  });
  await browser.mouse.move(at.x, at.y);
  for (let i = 0; i < 2; i++) await browser.mouse.down(), await browser.mouse.up();
}

test("a workspace's layout becomes its one board, Main, and looks as before", async ({ app, browser }) => {
  await open(app, browser);
  await expect.poll(() => pills(browser)).toEqual({ all: [], shown: "" }); // one board: no pills
  await expect.poll(() => stored(browser)).toEqual({ Main: ["t1"] });
  await expect.poll(() => browser.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith("ws:")).length)).toBe(0);
});

test("boards are added, switched, renamed and kept, panes moved between them", async ({ app, browser }) => {
  await open(app, browser);
  await browser.keyboard.press("Meta+Alt+n"); // ⌥⌘N: a new, empty board, shown
  await expect.poll(() => pills(browser)).toEqual({ all: ["Main", "Board 2"], shown: "Board 2" });

  await browser.keyboard.press("Meta+1");
  await expect.poll(() => pills(browser)).toEqual({ all: ["Main", "Board 2"], shown: "Main" });
  await browser.keyboard.press("Control+Shift+Meta+ArrowRight"); // the focused pane (Claude) to the next board
  await expect.poll(async () => (await stored(browser))["Board 2"]).toContain("t1");

  await browser.keyboard.press("Control+Meta+ArrowRight");
  await expect.poll(async () => (await pills(browser)).shown).toBe("Board 2");
  await pressTwice(browser);
  await expect(browser.locator(".boards input")).toBeVisible();
  await browser.keyboard.type("Review");
  await browser.keyboard.press("Enter");
  await expect.poll(() => pills(browser)).toEqual({ all: ["Main", "Review"], shown: "Review" });

  await open(app, browser, "/e2e/war?keep"); // a reload: the boards, the one shown and its panes come back
  await expect.poll(() => pills(browser)).toEqual({ all: ["Main", "Review"], shown: "Review" });
  await expect.poll(async () => (await stored(browser)).Review).toContain("t1");
});

test("the overview shows every workspace's boards and closes with Escape", async ({ app, browser }) => {
  await open(app, browser);
  await browser.keyboard.press("Meta+Alt+n");
  await browser.keyboard.press("Meta+Shift+b");
  await expect(browser.locator(".sheet")).toBeVisible();
  await expect
    .poll(() => browser.evaluate(() => [...document.querySelectorAll(".sheet section")].map((s) => [s.querySelector("h3")!.firstChild!.textContent, s.querySelectorAll(".thumb:not(.add)").length])))
    .toEqual([["One", 2], ["Two", 1], ["Three", 1]]);
  await browser.keyboard.press("Escape");
  await expect(browser.locator(".sheet")).toBeHidden();
});
