// Phase 9: boards, a workspace's arrangements of panes. On /e2e/app: the whole app on three
// workspaces, One, Two and Three, each with a Claude tab (t1, t2, t3), seeded in the storage format from before boards,
// so it also covers their migration to one board "Main" each. Also the Forum standing in for the panes.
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
async function open(app: App, browser: Browser, url = "/e2e/app") {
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

  await open(app, browser, "/e2e/app?keep"); // a reload: the boards, the one shown and its panes come back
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

/** Choose `label` in the quick pick that's up (once it lists it). */
async function choose(browser: Browser, label: string) {
  await expect
    .poll(() =>
      browser.evaluate((label) => {
        const item = [...document.querySelectorAll<HTMLElement>(".item")].find((i) => i.querySelector(".label")?.textContent === label);
        item?.click();
        return !!item;
      }, label),
    )
    .toBe(true);
}

test("a board is deleted with its panes moved to another", async ({ app, browser }) => {
  await open(app, browser);
  await browser.keyboard.press("Meta+Alt+n"); // Board 2, with a terminal of its own
  await expect.poll(async () => (await stored(browser))["Board 2"]?.length).toBe(1);
  const [seeded] = (await stored(browser))["Board 2"];
  const id = await browser.evaluate(() => JSON.parse(localStorage.getItem("workspaces")!).find((m: { id: string }) => m.id === "w1").boards[1].id as string);

  // Right-click on its pill: the board's menu
  await browser.evaluate(() => [...document.querySelectorAll(".boards .bd")].find((b) => b.textContent!.includes("Board 2"))!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })));
  await choose(browser, "Delete…");
  await choose(browser, "Move to Main");
  await expect.poll(() => stored(browser)).toEqual({ Main: ["t1", seeded] });
  await expect.poll(() => browser.evaluate((id) => localStorage.getItem("board:" + id), id)).toBeNull();
  await expect.poll(() => pills(browser)).toEqual({ all: [], shown: "" }); // one board left: no pills
});

/** In the overview: drag the first pane of board `from` onto board `to`, each [workspace, board] by name, as HTML5
 * drag events. */
const dragPane = (browser: Browser, from: [string, string], to: [string, string]) =>
  browser.evaluate(
    ([from, to]) => {
      const thumb = ([ws, board]: string[]) =>
        [...[...document.querySelectorAll(".sheet section")].find((s) => s.querySelector("h3")!.firstChild!.textContent === ws)!.querySelectorAll(".thumb:not(.add)")].find(
          (t) => t.querySelector(".cap .name")!.textContent === board,
        )!;
      const pane = thumb(from).querySelector(".pane")!, target = thumb(to);
      const dataTransfer = new DataTransfer();
      pane.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer }));
      target.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer }));
      target.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer }));
      pane.dispatchEvent(new DragEvent("dragend", { bubbles: true, dataTransfer }));
    },
    [from, to],
  );

test("the overview moves a pane between boards of its workspace, not to another workspace", async ({ app, browser }) => {
  await open(app, browser);
  await browser.keyboard.press("Meta+Alt+n");
  await browser.keyboard.press("Meta+1"); // back on Main, so Board 2 is free
  await expect.poll(async () => (await pills(browser)).shown).toBe("Main");
  await browser.keyboard.press("Meta+Shift+b");
  await expect(browser.locator(".sheet")).toBeVisible();
  await dragPane(browser, ["One", "Main"], ["Two", "Main"]); // another workspace's board: refused
  await expect.poll(async () => (await stored(browser)).Main).toContain("t1");
  await dragPane(browser, ["One", "Main"], ["One", "Board 2"]);
  await expect.poll(async () => (await stored(browser))["Board 2"]).toContain("t1");
  await expect.poll(async () => (await stored(browser)).Main).not.toContain("t1");
});

test("the Forum stands in for the panes, from the top bar, taking turns with the other views", async ({ app, browser, screen }) => {
  await open(app, browser);
  await screen.getByRole("button", "Forum").tap();
  await expect(browser.locator(".forum")).toBeVisible();
  await expect(screen.getByRole("button", "Forum")).toHaveAttribute("aria-pressed", "true");
  await expect(browser.locator("main")).toBeHidden(); // the panes are away
  await screen.getByRole("button", "Close the Forum").tap();
  await expect(browser.locator(".forum")).toBeHidden();
  await expect(browser.locator("main")).toBeVisible();

  await screen.getByRole("button", "Forum").tap();
  await screen.getByRole("button", "Usage").tap();
  await expect(browser.locator(".forum")).toBeHidden();
  await expect(browser.locator(".drawer")).toBeVisible(); // Usage opens in the drawer, beside the panes
  await expect(browser.locator("main")).toBeVisible();
  await screen.getByRole("button", "Forum").tap(); // and the other way round
  await expect(browser.locator(".drawer")).toBeHidden();
  await expect(browser.locator(".forum")).toBeVisible();
});
