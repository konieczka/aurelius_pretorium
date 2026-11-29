// Boards: a workspace's saved arrangements of panes. Pure (no DOM / Tauri) so storage parsing, migration and the
// ownership rules can be unit-tested; workspaces.svelte.ts does the windows and storage around them.
import * as L from "./layout";
import { paletteOverride, type Palette } from "./palette";

// Names for what an id string stands for (not enforced: they read the same to the compiler).
export type WsId = string;
export type BoardId = string;
/** A window's label ("main", "w-1a2b3c4d"). */
export type WinLabel = string;

export type BoardMeta = { id: BoardId; name: string };
/** A workspace: its folder for good, its boards (at least one once migrated), and the one shown most recently. */
export type Meta = { id: WsId; name: string; palette?: Palette; folder: string; boards: BoardMeta[]; last: BoardId };
/** A board's panes as stored (`board:<id>`). drafts = unsaved editor text (tab id -> text) while no window shows it. */
export type Layout = { board: L.Board; focused: string; drafts?: Record<string, string> };
/** A window's workspace tabs, and which board it shows for each. */
export type Win = { open: WsId[]; active: WsId; board: Record<WsId, BoardId> };

const str = (v: unknown): v is string => typeof v === "string";

/** The `workspaces` list. An entry from before boards comes back with `boards: []`: it needs `migrate`. */
export function readMeta(raw: unknown): Meta[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((m): Meta[] => {
    if (!m || typeof m !== "object") return [];
    const { id, name, palette, folder, boards, last } = m as Record<string, unknown>;
    if (!str(id) || !str(name)) return [];
    const bs = Array.isArray(boards) ? boards.filter((b): b is BoardMeta => !!b && str(b.id) && str(b.name)).map((b) => ({ id: b.id, name: b.name })) : [];
    const own = paletteOverride(palette);
    return [{ id, name, ...(own ? { palette: own } : {}), folder: str(folder) ? folder : "", boards: bs, last: str(last) && bs.some((b) => b.id === last) ? last : (bs[0]?.id ?? "") }];
  });
}

/** A stored board, or null when it can't be read (it then starts empty). */
export function readLayout(raw: unknown): Layout | null {
  if (!raw || typeof raw !== "object") return null;
  const l = raw as Record<string, unknown>;
  const board = L.readBoard(l.board as never);
  if (!board) return null;
  const drafts = l.drafts && typeof l.drafts === "object" ? (l.drafts as Record<string, string>) : undefined;
  return { board, focused: str(l.focused) ? l.focused : "", ...(drafts ? { drafts } : {}) };
}

export function readWin(raw: unknown): Win | null {
  if (!raw || typeof raw !== "object") return null;
  const w = raw as Record<string, unknown>;
  if (!Array.isArray(w.open)) return null;
  const board = w.board && typeof w.board === "object" ? Object.fromEntries(Object.entries(w.board).filter(([, v]) => str(v))) : {};
  return { open: w.open.filter(str), active: str(w.active) ? w.active : "", board: board as Record<string, string> };
}

/** A workspace's layout from before boards (`ws:<id>`): v2 `{v: 2, folder, board, focused, drafts?}`, or before that
 * a tree of split panes `{folder, root, minimized, focused}`. An old tree whose panes can't be read still keeps its
 * folder (the board starts empty); a broken v2 one is dropped (null). */
export function readLegacy(raw: unknown): (Layout & { folder: string }) | null {
  if (!raw || typeof raw !== "object") return null;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const l = raw as any;
  const tree = l.v === 2 ? null : L.migrate(l.root, l.minimized, l.focused);
  const board = tree ? tree.board : l.v === 2 ? L.readBoard(l.board) : L.board();
  if (!board) return null;
  return {
    folder: str(l.folder) ? l.folder : "",
    board,
    focused: tree ? tree.focused : str(l.focused) ? l.focused : "",
    ...(l.drafts && typeof l.drafts === "object" ? { drafts: l.drafts } : {}),
  };
}

/** A workspace from before boards, with the layout it had (`ws:<id>`, already read), as one board named "Main". */
export function migrate(m: Meta, old: (Layout & { folder: string }) | null, id: string): { meta: Meta; layout: Layout } {
  const { folder = m.folder, ...layout } = old ?? { board: L.board(), focused: "" };
  return { meta: { ...m, folder, boards: [{ id, name: "Main" }], last: id }, layout };
}

/** Windows in the order they're numbered: "main" is Window 1, the others follow by label. */
export const windowOrder = (labels: WinLabel[]): WinLabel[] =>
  [...new Set(labels)].sort((a, b) => (a === "main" ? -1 : b === "main" ? 1 : a.localeCompare(b)));

/** Label of the window (of `wins`, the others') showing board `id`, or "". */
export function ownerOf(wins: [WinLabel, Win][], id: BoardId): WinLabel {
  return wins.find(([, w]) => w.open.some((ws) => w.board[ws] === id))?.[0] ?? "";
}

/** The board workspace `m` opens on: its last one if nobody has it, else the first free one, else none. */
export function pickBoard(m: Meta, taken: (id: BoardId) => boolean): BoardId | undefined {
  if (m.last && !taken(m.last)) return m.last;
  return m.boards.find((b) => !taken(b.id))?.id;
}

/** "Board 2", "Board 3"…: the first that isn't taken (2 up, as a workspace's first board is "Main"). */
export function nextName(names: string[]): string {
  let n = 2;
  while (names.includes(`Board ${n}`)) n++;
  return `Board ${n}`;
}

/** "Same layout": the arrangement again with new tabs. Terminals start fresh in the same folders (no agent: a running
 * process isn't copied); files, diffs, pages and databases reopen. */
export function cloneBoard(b: L.Board, focused: string, uid: () => string): Layout {
  const ids = new Map(b.items.map((t) => [t.id, uid()]));
  const re = (id: string) => ids.get(id) ?? id;
  const items = b.items.map((t): L.Tab => {
    const id = re(t.id);
    if (t.kind === "term") return { id, kind: "term", cwd: t.cwd };
    return { ...structuredClone(t), id };
  });
  const tree = (n: L.Node): L.Node => (typeof n === "string" ? re(n) : { dir: n.dir, kids: n.kids.map(tree), fr: [...n.fr] });
  return {
    board: { items, hidden: b.hidden.map(re), preset: b.preset, sizes: structuredClone(b.sizes), ...(b.tree !== undefined ? { tree: tree(b.tree) } : {}) },
    focused: re(focused),
  };
}
