// Phase 5: file paths in a terminal's output (an agent naming the files it wrote, a compiler's "file:line:col") are
// links that open the file in a tab. Terminals have no shell here: the test writes their output itself.
import { test, type Browser } from "@e2e-dev/web";
import { expect } from "e2e";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

type Screen = Parameters<Parameters<typeof test>[1]>[0]["screen"];
type Terms = Record<string, { onData: { onmessage: (buf: ArrayBuffer) => void }; cols: number; rows: number }>;

/** Show `text` in the terminal, from its top left corner. */
const print = (browser: Browser, text: string) =>
  browser.evaluate(async (t) => {
    const term = Object.values((window as unknown as { __e2eTerms: Terms }).__e2eTerms).at(-1)!;
    term.onData.onmessage(new TextEncoder().encode("\x1b[2J\x1b[H" + t).buffer as ArrayBuffer);
    // xterm queues its writes. Hovering over an empty row before it renders caches an empty list of links.
    await new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
    return null;
  }, text);

/** Point at the middle of the terminal's cell in column `col` of row `row` (0-based), and optionally click it. */
async function pointAt(browser: Browser, col: number, row: number, click = false) {
  const { x, y } = await browser.evaluate(
    ([c, r]) => {
      const term = Object.values((window as unknown as { __e2eTerms: Terms }).__e2eTerms).at(-1)!;
      const box = document.querySelector(".xterm-screen")!.getBoundingClientRect();
      return { x: box.left + ((c + 0.5) * box.width) / term.cols, y: box.top + ((r + 0.5) * box.height) / term.rows };
    },
    [col, row],
  );
  await browser.mouse.move(x - 3, y);
  await browser.mouse.move(x, y);
  if (click) await browser.mouse.down(), await browser.mouse.up();
}

/** A new terminal from the + on the panes' edge. */
async function openTerminal(browser: Browser, screen: Screen) {
  await expect(screen.getByText("Nothing open here")).toBeVisible({ timeout: 15_000 }); // first load on a cold dev server
  await screen.getByRole("button", "Create").tap();
  await screen.getByRole("menuitem", /New terminal/).tap();
  await expect(browser.locator(".xterm-screen")).toBeVisible();
}

const OUTPUT = [
  "I wrote up the opening hours as two new files, not committed:",
  "",
  "  - docs/hours.md — the hours.",
  "  - docs/holidays.md — not written yet.",
  "",
  "error[E0308]: src/orders.ts:3:14 expected number",
].join("\r\n");

test("a file the terminal names opens in a pane beside it", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await print(browser, OUTPUT);

  const pointer = browser.locator(".xterm-cursor-pointer");
  await pointAt(browser, 6, 2); // on "docs/hours.md"
  await expect(pointer).toBeVisible();
  await pointAt(browser, 6, 2, true);

  await expect(screen.getByText("hours.md", { exact: true })).toBeVisible();
  await expect(screen.getByRole("heading", "Opening hours")).toBeVisible(); // Markdown opens as its preview
  await expect(screen.getByText("Terminal", { exact: true })).toBeVisible(); // still in view, in its own pane
});

test("a path that isn't a file stays text", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await print(browser, OUTPUT);

  const pointer = browser.locator(".xterm-cursor-pointer");
  await pointAt(browser, 6, 2); // a file: the pointer shows it's a link
  await expect(pointer).toBeVisible();
  await pointAt(browser, 6, 3); // "docs/holidays.md" isn't there
  await expect(pointer).toBeHidden();
  await pointAt(browser, 6, 3, true);
  await pointAt(browser, 3, 0, true); // nor is "wrote"
  await expect(screen.getByText("holidays.md", { exact: true })).toBeHidden();
  await expect(screen.getByText("Terminal", { exact: true })).toBeVisible();
});

test("a file with a line and column opens its text there", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await print(browser, OUTPUT);

  await pointAt(browser, 18, 5, true); // on "src/orders.ts:3:14"
  await expect(screen.getByText("orders.ts", { exact: true })).toBeVisible();
  await expect(browser.locator(".cm-activeLine")).toContainText("export const totalOf"); // the cursor's line
});

const hyperlink = (uri: string, label: string) => `\x1b]8;;${uri}\x07${label}\x1b]8;;\x07`;

test("a named OSC 8 file link opens an isolated browser beside the agent, and reuses it", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  const cwd = await browser.evaluate(() => {
    const calls = (window as unknown as { __e2eCalls: { cmd: string; args: { cwd: string } }[] }).__e2eCalls;
    return calls.find((c) => c.cmd === "pty_open")!.args.cwd;
  });
  const url = `file://${cwd}/docs/Review%20map.html`;
  await print(browser, hyperlink(url, "Interactive map and comparisons"));
  await pointAt(browser, 6, 0);
  await expect(browser.locator(".xterm-cursor-pointer")).toBeVisible();
  await pointAt(browser, 6, 0, true);
  await expect(screen.getByRole("combobox", "Local preview")).toBeVisible();
  await expect.poll(() => browser.evaluate(() => {
    const calls = (window as unknown as { __e2eCalls: { cmd: string; args: { artifact?: string; url: string } }[] }).__e2eCalls;
    const show = calls.find((c) => c.cmd === "web_show");
    return [show?.args.artifact, show?.args.url];
  })).toEqual([`${cwd}/docs/Review map.html`, url]);
  await expect(screen.getByText("Terminal", { exact: true })).toBeVisible();
  await print(browser, hyperlink(url + "#map", "Jump to map"));
  await pointAt(browser, 3, 0, true);
  await expect.poll(() => browser.evaluate(() => document.querySelector<HTMLInputElement>(".address")?.value)).toBe(url + "#map");
  await expect(browser.locator(".browser")).toHaveCount(1);
  await expect(browser.locator(".cm-editor")).toHaveCount(0);
});

test("local Markdown links keep their document, resolve relative paths and use the correct viewer", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await print(browser, hyperlink("docs/review.md", "Detailed report"));
  await pointAt(browser, 5, 0, true);
  await expect(screen.getByRole("heading", "Review")).toBeVisible();
  await expect(screen.getByRole("link", "Invalid link")).toHaveCount(0);
  await screen.getByRole("link", "Missing file").tap();
  await expect(screen.getByText("Can’t open this file")).toBeVisible();
  await screen.getByRole("link", "View chart").tap();
  await expect(browser.locator(".media img")).toBeVisible();
  await screen.getByRole("link", "View map").tap();
  await expect(screen.getByRole("combobox", "Local preview")).toBeVisible();
  await screen.getByRole("link", "View code").tap();
  await expect(browser.locator(".cm-editor:visible .cm-activeLine")).toContainText("export const totalOf");
  await expect(screen.getByRole("heading", "Review")).toBeVisible();
});

test("a report's file URL opens a PNG in the image viewer and its ZIP is revealed in Finder", async ({ app, screen, browser }) => {
  const dir = mkdtempSync(resolve("e2e/fixtures/shop/links-"));
  try {
    const png = readFileSync("src-tauri/icons/32x32.png");
    const image = join(dir, "Image #1.png"), zip = join(dir, "review.zip"), report = join(dir, "report.md");
    writeFileSync(image, png);
    writeFileSync(zip, Buffer.concat([Buffer.from("PK\x05\x06"), Buffer.alloc(18)])); // empty archive
    writeFileSync(report, `[Screenshot](${pathToFileURL(image)})\n\n[Download review package](review.zip)`);
    await app.open("/e2e");
    await openTerminal(browser, screen);
    // The test browser has no Tauri asset protocol. Serve only this fixture for its exact path.
    await browser.evaluate(({ image, data }) => {
      const { __TAURI_INTERNALS__ } = window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (path: string) => string } };
      __TAURI_INTERNALS__.convertFileSrc = (path) => path === image ? "data:image/png;base64," + data + "#" : "";
      return null;
    }, { image, data: png.toString("base64") });
    await print(browser, hyperlink(pathToFileURL(report).href, "Detailed report"));
    await pointAt(browser, 4, 0, true);
    await screen.getByRole("link", "Screenshot").tap();
    await expect(browser.locator(".media img")).toBeVisible();
    await screen.getByRole("link", "Download review package").tap();
    await expect.poll(() => browser.evaluate(() => {
      const calls = (window as unknown as { __e2eCalls: { cmd: string; args: { path: string } }[] }).__e2eCalls;
      return calls.filter((c) => c.cmd === "allow_asset" || c.cmd === "reveal_path").map((c) => [c.cmd, c.args.path]);
    })).toEqual([["allow_asset", image], ["reveal_path", zip]]);
    await expect(browser.locator(".media img")).toBeVisible();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a wrapped path opens from its second row and preserves unsaved edits", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await print(browser, "src/orders.ts:3");
  await pointAt(browser, 4, 0, true);
  await expect(browser.locator(".cm-activeLine")).toContainText("export const totalOf");
  await browser.keyboard.type("unsaved");
  await expect(browser.locator(".cm-content")).toContainText("unsaved");
  const cols = await browser.evaluate(() => Object.values((window as unknown as { __e2eTerms: Terms }).__e2eTerms)[0].cols);
  await print(browser, " ".repeat(cols - 5) + "docs/hours.md");
  await pointAt(browser, 3, 1);
  await expect(browser.locator(".xterm-cursor-pointer")).toBeVisible();
  await pointAt(browser, 3, 1, true);
  await expect(screen.getByRole("heading", "Opening hours")).toBeVisible();
  await expect(browser.locator(".cm-editor:visible .cm-content")).toContainText("unsaved");
});

test("a link to a specific HTML line opens the editor even when the report has a preview", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await print(browser, "docs/Review%20map.html:2");
  await pointAt(browser, 8, 0);
  await expect(browser.locator(".xterm-cursor-pointer")).toBeVisible();
  await pointAt(browser, 8, 0, true);
  await expect(browser.locator(".cm-activeLine")).toContainText("<title>Interactive map</title>");
  await expect(browser.locator(".browser")).toHaveCount(0);
});

test("web links still copy on click and open on Cmd-click, and other schemes stay inert", async ({ app, screen, browser }) => {
  await app.open("/e2e");
  await openTerminal(browser, screen);
  await browser.evaluate(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (s: string) => (document.body.dataset.copied = s) } });
    return null;
  });
  const url = "https://example.org/report.html";
  await print(browser, hyperlink("javascript:alert(1)", "Ignored link") + "\r\n" + hyperlink(url, "Web report"));
  await pointAt(browser, 4, 0, true);
  await expect(browser.locator(".browser")).toHaveCount(0);
  await pointAt(browser, 4, 1, true);
  await expect.poll(() => browser.evaluate(() => document.body.dataset.copied)).toBe(url);
  await expect(browser.locator(".browser")).toHaveCount(0);
  await browser.keyboard.down("Meta");
  await pointAt(browser, 4, 1, true);
  await browser.keyboard.up("Meta");
  await expect(screen.getByRole("combobox", "Address")).toBeVisible();
  await expect.poll(() => browser.evaluate(() => document.querySelector<HTMLInputElement>(".address")?.value)).toBe(url);
});
