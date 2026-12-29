import { mediaKind } from "./media";

export type LocalLink = { path: string; line?: number; col?: number; suffix?: string };

// GNU ls, ripgrep, eza and fd name this machine in their file:// links. Another machine's files aren't ours to open.
let thisHost = "";
export const setThisHost = (host: string | null) => (thisHost = (host ?? "").toLowerCase());

/** Targets supplied by OSC 8 or Markdown, including the file URLs printed by some CLIs. Decode once, after
 * separating the query/fragment so `%23` in a file name stays a literal #. Leave other protocols alone. */
export function localLink(href: string): LocalLink | null {
  if (!href || /[\x00-\x1f\\]/.test(href) || href.startsWith("//")) return null;
  if (/^file:\//i.test(href)) {
    const url = URL.parse(href);
    if (!url || (url.hostname && url.hostname !== thisHost) || url.pathname.startsWith("//")) return null;
    href = url.pathname + url.search + url.hash;
  }
  const end = href.search(/[?#]/);
  let path = end < 0 ? href : href.slice(0, end);
  const suffix = href.slice(path.length);
  const location = path.match(/:(\d+)(?::(\d+))?$/);
  if (location) path = path.slice(0, location.index);
  if (/^[a-z][\w+.-]*:/i.test(path) || (location && !/[./]/.test(path))) return null;
  try {
    path = decodeURIComponent(path);
  } catch {
    return null;
  }
  if (!path || path.startsWith("//") || /[\x00-\x1f]/.test(path)) return null;
  const at = location ?? suffix.match(/^#L(\d+)(?:C(\d+))?(?:-L?\d+(?:C\d+)?)?$/i);
  if (at && Number(at[1])) return { path, line: Number(at[1]), ...(Number(at[2]) ? { col: Number(at[2]) } : {}) };
  return suffix ? { path, suffix } : { path };
}

/** Make the browser address from the resolved absolute path, never from the label or an unverified URL. */
export const artifactUrl = (path: string, suffix = "") => "file://" + path.split("/").map(encodeURIComponent).join("/") + suffix;

/** Only links prefer rendered HTML. Opening the same file from the tree still edits its source. */
export function linkViewer(path: string, binary: boolean, line?: number) {
  if (/\.pdf$/i.test(path) || (!line && /\.html?$/i.test(path))) return "browser";
  if (mediaKind(path)) return "file";
  return binary || /\.zip$/i.test(path) ? "finder" : "file";
}
