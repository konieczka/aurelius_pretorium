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
  | { id: string; kind: "web"; url: string; title?: string; project?: string; folder?: string }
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
export type Preset = "auto" | "cols" | "main" | "grid" | "focus";
export const PRESETS: Preset[] = ["auto", "cols", "main", "grid", "focus"];
/** Track sizes (fractions) the user dragged, per preset and pane count: `${preset}:${n}` → columns, rows. */
export type Sizes = Record<string, { cols: number[]; rows: number[] }>;
export type Board = { items: Tab[]; hidden: string[]; preset: Preset; sizes: Sizes };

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

/** Add `tab` right after `after` (or at the end). */
export function insertAfter(b: Board, tab: Tab, after?: string) {
  const i = after ? b.items.findIndex((t) => t.id === after) : -1;
  b.items.splice(i < 0 ? b.items.length : i + 1, 0, tab);
}

/** Take `id` out. Returns the pane to focus instead: the next one on screen, else the one before. */
export function remove(b: Board, id: string): string {
  const i = b.items.findIndex((t) => t.id === id);
  if (i < 0) return "";
  b.items.splice(i, 1);
  b.hidden = b.hidden.filter((h) => h !== id);
  const on = (t: Tab) => !b.hidden.includes(t.id);
  return (b.items.slice(i).find(on) ?? b.items.slice(0, i).findLast(on))?.id ?? "";
}

/** Two panes trade places. */
export function swap(b: Board, a: string, c: string) {
  const [i, j] = [b.items.findIndex((t) => t.id === a), b.items.findIndex((t) => t.id === c)];
  if (i < 0 || j < 0 || i === j) return;
  [b.items[i], b.items[j]] = [b.items[j], b.items[i]];
}

/** Park a pane in the workspace bar (its shell keeps running). Returns the pane to focus instead. */
export function minimize(b: Board, id: string): string {
  if (!findTab(b, id) || b.hidden.includes(id)) return "";
  b.hidden.push(id);
  const i = b.items.findIndex((t) => t.id === id);
  const on = (t: Tab) => !b.hidden.includes(t.id);
  return (b.items.slice(i).find(on) ?? b.items.slice(0, i).findLast(on))?.id ?? "";
}

export const restore = (b: Board, id: string) => void (b.hidden = b.hidden.filter((h) => h !== id));

/** A file or folder moved from `from` to `to`: re-point file tabs at it or inside it. */
export function movePath(b: Board, from: string, to: string) {
  for (const t of b.items) if (t.kind === "file" && (t.path === from || t.path.startsWith(from + "/"))) t.path = to + t.path.slice(from.length);
}

// Shape checks for layouts read back from storage: a bad one (a newer version's, a broken write) is dropped for a
// fresh one instead of breaking the window.
type Raw = any;
const str = (v: unknown) => typeof v === "string";
export const isTab = (t: Raw): t is Tab =>
  !!t && str(t.id) && (t.kind === "term" ? str(t.cwd) : t.kind === "web" ? str(t.url) : t.kind === "db" ? str(t.name) && str(t.target?.engine) && str(t.target?.root) : (t.kind === "file" || t.kind === "diff") && str(t.path));
const retired = (t: Raw) => t?.kind === "war"; // the War Table, now a view of its own (like Usage)

/** A stored board, cleaned: tabs of kinds that are gone dropped, sizes and preset checked. Null if it isn't one. */
export function readBoard(b: Raw): Board | null {
  if (!b || !Array.isArray(b.items)) return null;
  const items = b.items.filter((t: Raw) => !retired(t));
  if (!items.every(isTab)) return null;
  const ids = new Set(items.map((t: Tab) => t.id));
  const sizes: Sizes = {};
  for (const [k, v] of Object.entries((b.sizes ?? {}) as Record<string, Raw>))
    if (Array.isArray(v?.cols) && Array.isArray(v?.rows) && [...v.cols, ...v.rows].every((x: unknown) => typeof x === "number" && x > 0)) sizes[k] = { cols: v.cols, rows: v.rows };
  return {
    items,
    hidden: Array.isArray(b.hidden) ? b.hidden.filter((h: unknown) => str(h) && ids.has(h as string)) : [],
    preset: PRESETS.includes(b.preset) ? b.preset : "auto",
    sizes,
  };
}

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
