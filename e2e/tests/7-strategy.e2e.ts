// Strategy on the Forum's repository (e2e/forum-fixture.sh), through the harness: a worktree made from the board goes
// through the columns, with what its agents report written here the way `pretorium stage` does, and is delivered. The
// test's own git (the agent's commit, the merge) runs here: the harness only reads. It ends with its worktree delivered
// and gone, so the Forum's tests find the repository as they expect, whichever runs first.
import { test, type Browser } from "@e2e-dev/web";

type Screen = Parameters<Parameters<typeof test>[1]>[0]["screen"];
type App = Parameters<Parameters<typeof test>[1]>[0]["app"];
import { expect } from "e2e";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const REPO = resolve("e2e/fixtures/.forum/harbor");
const git = (cwd: string, ...args: string[]) => execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", ...args], { cwd }).toString();

const tray = (browser: Browser, column: string) => browser.locator(`.strategy section.tray[aria-label="${column}"]`);
const card = (browser: Browser, title: string) => browser.locator(`.strategy article.card[aria-label="${title}"]`);
const sheet = (browser: Browser) => browser.locator(".strategy .pop[role=dialog]");
/** A part's text, waited for: the board looks again every few seconds, and that's when it reads what agents reported. */
const textOf = (browser: Browser, selector: string) => browser.evaluate((sel) => document.querySelector(sel as string)?.textContent ?? "", selector);
const SLOW = { timeout: 15_000 };
const typed = (browser: Browser) =>
  browser.evaluate(() =>
    (window as unknown as { __e2eCalls: { cmd: string; args: { data: string } }[] }).__e2eCalls.filter((c) => c.cmd === "pty_write").map((c) => c.args.data).join(""),
  );
const lastShell = (browser: Browser) =>
  browser.evaluate(() => (window as unknown as { __e2eCalls: { cmd: string; args: { id: string; cwd: string } }[] }).__e2eCalls.findLast((c) => c.cmd === "pty_open")?.args ?? null);
const setShell = (browser: Browser, id: string, cwd: string, s: Record<string, unknown>) =>
  browser.evaluate(
    ([id, cwd, s]) => {
      (window as unknown as { __e2eShells: Record<string, unknown> }).__e2eShells[id as string] = { agent: "claude", quiet: null, title: "", cwd, busy: false, attention: false, asking: null, since: 0, ...(s as object) };
      return null;
    },
    [id, cwd, s] as const,
  );
/** The board, opened from the workspace bar. A fresh dev server reloads the page once it has bundled what it loads:
 * a tap lost to that is tapped again. */
async function openStrategy(app: App, browser: Browser, screen: Screen) {
  await app.open("/e2e/forum");
  const open = () => browser.evaluate(() => !!document.querySelector(".strategy"));
  await expect
    .poll(async () => {
      if (!(await open())) await screen.getByRole("button", "Strategy").tap();
      return open();
    }, SLOW)
    .toBe(true);
  await expect(tray(browser, "Design")).toBeVisible();
}
/** The sheet's or settings' first button: Start, Queue, Save (its name ends in ⌘↩). */
const primary = (browser: Browser) => browser.locator(".strategy .pop .acts .btn.pri");

/** What an agent does at the end of its step: its note, then `pretorium stage done|problem N "summary"`. */
function report(checkout: string, state: "done" | "problem", summary: string, note: string) {
  const dir = join(checkout, ".pretorium/strategy");
  const f = JSON.parse(readFileSync(join(dir, "stage.json"), "utf8"));
  writeFileSync(join(dir, f.note), note);
  writeFileSync(join(dir, "stage.json"), JSON.stringify({ ...f, state, summary }));
}

test("a worktree goes through the columns: started, reported, queued, sent back, delivered", async ({ app, browser, screen }) => {
  await openStrategy(app, browser, screen);

  // A new worktree, its first column's agent started on it in the side terminal
  await screen.getByRole("button", "New worktree").tap();
  await browser.locator("#sheet-title").fill("Search");
  await browser.locator("#sheet-input").fill("Find harbours by name");
  await browser.keyboard.press("Meta+Enter");
  await expect(browser.locator(".side-term")).toBeVisible();
  await expect.poll(() => typed(browser)).toContain(`claude "$(cat '`);
  const design = (await lastShell(browser))!;
  expect(design.cwd).toMatch(/harbor-feat-search$/);
  const wt = design.cwd;
  await expect(card(browser, "Search")).toContainText("Starting");
  await expect(tray(browser, "Design")).toContainText("Search");

  await setShell(browser, design.id, wt, { busy: true, doing: "Write(design.md)" });
  await expect(card(browser, "Search")).toContainText("Working");
  report(wt, "done", "Mockups and two criteria", "# Search\n\nA box above the list.\n");
  await setShell(browser, design.id, wt, {});
  await expect.poll(() => textOf(browser, '.strategy article.card[aria-label="Search"]'), SLOW).toContain("Mockups and two criteria");

  // Moving on while Claude is still at it (finishing up, say): Codex waits for it
  await browser.locator('.strategy article.card[aria-label="Search"] button').filter({ hasText: "Move to Implementation" }).tap();
  await expect(sheet(browser)).toContainText("design.md"); // handed over
  await setShell(browser, design.id, wt, { busy: true });
  await expect(sheet(browser)).toContainText("Claude Code is still working here");
  await expect(primary(browser)).toContainText("Queue Codex");
  await primary(browser).tap();
  await expect(card(browser, "Search")).toContainText("Codex starts when Claude Code is done");
  await setShell(browser, design.id, wt, {});
  await expect.poll(() => typed(browser), SLOW).toContain(`codex "$(cat '`);
  await expect(tray(browser, "Implementation")).toContainText("Search");

  // Codex finds a problem: the card goes back, and Design's agent is told why
  report(wt, "problem", "No search index", "# Problem\n\nThere's no index to search.\n");
  await expect.poll(() => textOf(browser, '.strategy article.card[aria-label="Search"]'), SLOW).toContain("Found a problem");
  await browser.locator('.strategy article.card[aria-label="Search"] button').filter({ hasText: "Send back to Design" }).tap();
  await expect(browser.locator('.strategy .pop[aria-label="Send back to Design"]')).toBeVisible();
  await expect(browser.locator(".strategy .pop .prompt")).toContainText("Implementation found a problem: No search index");

  // Delivery, from the same sheet: refused while the work isn't committed, then started in the main checkout
  writeFileSync(join(wt, "search.txt"), "search\n");
  await browser.locator(".strategy .pop .seg button").filter({ hasText: "Delivery" }).tap();
  await expect(sheet(browser)).toContainText("1 uncommitted file");
  await expect(primary(browser)).toBeDisabled();
  await browser.keyboard.press("Escape");
  git(wt, "add", "search.txt");
  git(wt, "commit", "-qm", "Search");
  await browser.locator('.strategy article.card[aria-label="Search"] button').filter({ hasText: "Send back to Design" }).tap();
  await browser.locator(".strategy .pop .seg button").filter({ hasText: "Delivery" }).tap();
  await expect(sheet(browser)).toContainText("1 commit for main, all committed");
  await expect(primary(browser)).toContainText("Start Claude Code");
  await primary(browser).tap();
  await expect.poll(() => typed(browser)).toContain(`--add-dir '${wt}'`);
  expect((await lastShell(browser))!.cwd).toBe(REPO);
  await expect(tray(browser, "Delivery")).toContainText("Search");

  // Its agent merges and cleans up (as `pretorium stage clean` does): git says it's delivered
  git(REPO, "merge", "-q", "--no-ff", "-m", "Deliver search", "feat/search");
  git(REPO, "worktree", "remove", wt);
  git(REPO, "branch", "-q", "-d", "feat/search");
  await expect.poll(() => textOf(browser, '.strategy section.tray[aria-label="Delivery"] .delivered'), SLOW).toContain("Search");
  await expect(card(browser, "Search")).toHaveCount(0);
});

test("a column's settings are kept, and its name is what the board shows", async ({ app, browser, screen }) => {
  await openStrategy(app, browser, screen);
  await screen.getByRole("button", "QA settings").tap();
  await browser.locator("#col-name").fill("Testing");
  await browser.locator("#col-back").selectOption({ label: "Design" });
  await primary(browser).tap();
  await expect(tray(browser, "Testing")).toBeVisible();

  await openStrategy(app, browser, screen);
  await expect(tray(browser, "Testing")).toBeVisible();
  await screen.getByRole("button", "Testing settings").tap();
  await expect(browser.locator("#col-back option:checked")).toHaveText("Design");
  // Back as it was, for whoever runs next
  await browser.locator("#col-name").fill("QA");
  await browser.locator("#col-back").selectOption({ label: "Implementation" });
  await primary(browser).tap();
  await expect(tray(browser, "QA")).toBeVisible();
});
