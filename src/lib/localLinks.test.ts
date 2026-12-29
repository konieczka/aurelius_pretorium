import { expect, test } from "bun:test";
import { artifactUrl, linkViewer, localLink, setThisHost } from "./localLinks";
import { board, readBoard } from "./layout";

test("agent links keep the target separate from its query, fragment and source position", () => {
  expect(localLink("file:///Users/me/A%20%23%201.html?mode=all#results")).toEqual({ path: "/Users/me/A # 1.html", suffix: "?mode=all#results" });
  expect(localLink("file://localhost/tmp/a.md:3:7")).toEqual({ path: "/tmp/a.md", line: 3, col: 7 });
  expect(localLink("file:///tmp/landing.htm#L21C9")).toEqual({ path: "/tmp/landing.htm", line: 21, col: 9 });
  expect(localLink("../src/entry.ts#L11-L19")).toEqual({ path: "../src/entry.ts", line: 11 });
  expect(localLink("report.md:2")).toEqual({ path: "report.md", line: 2 });
  expect(localLink("~/notes/文档.md")).toEqual({ path: "~/notes/文档.md" });
  expect(localLink("/worktrees/task/My report.html")).toEqual({ path: "/worktrees/task/My report.html" });
  expect(localLink("plot.pdf#page=3")).toEqual({ path: "plot.pdf", suffix: "#page=3" });
  const path = "/tmp/Michał %20 + #?!.html";
  expect(localLink(artifactUrl(path, "#map"))).toEqual({ path, suffix: "#map" });
});

test("other protocols, malformed URLs and nonlocal hosts don't become file paths", () => {
  for (const href of [
    "", "#intro", "?query", "https://example.com/image.jpg", "javascript:alert(1)", "javascript:42",
    "mailto:user@example.com", "data:text/html,test", "tauri://localhost/", "asset://localhost/tmp/file",
    "//host/file", "file://elsewhere/tmp/test", "file:////host/file", "file:///tmp/x%xx", "/tmp/bad%00name", "a\nb.txt",
  ]) expect(localLink(href)).toBeNull();
});

test("file URLs naming this machine, as GNU ls and ripgrep print them, are local", () => {
  setThisHost("Mac.home");
  expect(localLink("file://mac.home/tmp/a.md")).toEqual({ path: "/tmp/a.md" });
  expect(localLink("file://elsewhere/tmp/test")).toBeNull();
  setThisHost(null);
  expect(localLink("file://mac.home/tmp/a.md")).toBeNull();
});

test("link routing preserves media, previews and editor positions, including mixed-case extensions", () => {
  for (const name of ["report.html", "index.HTM", "notes.PDF"]) expect(linkViewer(name, true)).toBe("browser");
  expect(linkViewer("report.html", false, 12)).toBe("file");
  for (const ext of ["png", "jpg", "GIF", "webp", "m4a", "MP4", "glb"]) expect(linkViewer("item." + ext, true)).toBe("file");
  for (const ext of ["svg", "md", "markdown", "excalidraw", "ts", "log"]) expect(linkViewer("item." + ext, false)).toBe("file");
  expect(linkViewer("download.ZIP", false)).toBe("finder");
  expect(linkViewer("some-binary", true)).toBe("finder");
  expect(linkViewer("bad.md", true)).toBe("finder");
});

test("a restored browser keeps the original artifact independent of its current location", () => {
  const b = board([{ id: "local", kind: "web", url: "file:///tmp/detail.html#chart", artifact: "/tmp/index.html" }]);
  expect(readBoard(JSON.parse(JSON.stringify(b)))?.items).toEqual(b.items);
  expect(readBoard({ items: [{ ...b.items[0], artifact: 42 }] })).toBeNull();
});
