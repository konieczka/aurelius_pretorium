// Phase 8: the Forum, on a real git repository (e2e/forum-fixture.sh) read through the harness. Its page, /e2e/forum, is
// the whole app on that repository, with a second workspace on another and a third on a folder of repos.
import { test, type Browser } from "@e2e-dev/web";
import { expect } from "e2e";

type Screen = Parameters<Parameters<typeof test>[1]>[0]["screen"];
type App = Parameters<Parameters<typeof test>[1]>[0]["app"];

const title = (browser: Browser) => browser.locator(".forum header h1");
const switchTo = (browser: Browser, workspace: string) => browser.locator(".ws").filter({ hasText: workspace }).tap();

async function openForum(app: App, browser: Browser, screen: Screen) {
  await app.open("/e2e/forum");
  await screen.getByRole("button", "Forum").tap();
  await expect(browser.locator(".forum")).toBeVisible();
  await expect(title(browser)).toContainText("harbor");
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

test("the Forum shows the current workspace's project, and follows a switch", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await switchTo(browser, "Quay");
  await expect(title(browser)).toContainText("quay");
  await expect(browser.locator(".forum header button")).toHaveCount(1); // Close: there's no project to pick
  await switchTo(browser, "Docks"); // not a repo: the first inside it that git can read
  await expect(title(browser)).toContainText("b-slip");
  await switchTo(browser, "Harbor");
  await expect(title(browser)).toContainText("harbor");
  await expect(browser.locator(".forum ul").getByText("agent/T-1-auth")).toBeVisible();
});

test("a switch while GitHub is being asked asks for the new project as soon as that's done", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  // From here GitHub is asked for a project, and answers when let go
  await browser.evaluate(() => {
    const w = window as unknown as { __asked: string[]; __letGo: () => void; __e2eGitHub: (repo: string) => Promise<null> };
    const held = new Promise<null>((r) => (w.__letGo = () => r(null)));
    w.__asked = [];
    w.__e2eGitHub = (repo) => (w.__asked.push(repo.slice(repo.lastIndexOf("/") + 1)), held);
    return null;
  });
  const asked = () => browser.evaluate(() => (window as unknown as { __asked: string[] }).__asked);
  await expect.poll(asked, { timeout: 20_000 }).toEqual(["harbor"]); // on the page's next look
  await switchTo(browser, "Quay");
  await expect(title(browser)).toContainText("quay");
  expect(await asked()).toEqual(["harbor"]);
  // Well before the look after that one, which would ask anyway
  const after = await browser.evaluate(async () => {
    const w = window as unknown as { __asked: string[]; __letGo: () => void };
    w.__letGo();
    await new Promise((r) => setTimeout(r, 500));
    return w.__asked;
  });
  expect(after).toEqual(["harbor", "quay"]);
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

const tasksTab = (browser: Browser) => browser.locator(".tabs [role=tab]").filter({ hasText: "Issues" });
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
  await expect(browser.locator(".side-term")).toBeVisible();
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
  await expect(browser.locator(".side-term")).toBeHidden();
  await row("button").filter({ hasText: "Terminal" }).tap();
  await expect(browser.locator(".side-term")).toBeVisible();

  // It's this project's: a switch to another closes it
  await switchTo(browser, "Quay");
  await expect(title(browser)).toContainText("quay");
  await expect(browser.locator(".side-term")).toBeHidden();

  // From there it opens in Fleet, beside the panes (it has no tab), and stays through a switch
  await screen.getByRole("button", "Close the Forum").tap();
  await setShell(browser, shell.id, shell.cwd, { asking: "approval" });
  await browser.keyboard.press("Shift+Meta+j");
  await browser.locator(".fleet .row .main").tap();
  await expect(browser.locator(".side-term")).toContainText("Waiting for your approval");
  await expect(browser.locator("main")).toBeVisible();
  expect((await shellOpened(browser))!.id).toBe(shell.id);
  await setShell(browser, "stray", "/e2e/stray", { agent: "codex", busy: true }); // another one takes its place
  await screen.getByRole("button", "Open Codex in the side terminal").tap();
  await expect(browser.locator(".side-term")).toContainText("Working");
  await expect.poll(async () => (await shellOpened(browser))!.id).toBe("stray");
  await switchTo(browser, "Harbor");
  await expect(browser.locator(".side-term")).toBeVisible();
  await browser.locator(".side-term .xterm-screen").tap();
  await browser.keyboard.press("Meta+w");
  await expect(browser.locator(".side-term")).toBeHidden();
  await setShell(browser, shell.id, shell.cwd, {});
  await screen.getByRole("button", "Forum").tap();

  // It's a review now, under its task's title, saying what its agent is doing
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Pull requests" }).tap();
  await expect(browser.locator(".forum ul")).toContainText("Add billing");
  await expect(browser.locator(".forum li").filter({ hasText: "Add billing" })).toContainText("Your turn");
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

const lastTyped = async (browser: Browser, text: string) => expect.poll(() => typed(browser)).toContain(text);

/** Click the "+" of the fixture file's one line (the last row is the empty one after its newline). The gutter goes by where the
 * pointer is, so it's a real click at its position. */
async function clickPlus(browser: Browser) {
  const at = await browser.evaluate(() => {
    const r = [...document.querySelectorAll(".diff-host .cm-comment-gutter .cm-gutterElement")].at(-2)!.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  });
  await browser.mouse.move(at.x, at.y);
  await browser.mouse.down();
  await browser.mouse.up();
}

test("a comment on a line stays, and goes to the agent on its branch", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Branches" }).tap();
  await screen.getByRole("button", "Review loose-idea").tap();
  await expect(browser.locator(".diff-host .cm-content")).toContainText("maybe");

  // The "+" beside a line opens a box under it
  await clickPlus(browser);
  await screen.getByLabel("Comment").fill("Be more certain");
  await screen.getByRole("button", "Save comment").tap();
  await expect(browser.locator(".cm-inline-comment.saved")).toContainText("Be more certain");
  await expect(browser.locator(".cm-inline-comment.saved")).toContainText("Not sent yet");

  // It's kept: it comes back with the page
  await openForum(app, browser, screen);
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Branches" }).tap();
  await screen.getByRole("button", "Review loose-idea").tap();
  await expect(browser.locator(".cm-inline-comment.saved")).toContainText("Be more certain");
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Conversation" }).tap();
  await expect(browser.locator(".comments")).toContainText("idea.txt:1");
  await expect(browser.locator(".comments")).toContainText("Be more certain");

  // No agent is on it: sending starts one, in a worktree for the branch, told what was said
  await browser.locator(".review .title button").filter({ hasText: "Start agent with comments" }).tap();
  await browser.locator(".box [role=option]").filter({ hasText: "Claude" }).tap();
  await expect(browser.locator(".side-term")).toBeVisible();
  await lastTyped(browser, `claude "$(cat '`);
  const shell = (await shellOpened(browser))!;
  expect(shell.cwd).toMatch(/harbor-loose-idea$/);
  await expect(browser.locator(".comments")).toContainText("sent to agent");
  await expect(browser.locator(".review .title button").filter({ hasText: "Start agent with comments" })).toHaveCount(0);

  // With that agent at work, the next comment waits until it's ready, then goes in as a paste
  await setShell(browser, shell.id, shell.cwd, { busy: true, quiet: 0 });
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Files changed" }).tap();
  await expect(browser.locator(".diff-host .cm-content")).toContainText("maybe");
  await clickPlus(browser);
  await screen.getByLabel("Comment").fill("And add a test");
  await screen.getByRole("button", "Save comment").tap();
  await browser.locator(".review .title button").filter({ hasText: "Send to agent" }).tap();
  await new Promise((r) => setTimeout(r, 1500));
  expect(await typed(browser)).not.toContain("And add a test");
  await setShell(browser, shell.id, shell.cwd, { busy: false, quiet: 5000 });
  await lastTyped(browser, "\x1b[200~Review comments on your work.");
  await lastTyped(browser, "And add a test");
  await lastTyped(browser, "\x1b[201~");
});

const check = (browser: Browser, name: string, more: string) => browser.locator(`.checks li[data-check="${name}"] ${more}`);

test("checks say whether they vouch for the work as it is; committing the rest makes them out of date", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await browser.locator(`.forum li[data-branch="agent/T-1-auth"] button`).tap(); // with its uncommitted file
  await expect(browser.locator(".review h2")).toHaveText("agent/T-1-auth");
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Checks" }).tap();

  await screen.getByRole("button", "Configure").tap();
  await screen.getByLabel("Checks").fill("hello: echo checked\nbad: false\nslow: sleep 60");
  await screen.getByRole("button", "Save checks").tap();
  await expect(check(browser, "hello", "[data-state]")).toHaveText("Not run");

  // With a file uncommitted, even a pass doesn't count
  await browser.locator(`.checks li[data-check="hello"] button`).filter({ hasText: "Run" }).tap();
  await expect(check(browser, "hello", "[data-state]")).toHaveText("Out of date");
  await browser.locator(`.checks li[data-check="hello"] button`).filter({ hasText: "Output" }).tap();
  await expect(check(browser, "hello", ".log")).toContainText("checked");

  // Commit it: the new commit has nothing on it yet, so that result still doesn't count, until it's run again
  await browser.locator(".review .title button").filter({ hasText: "Commit remaining" }).tap();
  await browser.locator(".box input").fill("Keep the notes");
  await browser.keyboard.press("Enter");
  await expect(browser.locator(".review .title button").filter({ hasText: "Commit remaining" })).toHaveCount(0);
  await expect(check(browser, "hello", "[data-state]")).toHaveText("Out of date");
  await browser.locator(`.checks li[data-check="hello"] button`).filter({ hasText: "Run" }).tap();
  await expect(check(browser, "hello", "[data-state]")).toHaveText("Passed");

  await browser.locator(`.checks li[data-check="bad"] button`).filter({ hasText: "Run" }).tap();
  await expect(check(browser, "bad", "[data-state]")).toHaveText("Failed");

  // One that runs long can be stopped
  await browser.locator(`.checks li[data-check="slow"] button`).filter({ hasText: "Run" }).tap();
  await expect(check(browser, "slow", "[data-state]")).toHaveText("Running");
  await browser.locator(`.checks li[data-check="slow"] button`).filter({ hasText: "Stop" }).tap();
  await expect(check(browser, "slow", "[data-state]")).toHaveText("Stopped");

  // The commit is on the branch
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Commits" }).tap();
  await expect(browser.locator(".review .commits")).toContainText("Keep the notes");

  // The list has the worst of its checks at a glance
  await screen.getByRole("button", "Back to the list").tap();
  await expect(browser.locator(`.forum li[data-branch="agent/T-1-auth"] [data-checks]`)).toHaveText("1 check failed");
});

const gitIn = (browser: Browser, cwd: string, args: string[]) =>
  browser.evaluate(
    async ([cwd, args]) => {
      const r = await fetch("http://127.0.0.1:7811/invoke/git", { method: "POST", body: JSON.stringify({ cwd, args }) });
      return (await r.json()) as string;
    },
    [cwd, args] as const,
  );
const repoPath = (browser: Browser) => browser.evaluate(() => document.querySelector(".forum header h1")!.getAttribute("title")!);
const mergeState = (browser: Browser, state: string) => browser.locator(`.merge-box [data-merge="${state}"]`);

test("a branch that conflicts with main says where, and can't be merged", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await browser.locator(".tabs [role=tab]").filter({ hasText: "Branches" }).tap();
  await screen.getByRole("button", "Review clash").tap();
  await expect(mergeState(browser, "conflicts")).toContainText("Conflicts with main in README.md");
  await expect(browser.locator(".merge-box button").filter({ hasText: "Have an agent resolve them" })).toBeVisible();
  await expect(browser.locator(".merge-box button").filter({ hasText: "Merge" })).toHaveCount(0);
});

test("reviewed work merges into main, and its worktree and branch can then go", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  const repo = await repoPath(browser);
  await browser.locator(`.forum li[data-branch="agent/T-1-auth"] button`).tap();
  await expect(mergeState(browser, "ready")).toContainText("Can merge into main");
  await expect(browser.locator(".merge-box")).toContainText("not passed"); // the slow one was stopped, the bad one failed
  await expect(browser.locator(".merge-box")).toContainText(`Merges in ${repo}`);

  await browser.locator(".merge-box button.primary").tap();
  await browser.locator(".box input").fill("Bring in the login");
  await browser.keyboard.press("Enter");
  await expect(mergeState(browser, "merged")).toContainText("Merged into main");

  // Really in main, and its checkout has it
  expect((await gitIn(browser, repo, ["log", "-1", "--format=%s", "main"])).trim()).toBe("Bring in the login");
  expect(await gitIn(browser, repo, ["show", "main:src/auth.ts"])).toContain("signed in");
  expect((await gitIn(browser, repo, ["status", "--porcelain"])).trim()).toBe("");

  await browser.locator(".merge-box button").filter({ hasText: "Remove worktree and branch" }).tap();
  await expect(browser.locator(".review")).toBeHidden();
  await expect(browser.locator(`.forum li[data-branch="agent/T-1-auth"]`)).toHaveCount(0);
  const worktrees = await gitIn(browser, repo, ["worktree", "list", "--porcelain"]);
  expect(worktrees).not.toContain("harbor-agent-T-1-auth");
  expect(await gitIn(browser, repo, ["for-each-ref", "--format=%(refname:short)", "refs/heads"])).not.toContain("agent/T-1-auth");
});

test("a task whose agent has committed nothing has nothing to merge", async ({ app, browser, screen }) => {
  await openForum(app, browser, screen);
  await createTask(browser, screen, "Full loop");
  const row = (more = "") => inRow(browser, "Full loop", more);
  await row("button").filter({ hasText: "Run" }).tap();
  await browser.locator(".box [role=option]").filter({ hasText: "Claude" }).tap();
  await expect(browser.locator(".side-term")).toBeVisible();
  const shell = (await shellOpened(browser))!;
  await setShell(browser, shell.id, shell.cwd, { busy: true });
  await expect(row("[data-status]")).toHaveText("Working");
  await setShell(browser, shell.id, shell.cwd, {});
  await expect(row("[data-status]")).toHaveText("Your turn");
  await screen.getByRole("button", "Close the side terminal").tap();

  await row("button").filter({ hasText: "Review" }).tap();
  await expect(browser.locator(".review h2")).toContainText("full-loop");
  await expect(browser.locator(".review")).toContainText("Nothing of its own");
  await expect(mergeState(browser, "blocked")).toContainText("Nothing to merge yet");
  await expect(browser.locator(".merge-box button.primary")).toBeDisabled();
});
