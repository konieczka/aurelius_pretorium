// Boards: a workspace's saved arrangements of panes. Pure (no DOM / Tauri) so storage parsing, migration and the
// ownership rules can be unit-tested; workspaces.svelte.ts does the windows and storage around them.
import * as L from "./layout";
import { paletteOverride, type Palette } from "./palette";

export type BoardMeta = { id: string; name: string };
/** A workspace: its folder for good, its boards (at least one once migrated), and the one shown most recently. */
export type Meta = { id: string; name: string; palette?: Palette; folder: string; boards: BoardMeta[]; last: string };
/** A board's panes as stored (`board:<id>`). drafts = unsaved editor text (tab id -> text) while no window shows it. */
export type Layout = { board: L.Board; focused: string; drafts?: Record<string, string> };
/** A window's workspace tabs, and which board it shows for each. */
export type Win = { open: string[]; active: string; board: Record<string, string> };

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

/** A workspace from before boards, with the layout it had (`ws:<id>`, already read), as one board named "Main". */
export function migrate(m: Meta, old: (Layout & { folder: string }) | null, id: string): { meta: Meta; layout: Layout } {
  const { folder = m.folder, ...layout } = old ?? { board: L.board(), focused: "" };
  return { meta: { ...m, folder, boards: [{ id, name: "Main" }], last: id }, layout };
}

/** Label of the window (of `wins`, the others') showing board `id`, or "". */
export function ownerOf(wins: [string, Win][], id: string): string {
  return wins.find(([, w]) => w.open.some((ws) => w.board[ws] === id))?.[0] ?? "";
}

/** The board workspace `m` opens on: its last one if nobody has it, else the first free one, else none. */
export function pickBoard(m: Meta, taken: (id: string) => boolean): string | undefined {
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
