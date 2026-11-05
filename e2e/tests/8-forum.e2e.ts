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
