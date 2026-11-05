// Phase 8: the Forum, on a real git repository (e2e/forum-fixture.sh) read through the harness. Its page, /e2e/forum, is
// the whole app on that one repository.
import { test, type Browser } from "@e2e-dev/web";
import { expect } from "e2e";

type Screen = Parameters<Parameters<typeof test>[1]>[0]["screen"];
type App = Parameters<Parameters<typeof test>[1]>[0]["app"];

async function openForum(app: App, browser: Browser, screen: Screen) {
  await app.open("/e2e/forum");
  await screen.getByRole("button", "Forum").tap();
  await expect(browser.locator(".forum")).toBeVisible();
  await expect(screen.getByRole("button", "Project: harbor")).toBeVisible();
}

test("work with a worktree is a review; a branch nobody is on is only a branch", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  const reviews = browser.locator(".forum ul");
  await expect(reviews.getByText("agent/T-1-auth")).toBeVisible();
  await expect(reviews.getByText("1 uncommitted file")).toBeVisible();
  await expect(reviews.getByText("+1")).toBeVisible();
  await expect(reviews.getByText("loose-idea")).toHaveCount(0);

  await browser.locator(".tabs [role=tab]").filter({ hasText: "Branches" }).tap();
  await expect(browser.locator(".forum ul").getByText("loose-idea")).toBeVisible();
  await expect(browser.locator(".forum ul").getByText("merged-one")).toHaveCount(0); // main has it already
  await expect(browser.locator(".forum ul").getByText("agent/T-1-auth")).toHaveCount(0);
});

test("a review shows what the branch committed, what's uncommitted, and its commits", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await browser.locator(".forum ul button").tap();
  await expect(browser.locator(".review h2")).toHaveText("agent/T-1-auth");
  await expect(browser.locator(".review .title")).toContainText("into main");

  // It opens on the first committed file, and its content is the branch's
  const files = browser.locator(".review nav");
  await expect(files.getByText("auth.ts")).toBeVisible();
  await expect(files.getByText("notes.txt")).toBeVisible();
  await expect(browser.locator(".diff-host .cm-content")).toContainText("signed in");

  // An uncommitted file reads from the worktree
  await files.getByText("notes.txt").tap();
  await expect(browser.locator(".diff-host .cm-content")).toContainText("work in progress");

  await browser.locator(".tabs [role=tab]").filter({ hasText: "Commits" }).tap();
  await expect(browser.locator(".review .commits")).toContainText("Add the login");
  await expect(browser.locator(".review .commits")).not.toContainText("Start the harbor"); // main's own

  await screen.getByRole("button", "Back to the list").tap();
  await expect(browser.locator(".review")).toBeHidden();
  await expect(browser.locator(".forum ul").getByText("agent/T-1-auth")).toBeVisible();
});

test("a branch with no worktree can be reviewed from its commits", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Branches" }).tap();
  await screen.getByRole("button", "Review loose-idea").tap();
  await expect(browser.locator(".review h2")).toHaveText("loose-idea");
  await expect(browser.locator(".diff-host .cm-content")).toContainText("maybe");
});

test("nothing reads git while the Forum is closed", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await screen.getByRole("button", "Close the Forum").tap();
  await expect(browser.locator(".forum")).toBeHidden();
  const looks = () =>
    browser.evaluate(() => performance.getEntriesByType("resource").filter((e) => e.name.endsWith("/invoke/task_list")).length);
  const before = await looks();
  await new Promise((r) => setTimeout(r, 6000)); // past the page's look interval
  expect(await looks()).toBe(before);
});

const tasksTab = (browser: Browser) => browser.locator(".tabs [role=tab]").filter({ hasText: "Tasks" });
const inRow = (browser: Browser, title: string, more: string) => browser.locator(`.forum li[data-task="${title}"] ${more}`.trim());
const typed = (browser: Browser) =>
  browser.evaluate(() =>
    (window as unknown as { __e2eCalls: { cmd: string; args: { data: string } }[] }).__e2eCalls.filter((c) => c.cmd === "pty_write").map((c) => c.args.data).join(""),
  );
const shellOpened = (browser: Browser) =>
  browser.evaluate(() => (window as unknown as { __e2eCalls: { cmd: string; args: { id: string; cwd: string } }[] }).__e2eCalls.findLast((c) => c.cmd === "pty_open")?.args ?? null);
const setShell = (browser: Browser, id: string, cwd: string, s: Record<string, unknown>) =>
  browser.evaluate(
    ([id, cwd, s]) => {
      (window as unknown as { __e2eShells: Record<string, unknown> }).__e2eShells[id as string] = { agent: "claude", quiet: null, title: "", cwd, busy: false, attention: false, asking: null, since: 0, ...(s as object) };
      return null;
    },
    [id, cwd, s] as const,
  );

async function createTask(browser: Browser, screen: Screen, title: string) {
  await tasksTab(browser).tap();
  await screen.getByRole("button", "New task").tap();
  await screen.getByLabel("Task title").fill(title);
  await screen.getByLabel("Task description").fill("Make it so.");
  await screen.getByRole("button", "Create task").tap();
}

test("a task starts as a draft, and running it opens its agent in a worktree of its own", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await createTask(browser, screen, "Add billing");
  const row = (more = "") => inRow(browser, "Add billing", more);
  await expect(row("[data-status]")).toHaveText("Draft");

  await row("button").filter({ hasText: "Run" }).tap();
  await expect(browser.locator(".box")).toContainText("Claude");
  await expect(browser.locator(".box")).not.toContainText("Grok"); // not installed
  await browser.locator(".box [role=option]").filter({ hasText: "Claude" }).tap();

  // The terminal opens beside the page, in the new worktree, and the agent is told to read its prompt
  await expect(browser.locator(".war-dock")).toBeVisible();
  await expect.poll(() => typed(browser)).toContain(`claude "$(cat '`);
  await expect.poll(() => typed(browser)).toContain("prompt.md");
  const shell = (await shellOpened(browser))!;
  expect(shell.cwd).toMatch(/harbor-agent-T-\d+-add-billing$/);
  await expect(row("[data-status]")).toHaveText("Starting");
  await expect(row()).toContainText("agent/T-");

  // Its state follows the terminal's
  await setShell(browser, shell.id, shell.cwd, { busy: true });
  await expect(row("[data-status]")).toHaveText("Working");
  await setShell(browser, shell.id, shell.cwd, { asking: "approval" });
  await expect(row("[data-status]")).toHaveText("Needs you");
  await setShell(browser, shell.id, shell.cwd, {});
  await expect(row("[data-status]")).toHaveText("Your turn");

  // Closing the side terminal leaves the run going, and it opens again
  await screen.getByRole("button", "Close the side terminal").tap();
  await expect(browser.locator(".war-dock")).toBeHidden();
  await row("button").filter({ hasText: "Terminal" }).tap();
  await expect(browser.locator(".war-dock")).toBeVisible();
  await screen.getByRole("button", "Close the side terminal").tap();

  // It's a review now, under its task's title
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Reviews" }).tap();
  await expect(browser.locator(".forum ul")).toContainText("Add billing");
});

test("a setup command runs before the agent", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await tasksTab(browser).tap();
  await screen.getByRole("button", "Setup command").tap();
  await browser.locator(".box input").fill("make setup");
  await browser.keyboard.press("Enter");
  await createTask(browser, screen, "Needs setup");
  const row = (more = "") => inRow(browser, "Needs setup", more);
  await row("button").filter({ hasText: "Run" }).tap();
  await browser.locator(".box [role=option]").filter({ hasText: "Codex" }).tap();
  await expect.poll(() => typed(browser)).toContain(`make setup && codex "$(cat '`);
});

test("a task can be dropped and brought back", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await createTask(browser, screen, "Maybe later");
  const row = (more = "") => inRow(browser, "Maybe later", more);
  await row(".icon-btn").tap();
  await expect(row("[data-status]")).toHaveText("Dropped");
  await expect(row("button").filter({ hasText: "Run" })).toHaveCount(0);
  await row(".icon-btn").tap();
  await expect(row("[data-status]")).toHaveText("Draft");
});
