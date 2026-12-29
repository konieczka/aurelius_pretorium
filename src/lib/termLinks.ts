// File paths in a terminal's output (an agent's "docs/plan.md", a compiler's "src/main.rs:12:5") as links. The text
// only says what might be a path: the backend says which are files (existing_files), and only those become links.
import type { IBufferCellPosition, ILink, ILinkProvider, Terminal } from "@xterm/xterm";
import { localLink, type LocalLink } from "./localLinks";

export type PathRef = LocalLink & { start: number; text: string };

// A run of path characters (letters in any script), with a ":line" or ":line:col" after it. Spaces end a path: one
// with spaces isn't told apart from the words around it. So do "," and "=", which join paths to what's next to them
// ("a.ts,b.ts", "--out=dist/a.js") far more often than they're in a name.
const candidate = /[a-zA-Z][\w+.-]*:\/\/[^\s"'<>()`]+|(?:~|\.{1,2})?\/?[\p{L}\p{M}\p{N}_@%+.-]+(?:\/[\p{L}\p{M}\p{N}_@%+.-]+)*\/?(?::\d+(?::\d+)?)?(?:[?#][^\s"'<>()`,;]+)?/gu;

/** A file URL or a path with a folder or extension. Skip entire web URLs, including paths in their query. */
export function pathRefs(text: string): PathRef[] {
  const out: PathRef[] = [];
  for (const m of text.matchAll(candidate)) {
    // Drop punctuation in prose ("see docs/plan.md."), but keep the original spelling and length for xterm.
    const s = m[0].replace(/[.,;!\]}]+$/, "");
    const ref = localLink(s);
    if (!ref) continue;
    const { path } = ref;
    if (ref.line && path.endsWith(".")) continue; // "a.ts.:3" isn't a path and a line
    const start = m.index;
    if (!path || path.endsWith("/") || /^[.~/]*$/.test(path)) continue;
    if (/[\w.+-]:\/\/?$/.test(text.slice(0, start))) continue; // in a URL
    if (!path.includes("/") && !/[^.]\.\p{L}[\p{L}\p{N}_-]*$/u.test(path)) continue; // a word, a number, a version
    out.push({ start, text: s, ...ref });
  }
  return out;
}

type Row = { text: string; cells: number[]; y: number }; // cells[i]: the column the text's i-th UTF-16 unit is in

/** The buffer line `y` (0-based) is part of, as text: the rows a long line wrapped onto joined, with where each
 * character is on screen (wide characters take two columns, emoji two units). */
function logicalLine(term: Terminal, y: number): Row[] {
  const buf = term.buffer.active;
  let first = y;
  while (first > 0 && buf.getLine(first)?.isWrapped) first--;
  const rows: Row[] = [];
  const cell = buf.getNullCell();
  for (let r = first; r === first || buf.getLine(r)?.isWrapped; r++) {
    const line = buf.getLine(r);
    if (!line) break;
    let text = "";
    const cells: number[] = [];
    for (let x = 0; x < line.length; x++) {
      line.getCell(x, cell);
      if (!cell.getWidth()) continue; // the second half of a wide character
      const ch = cell.getChars() || " ";
      text += ch;
      for (let i = 0; i < ch.length; i++) cells.push(x);
    }
    rows.push({ text, cells, y: r });
  }
  return rows;
}

/** Links for the file paths on the terminal's row `y` (1-based, as xterm asks). `resolve` gives each path's file
 * (absolute) or null; `open` is called with the file on click. */
export function fileLinkProvider(
  term: Terminal,
  resolve: (paths: string[]) => Promise<(string | null)[]>,
  open: (ev: MouseEvent, file: string, ref: PathRef) => void,
): ILinkProvider {
  return {
    provideLinks(y, callback) {
      const rows = logicalLine(term, y - 1);
      const text = rows.map((r) => r.text).join("");
      const at = (i: number): IBufferCellPosition => {
        for (const r of rows) {
          if (i < r.cells.length) return { x: r.cells[i] + 1, y: r.y + 1 };
          i -= r.cells.length;
        }
        const last = rows[rows.length - 1];
        return { x: (last?.cells.at(-1) ?? 0) + 1, y: (last?.y ?? 0) + 1 };
      };
      const refs = pathRefs(text).filter((r) => {
        const s = at(r.start).y, e = at(r.start + r.text.length - 1).y;
        return s <= y && y <= e; // the rows that wrap a line ask for it too: answer only for the links on this one
      });
      if (!refs.length) return callback(undefined);
      resolve(refs.map((r) => r.path)).then(
        (files) => {
          const links: ILink[] = [];
          refs.forEach((r, i) => {
            const file = files[i];
            if (file) links.push({ range: { start: at(r.start), end: at(r.start + r.text.length - 1) }, text: r.text, activate: (ev) => open(ev, file, r) });
          });
          callback(links.length ? links : undefined);
        },
        () => callback(undefined),
      );
    },
  };
}
