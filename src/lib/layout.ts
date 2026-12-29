// A workspace's panes: one tab each, in order, tiled by a layout preset; minimized ones wait in the workspace bar.
// Ops mutate in place (works on plain objects and on Svelte $state proxies).

export type Tab =
  // agent: coding agent CLI running in it when last looked (see agents.svelte.ts); name: set by the user (Rename)
  | { id: string; kind: "term"; cwd: string; agent?: string; name?: string }
  | { id: string; kind: "file"; path: string; preview?: boolean; wrap?: boolean /* on unless false */ }
  // path absolute, orig repo-relative; ref = a commit (shows ref^ -> ref instead of index/worktree), or base -> ref
  | { id: string; kind: "diff"; path: string; staged: boolean; orig?: string; ref?: string; base?: string; root?: string }
  // url "" = a new tab waiting for an address; title = the page's, last seen. project: whose its pages are (their
  // cookies and saved logins), settled when it first opens one ("" none); folder: the one it was opened from, until then
  // artifact: the local file that opened this isolated preview, retained across navigation and relaunch.
  | { id: string; kind: "web"; url: string; title?: string; project?: string; folder?: string; artifact?: string }
  // a database on this machine (see db/); name: what the tab says; write: statements may change data
  | { id: string; kind: "db"; name: string; target: DbTarget; write?: boolean };
/** Where a database is: a server's port, a container (exec'd into without one), or a SQLite file. root: its project. */
export type DbTarget = {
  engine: "postgres" | "mysql" | "redis" | "mongo" | "sqlite";
  host?: string;
  port?: number;
  container?: string;
  file?: string;
  root: string;
  database?: string;
};
// "custom": the panes as placed with the edge + (`tree`); the others re-tile them by count (⌥⌘1…5 index PRESETS).
export type Preset = "auto" | "cols" | "main" | "grid" | "focus" | "custom";
export const PRESETS: Preset[] = ["auto", "cols", "main", "grid", "focus"];
/** Track sizes (fractions) the user dragged, per preset and pane count: `${preset}:${n}` → columns, rows. */
export type Sizes = Record<string, { cols: number[]; rows: number[] }>;
/** A split tree: a leaf is a tab id; a split lays its kids out in a row (side by side) or a col (stacked), sized by fr. */
export type Split = { dir: "row" | "col"; kids: Node[]; fr: number[] };
export type Node = string | Split;
export type Side = "left" | "right" | "top" | "bottom";
/** Where the edge + puts a new pane: beside pane `id` on `side`, or ("" id) along that side of the whole area. */
export type Spot = { id: string; side: Side };
// tree: the Custom layout. Its leaves are the panes not minimized; kept up to date by the ops below whenever it exists,
// whatever the preset, so going back to Custom finds it as left.
export type Board = { items: Tab[]; hidden: string[]; preset: Preset; sizes: Sizes; tree?: Node };

export const uid = () => crypto.randomUUID();
export const board = (items: Tab[] = []): Board => ({ items, hidden: [], preset: "auto", sizes: {} });

/** Panes on screen, in order: everything not minimized, or in Focus just the focused one. */
export function visible(b: Board, focused: string): Tab[] {
  const v = b.items.filter((t) => !b.hidden.includes(t.id));
  if (b.preset !== "focus") return v;
  const f = v.find((t) => t.id === focused) ?? v[0];
  return f ? [f] : [];
}

/** Where pane i of n goes: CSS grid lines (1-based, end exclusive) in a grid of `cols` × `rows` tracks.
 * Auto: two side by side, three as main + stack, more as a grid. A grid's last pane widens to fill its row. */
export function place(n: number, preset: Preset): { preset: Preset; cols: number; rows: number; at: { col: [number, number]; row: [number, number] }[] } {
  const p: Preset = preset === "auto" ? (n <= 2 ? "cols" : n === 3 ? "main" : "grid") : preset;
  const cell = (c: number, r: number, w = 1, h = 1) => ({ col: [c, c + w] as [number, number], row: [r, r + h] as [number, number] });
  if (n <= 1 || p === "focus") return { preset: p, cols: 1, rows: 1, at: n ? [cell(1, 1)] : [] };
  if (p === "cols") return { preset: p, cols: n, rows: 1, at: Array.from({ length: n }, (_, i) => cell(i + 1, 1)) };
  if (p === "main") return { preset: p, cols: 2, rows: n - 1, at: Array.from({ length: n }, (_, i) => (i ? cell(2, i) : cell(1, 1, 1, n - 1))) };
  const cols = Math.ceil(Math.sqrt(n)), rows = Math.ceil(n / cols);
  return {
    preset: p, cols, rows,
    at: Array.from({ length: n }, (_, i) => cell((i % cols) + 1, Math.floor(i / cols) + 1, i === n - 1 ? cols - (i % cols) : 1)),
  };
}

export const findTab = (b: Board, id: string) => b.items.find((t) => t.id === id);

const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);
export const leaves = (n?: Node): string[] => (n === undefined ? [] : typeof n === "string" ? [n] : n.kids.flatMap(leaves));
const axis = (side: Side): Split["dir"] => (side === "left" || side === "right" ? "row" : "col");
const first = (side: Side) => side === "left" || side === "top";

/** A split cleaned up: none left → nothing, one kid → that kid, kids splitting the same way → merged into it. */
function tidy(s: Split): Node | undefined {
  if (!s.kids.length) return undefined;
  if (s.kids.length === 1) return s.kids[0];
  const kids: Node[] = [], fr: number[] = [];
  s.kids.forEach((k, i) => {
    if (typeof k === "string" || k.dir !== s.dir) return void (kids.push(k), fr.push(s.fr[i]));
    const t = sum(k.fr);
    k.kids.forEach((kk, j) => (kids.push(kk), fr.push((s.fr[i] * k.fr[j]) / t)));
  });
  return { dir: s.dir, kids, fr };
}

function without(n: Node | undefined, id: string): Node | undefined {
  if (n === undefined || typeof n === "string") return n === id ? undefined : n;
  const kids: Node[] = [], fr: number[] = [];
  n.kids.forEach((k, i) => {
    const r = without(k, id);
    if (r !== undefined) kids.push(r), fr.push(n.fr[i]);
  });
  return tidy({ dir: n.dir, kids, fr });
}

/** `n` with `add` beside leaf `id` on `side`, taking half of its room. */
function split(n: Node, id: string, add: string, side: Side): Node {
  const dir = axis(side);
  if (typeof n === "string") return n === id ? { dir, kids: first(side) ? [add, n] : [n, add], fr: [1, 1] } : n;
  const i = n.kids.indexOf(id);
  if (i >= 0 && n.dir === dir) {
    const f = n.fr[i] / 2;
    return { dir, kids: n.kids.toSpliced(first(side) ? i : i + 1, 0, add), fr: n.fr.toSpliced(i, 1, f, f) };
  }
  return { dir: n.dir, kids: n.kids.map((k) => split(k, id, add, side)), fr: n.fr };
}

/** `n` with `add` along `side` of everything, a third of the area across. */
function rim(n: Node | undefined, add: string, side: Side): Node {
  if (n === undefined) return add;
  const dir = axis(side);
  const s = typeof n !== "string" && n.dir === dir ? n : { dir, kids: [n], fr: [1] };
  const f = sum(s.fr) / 2;
  return first(side) ? { dir, kids: [add, ...s.kids], fr: [f, ...s.fr] } : { dir, kids: [...s.kids, add], fr: [...s.fr, f] };
}

const rename = (n: Node, a: string, c: string): Node =>
  typeof n === "string" ? (n === a ? c : n === c ? a : n) : { dir: n.dir, kids: n.kids.map((k) => rename(k, a, c)), fr: n.fr };

/** Put on-screen pane `id` into the tree: right of the one before it in order, else left of the one after. */
function attach(b: Board, id: string) {
  if (b.tree === undefined && b.preset !== "custom") return;
  const have = new Set(leaves(b.tree));
  if (have.has(id)) return;
  const i = b.items.findIndex((t) => t.id === id);
  const prev = b.items.slice(0, i).findLast((t) => have.has(t.id));
  const next = b.items.slice(i + 1).find((t) => have.has(t.id));
  b.tree = prev ? split(b.tree!, prev.id, id, "right") : next ? split(b.tree!, next.id, id, "left") : rim(b.tree, id, "right");
}

/** A tree laid like `b` is on screen now with panes `ids` (its preset, and the track sizes dragged for it). */
export function treeOf(b: Board, ids: string[]): Node | undefined {
  if (ids.length <= 1) return ids[0];
  const p = place(ids.length, b.preset);
  const s = b.sizes[`${p.preset}:${ids.length}`];
  const fit = (fr: number[] | undefined, n: number) => (fr?.length === n ? [...fr] : Array<number>(n).fill(1));
  const cols = fit(s?.cols, p.cols), rows = fit(s?.rows, p.rows);
  if (p.preset === "cols") return { dir: "row", kids: [...ids], fr: cols };
  if (p.preset === "main") return tidy({ dir: "row", kids: [ids[0], tidy({ dir: "col", kids: ids.slice(1), fr: rows })!], fr: cols });
  // grid: rows of panes; a row's last pane takes the columns left in it
  return tidy({
    dir: "col",
    fr: rows,
    kids: rows.map((_, r) => {
      const row = ids.slice(r * p.cols, (r + 1) * p.cols);
      return tidy({ dir: "row", kids: row, fr: row.map((_, c) => (c === row.length - 1 ? sum(cols.slice(c)) : cols[c])) })!;
    }),
  });
}

/** Add `tab` at `spot` (the edge +). The board turns Custom, from how it looks now if it wasn't. */
export function insertAt(b: Board, tab: Tab, spot: Spot, focused: string) {
  if (b.preset !== "custom") {
    const on = visible(b, focused).map((t) => t.id);
    if (b.preset === "focus") b.hidden.push(...b.items.filter((t) => !on.includes(t.id) && !b.hidden.includes(t.id)).map((t) => t.id));
    b.tree = treeOf(b, on);
    b.preset = "custom";
  }
  const at = spot.id && leaves(b.tree).includes(spot.id) ? spot.id : "";
  const i = at ? b.items.findIndex((t) => t.id === at) + 1 : first(spot.side) ? 0 : b.items.length;
  b.items.splice(i, 0, tab);
  b.tree = at ? split(b.tree!, at, tab.id, spot.side) : rim(b.tree, tab.id, spot.side);
}

/** Make the tree match the panes on screen: leaves of tabs gone or minimized out, missing ones attached. */
export function settle(b: Board) {
  if (b.tree === undefined && b.preset !== "custom") return;
  const on = b.items.filter((t) => !b.hidden.includes(t.id)).map((t) => t.id);
  for (const id of new Set(leaves(b.tree))) if (!on.includes(id)) b.tree = without(b.tree, id);
  for (const id of on) attach(b, id);
}

/** Px rects of a tree's panes in a `w`×`h` area with `gap` between them, and the gaps that resize its splits:
 * divider k of a split sits between its kids k-1 and k; `px` is px per fr along it. */
export function layoutTree(tree: Node | undefined, w: number, h: number, gap: number) {
  const rects: Record<string, { x: number; y: number; w: number; h: number }> = {};
  const dividers: { split: Split; k: number; dir: Split["dir"]; x: number; y: number; len: number; px: number }[] = [];
  const lay = (n: Node, x: number, y: number, w: number, h: number) => {
    if (typeof n === "string") return void (rects[n] = { x, y, w, h });
    const row = n.dir === "row";
    const total = sum(n.fr);
    const px = Math.max(0, (row ? w : h) - gap * (n.kids.length - 1)) / total;
    let pos = 0;
    n.kids.forEach((k, i) => {
      const len = n.fr[i] * px;
      if (row) lay(k, x + pos, y, len, h);
      else lay(k, x, y + pos, w, len);
      pos += len;
      if (i < n.kids.length - 1) dividers.push({ split: n, k: i + 1, dir: n.dir, x: row ? x + pos : x, y: row ? y : y + pos, len: row ? h : w, px }), (pos += gap);
    });
  };
  if (tree !== undefined) lay(tree, 0, 0, w, h);
  return { rects, dividers };
}

/** Add `tab` right after `after` (or at the end). */
export function insertAfter(b: Board, tab: Tab, after?: string) {
  const i = after ? b.items.findIndex((t) => t.id === after) : -1;
  b.items.splice(i < 0 ? b.items.length : i + 1, 0, tab);
  attach(b, tab.id);
}

/** Put `tab` where `id` is, in place of it. */
export function replace(b: Board, id: string, tab: Tab) {
  const i = b.items.findIndex((t) => t.id === id);
  if (i < 0) return;
  b.items[i] = tab;
  b.hidden = b.hidden.map((h) => (h === id ? tab.id : h));
  if (b.tree !== undefined) b.tree = rename(b.tree, id, tab.id);
}

/** Take `id` out. Returns the pane to focus instead: the next one on screen, else the one before. */
export function remove(b: Board, id: string): string {
  const i = b.items.findIndex((t) => t.id === id);
  if (i < 0) return "";
  b.items.splice(i, 1);
  b.hidden = b.hidden.filter((h) => h !== id);
  if (b.tree !== undefined) b.tree = without(b.tree, id);
  const on = (t: Tab) => !b.hidden.includes(t.id);
  return (b.items.slice(i).find(on) ?? b.items.slice(0, i).findLast(on))?.id ?? "";
}

/** Two panes trade places. */
export function swap(b: Board, a: string, c: string) {
  const [i, j] = [b.items.findIndex((t) => t.id === a), b.items.findIndex((t) => t.id === c)];
  if (i < 0 || j < 0 || i === j) return;
  [b.items[i], b.items[j]] = [b.items[j], b.items[i]];
  if (b.tree !== undefined) b.tree = rename(b.tree, a, c);
  settle(b); // one of them minimized: it leaves the tree, the other takes a spot
}

/** Park a pane in the workspace bar (its shell keeps running). Returns the pane to focus instead. */
export function minimize(b: Board, id: string): string {
  if (!findTab(b, id) || b.hidden.includes(id)) return "";
  b.hidden.push(id);
  if (b.tree !== undefined) b.tree = without(b.tree, id);
  const i = b.items.findIndex((t) => t.id === id);
  const on = (t: Tab) => !b.hidden.includes(t.id);
  return (b.items.slice(i).find(on) ?? b.items.slice(0, i).findLast(on))?.id ?? "";
}

export function restore(b: Board, id: string) {
  if (!b.hidden.includes(id)) return;
  b.hidden = b.hidden.filter((h) => h !== id);
  attach(b, id);
}

/** A file or folder moved from `from` to `to`: re-point file tabs at it or inside it. */
export function movePath(b: Board, from: string, to: string) {
  for (const t of b.items) if (t.kind === "file" && (t.path === from || t.path.startsWith(from + "/"))) t.path = to + t.path.slice(from.length);
}

// Shape checks for layouts read back from storage: a bad one (a newer version's, a broken write) is dropped for a
// fresh one instead of breaking the window.
type Raw = any;
const str = (v: unknown) => typeof v === "string";
export const isTab = (t: Raw): t is Tab =>
  !!t && str(t.id) && (t.kind === "term" ? str(t.cwd) : t.kind === "web" ? str(t.url) && (t.artifact === undefined || str(t.artifact)) : t.kind === "db" ? str(t.name) && str(t.target?.engine) && str(t.target?.root) : (t.kind === "file" || t.kind === "diff") && str(t.path));
const retired = (t: Raw) => t?.kind === "war"; // the War Table, since removed: without this, a board stored with one would be dropped whole

/** A stored board, cleaned: tabs of kinds that are gone dropped, sizes and preset checked. Null if it isn't one. */
export function readBoard(b: Raw): Board | null {
  if (!b || !Array.isArray(b.items)) return null;
  const items = b.items.filter((t: Raw) => !retired(t));
  if (!items.every(isTab)) return null;
  const ids = new Set(items.map((t: Tab) => t.id));
  const sizes: Sizes = {};
  for (const [k, v] of Object.entries((b.sizes ?? {}) as Record<string, Raw>))
    if (Array.isArray(v?.cols) && Array.isArray(v?.rows) && [...v.cols, ...v.rows].every((x: unknown) => typeof x === "number" && x > 0)) sizes[k] = { cols: v.cols, rows: v.rows };
  const tree = isNode(b.tree) && new Set(leaves(b.tree)).size === leaves(b.tree).length ? (b.tree as Node) : undefined;
  const preset: Preset = PRESETS.includes(b.preset) || (b.preset === "custom" && tree !== undefined) ? b.preset : "auto";
  const out: Board = { items, hidden: Array.isArray(b.hidden) ? b.hidden.filter((h: unknown) => str(h) && ids.has(h as string)) : [], preset, sizes, tree };
  settle(out);
  return out;
}

const isNode = (n: Raw): boolean =>
  str(n) ||
  (!!n && (n.dir === "row" || n.dir === "col") && Array.isArray(n.kids) && Array.isArray(n.fr) && n.kids.length >= 2 && n.kids.length === n.fr.length &&
    n.fr.every((x: unknown) => typeof x === "number" && x > 0) && n.kids.every(isNode));

/** A layout from before boards: a tree of splits whose panes held several tabs, plus minimized tabs ({tab}).
 * Every tab becomes a pane; each old pane's active tab stays on screen, the rest start minimized. Null if `root` isn't
 * one. Returns the pane to focus too: the old focused pane's active tab. */
export function migrate(root: Raw, minimized: Raw, focusedPane: Raw): { board: Board; focused: string } | null {
  const panes: Raw[] = [];
  const walk = (n: Raw): boolean => {
    if (n?.type === "pane") return Array.isArray(n.tabs) && (panes.push(n), true);
    return n?.type === "split" && Array.isArray(n.children) && n.children.every(walk);
  };
  if (root?.type !== "split" || !walk(root)) return null;
  const b = board();
  let focused = "";
  for (const p of panes) {
    const tabs = (p.tabs as Raw[]).filter((t) => !retired(t) && isTab(t));
    const active = tabs[Math.max(0, Math.min(Number.isInteger(p.active) ? p.active : 0, tabs.length - 1))];
    for (const t of tabs) {
      b.items.push(t);
      if (t !== active) b.hidden.push(t.id);
    }
    if (p.id === focusedPane && active) focused = active.id;
  }
  for (const m of Array.isArray(minimized) ? minimized : []) if (isTab(m?.tab) && !retired(m.tab)) b.items.push(m.tab), b.hidden.push(m.tab.id);
  return { board: b, focused };
}

/** What a pane is, for its tile: each family has a shape of its own (KindTile). `agent`: the one running in a
 * terminal now, if known (else the one it last had). */
export type Family = "agent" | "process" | "document" | "canvas" | "window";
export const familyOf = (t: Tab, agent: string | null | undefined = t.kind === "term" ? t.agent : undefined): Family =>
  t.kind === "term" ? (agent ? "agent" : "process") :
  t.kind === "web" || t.kind === "db" ? "window" :
  t.kind === "file" && t.path.toLowerCase().endsWith(".excalidraw") ? "canvas" :
  "document";

/** A pane's place on screen, in px. */
export type Rect = { id: string; x: number; y: number; w: number; h: number };
export type Dir = "up" | "down" | "left" | "right";
const SLACK = 2; // px of rounding: panes that share an edge (across the gutter) may overlap by a hair

/** The pane ⇧⌘ + arrow moves the focus to, from `from`: of the panes past its edge that way, the closest ones that
 * line up with it (overlap on the other axis) win, the one focused last (`recent`, latest first) first, then the one
 * sharing most of the edge. If none line up, the nearest one diagonally. Undefined: nothing that way. */
export function neighbor(rects: Rect[], from: string, dir: Dir, recent: string[] = []): string | undefined {
  const f = rects.find((r) => r.id === from);
  if (!f) return;
  const across = dir === "left" || dir === "right";
  const gap = (r: Rect) => (dir === "right" ? r.x - (f.x + f.w) : dir === "left" ? f.x - (r.x + r.w) : dir === "down" ? r.y - (f.y + f.h) : f.y - (r.y + r.h));
  const overlap = (r: Rect) => (across ? Math.min(f.y + f.h, r.y + r.h) - Math.max(f.y, r.y) : Math.min(f.x + f.w, r.x + r.w) - Math.max(f.x, r.x));
  const ahead = rects.filter((r) => r.id !== from && gap(r) >= -SLACK);
  const lined = ahead.filter((r) => overlap(r) > SLACK);
  if (lined.length) {
    const near = Math.min(...lined.map(gap));
    const seen = (r: Rect) => (recent.includes(r.id) ? recent.indexOf(r.id) : Infinity);
    return lined.filter((r) => gap(r) <= near + SLACK).sort((a, b) => seen(a) - seen(b) || overlap(b) - overlap(a) || a.y - b.y || a.x - b.x)[0].id;
  }
  const mid = (r: Rect) => [r.x + r.w / 2, r.y + r.h / 2];
  const [fx, fy] = mid(f);
  const dist = (r: Rect) => Math.hypot(mid(r)[0] - fx, mid(r)[1] - fy);
  return ahead.sort((a, b) => dist(a) - dist(b))[0]?.id;
}
