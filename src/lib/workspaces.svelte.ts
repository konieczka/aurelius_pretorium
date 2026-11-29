import { invoke } from "@tauri-apps/api/core";
import { cursorPosition, getCurrentWindow, LogicalPosition, Window } from "@tauri-apps/api/window";
import { emit, emitTo, listen } from "@tauri-apps/api/event";
import { getAllWebviewWindows, getCurrentWebviewWindow, WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { ask, message, open } from "@tauri-apps/plugin-dialog";
import * as L from "./layout";
import * as B from "./boards";
import { activate as activateTab, allTabs, app, dispose, load, openWorkspace, restoreTab, store, tabOwner } from "./state.svelte";
import { focusTerm } from "./Terminal.svelte";
import { closeUsage } from "./usageView.svelte";
import { closeSkills } from "./skillsView.svelte";
import { closeAgents } from "./agentsView.svelte";
import { closeSettings } from "./settingsView.svelte";
import { closeMcp } from "./mcpView.svelte";
import { closeWar } from "./warView.svelte";
import { closeForum } from "./forumView.svelte";
import { draftOf, queueDraft } from "./Editor.svelte";
import { pick } from "./QuickPick.svelte";
import { shells } from "./agents.svelte";
import { applyWorkspacePalette, cssHex, theme } from "./theme.svelte";
import { paletteOverride, resolvePalette, type Palette } from "./palette";

// A workspace is one folder, for good, and one or more boards: named arrangements of panes on it (boards.ts). A
// workspace without a folder ("" — the first run, or every other one deleted) shows the welcome screen until one is
// opened in it. A window has workspace tabs and shows one board of each; a board is in at most one window at a time,
// and only that window writes it. Shells live in the backend, so a board's terminals keep running while no window
// shows it, and re-attach (their output replayed) when one does.
// Storage (localStorage, shared by all windows):
//   "workspaces"   [{id, name, palette?, folder, boards: [{id, name}], last}] in creation order; any window writes it,
//                  re-reading it first (updateMeta). `palette`: the workspace's own colour scheme, absent = the global
//                  one (theme.svelte.ts). `last`: the board shown most recently, which it opens on.
//   "board:<id>"   {v: 3, board, focused, drafts?}; written only by the window showing it. drafts = unsaved editor text
//                  (tab id -> text) carried while no window shows it.
//   "win:<label>"  {open, active, board: {wsId: boardId}}: a window's workspace tabs and the board it shows of each.
//                  Removed when the window is closed, kept on quit, so on the next launch the main window reopens the
//                  others.
// Before boards (v2): "ws:<id>" {v: 2, folder, board, focused, drafts?}, one board per workspace, and before that a
// tree of split panes; both become the workspace's board "Main" on launch (migrateAll).
type Layout = B.Layout;
const fresh = (tabs: L.Tab[] = []): Layout => ({ board: L.board(tabs), focused: tabs[0]?.id ?? "" });

const loadMeta = () => B.readMeta(load<unknown>("workspaces", []));
const loadLayout = (board: string) => B.readLayout(load<unknown>("board:" + board, null));
const loadWin = (key: string) => B.readWin(load<unknown>(key, null));


export const ws = $state({
  all: [] as B.Meta[], // read in init(): at module load, an import cycle back to state.svelte can leave `store` unset
  open: [] as string[],
  active: "",
  board: {} as Record<string, string>, // workspace id -> the board this window shows of it (for each in `open`)
  incoming: "", // workspace being dragged over this window's bar (another window's tear-off): drop merges it here
});

const win = getCurrentWindow();
const held = new Map<string, Layout>(); // boards of this window's open but inactive workspaces, by board id

const saveMeta = () => store.set("workspaces", JSON.stringify(ws.all));
/** Change the workspace list as it is in storage now: another window may have changed it since we read it. */
function updateMeta(change: (all: B.Meta[]) => void) {
  ws.all = loadMeta();
  change(ws.all);
  saveMeta();
}
const metaOf = (id: string) => ws.all.find((m) => m.id === id);
const withMeta = (id: string, change: (m: B.Meta) => void) =>
  updateMeta((all) => {
    const m = all.find((m) => m.id === id);
    if (m) change(m);
  });
const snapshot = (): Layout => ({ board: app.board, focused: app.focused });
const stored = (l: Layout) => JSON.stringify({ v: 3, board: l.board, focused: l.focused, ...(l.drafts ? { drafts: l.drafts } : {}) });
const current = () => ws.board[ws.active] ?? "";
export const nameOf = (id: string) => metaOf(id)?.name ?? "";
export const boardsOf = (id: string): B.BoardMeta[] => metaOf(id)?.boards ?? [];
export const boardName = (board: string) => ws.all.flatMap((m) => m.boards).find((b) => b.id === board)?.name ?? "";
/** The workspace board `board` belongs to. */
export const workspaceOfBoard = (board: string) => ws.all.find((m) => m.boards.some((b) => b.id === board))?.id ?? "";
const titleOf = (id: string) => (boardsOf(id).length > 1 ? `${nameOf(id)} — ${boardName(ws.board[id])}` : nameOf(id));

/** Workspace `id`'s own palette, or undefined when it follows the global palette. */
export const paletteOf = (id: string): Palette | undefined => paletteOverride(metaOf(id)?.palette);

/** The palette workspace `id` is shown in: its own, else the global fallback. */
export const effectivePaletteOf = (id: string): Palette => resolvePalette(paletteOf(id), theme.globalPalette);

/** Give workspace `id` its own palette, or clear it (null) so it follows the global palette again. */
export function setWorkspacePalette(id: string, palette: Palette | null) {
  withMeta(id, (m) => {
    if (palette) m.palette = palette;
    else delete m.palette;
  });
  if (id === ws.active) applyWorkspacePalette(palette);
}

// This window is going away (closed, reloaded, quitting) and has put its boards in storage with their unsaved edits
// (parkAll): from here on nothing may overwrite that.
let leaving = false;

const winValue = (): B.Win => ({ open: ws.open, active: ws.active, board: Object.fromEntries(ws.open.map((id) => [id, ws.board[id]])) });

/** Persist the active board and this window's tabs (run as an effect: re-runs on any layout change). */
export function save() {
  if (!ws.active || leaving) return;
  store.set("board:" + current(), stored(snapshot()));
  store.set("win:" + win.label, JSON.stringify(winValue()));
}

/** The other windows' tabs, by label. */
function otherWins(): [string, B.Win][] {
  const out: [string, B.Win][] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const k = localStorage.key(i)!;
    if (!k.startsWith("win:") || k === "win:" + win.label) continue;
    const w = loadWin(k);
    if (w) out.push([k.slice(4), w]);
  }
  return out;
}

/** Label of the other window showing board `board`, if any. */
export const boardWindow = (board: string) => B.ownerOf(otherWins(), board);
/** How the window `label` is called: Window 1 is the main one, the others numbered in label order. */
export function windowNumber(label: string) {
  return B.windowOrder(["main", win.label, ...otherWins().map(([l]) => l)]).indexOf(label) + 1;
}
/** Labels of the other windows that have workspace `id` open (on any of its boards). */
export const workspaceWindows = (id: string) => otherWins().flatMap(([label, w]) => (w.open.includes(id) ? [label] : []));
/** Whether this window shows board `board` (in any of its workspace tabs). */
export const shownHere = (board: string) => !!board && ws.open.some((id) => ws.board[id] === board);
const shownAnywhere = (board: string) => shownHere(board) || !!boardWindow(board);
/** A board of workspace `id` that no window shows, other than `but`. */
const freeBoard = (id: string, but = "") => (metaOf(id) ? B.pickBoard(metaOf(id)!, (b) => b === but || shownAnywhere(b)) : undefined);
/** Whether workspace `id` has a board no window shows. */
export const hasFreeBoard = (id: string) => !!freeBoard(id);

/** Where board `board` is, as the bar, its menus and the overview say it: `owner` = the other window showing it. */
export function boardPlace(board: string): { text: string; here: boolean; owner: string } {
  if (shownHere(board)) return { text: board === current() ? "Shown" : "This window", here: true, owner: "" };
  const owner = boardWindow(board);
  return { text: owner ? `Window ${windowNumber(owner)}` : "Free", here: false, owner };
}

/** Board `board` as it is now, wherever: shown or held here, or in storage (another window's, which saves it on every
 * change, or a free one's). */
export function layoutOf(board: string): Layout | null {
  if (board && board === current()) return snapshot();
  return held.get(board) ?? loadLayout(board);
}

/** A new board of workspace `id` (shown nowhere yet), empty unless `layout` is given. */
function addBoard(id: string, layout: Layout = fresh()): string {
  const board = L.uid();
  store.set("board:" + board, stored(layout));
  withMeta(id, (m) => m.boards.push({ id: board, name: B.nextName(m.boards.map((b) => b.name)) }));
  return board;
}

const setLast = (id: string, board: string) => metaOf(id)?.last !== board && withMeta(id, (m) => (m.last = board));

/** Show workspace `id` in this window, on board `board` (default: the one it shows here, else a free one, else a new
 * one), adding the workspace to the tab bar if needed. A board of the workspace left behind is saved and freed. */
export function activate(id: string, board?: string) {
  const target = board ?? ws.board[id] ?? freeBoard(id) ?? addBoard(id);
  if (id === ws.active && target === current()) return;
  let left: L.Tab[] = [];
  if (id === ws.active) left = park(current()); // another board of this workspace: let this one go
  else {
    if (ws.active) held.set(current(), snapshot()), save();
    const had = ws.board[id]; // a background tab's board, given up for another one
    if (had && had !== target) (left = park(had)), held.delete(had);
  }
  const l = held.get(target) ?? loadLayout(target) ?? fresh();
  held.delete(target);
  for (const [tab, text] of Object.entries(l.drafts ?? {})) queueDraft(tab, text);
  if (!ws.open.includes(id)) ws.open.push(id);
  ws.active = id;
  ws.board[id] = target;
  app.board = l.board;
  app.focused = l.focused;
  const folder = metaOf(id)?.folder ?? "";
  if (folder) openWorkspace(folder); // also seeds a terminal into an empty layout
  else app.workspace = "";
  for (const t of left) dispose(t, false); // after the swap: their views are off screen now
  setLast(id, target);
  applyWorkspacePalette(paletteOf(id) ?? null); // this workspace's own palette, else the global fallback
  win.setTitle(titleOf(id));
  save();
}

/** Every tab of board `board`, minimized ones included (see layoutOf). */
export const tabsOn = (board: string): L.Tab[] => (board && board === current() ? allTabs() : (layoutOf(board)?.board.items ?? []));

/** Every tab of workspace `id`, on all its boards. */
export const tabsIn = (id: string): L.Tab[] => boardsOf(id).flatMap((b) => tabsOn(b.id));

/** The board (and its workspace) that has tab `tabId`. */
export function boardOfTab(tabId: string): { ws: string; board: string } | undefined {
  for (const m of ws.all) for (const b of m.boards) if (tabsOn(b.id).some((t) => t.id === tabId)) return { ws: m.id, board: b.id };
}

/** "Workspace / Board" for a tab on board `board` of workspace `id`; just the workspace's name while it has one board. */
export const placeOfTab = (id: string, tabId: string, board = boardOfTab(tabId)?.board) =>
  boardsOf(id).length > 1 && board ? `${nameOf(id)} / ${boardName(board)}` : nameOf(id);

/** Every board's tabs, by workspace and board (fleetRows' input). */
export const boardTabs = () => ws.all.flatMap((m) => m.boards.map((b) => ({ id: m.id, board: b.id, tabs: tabsOn(b.id) })));

/** The folder workspace `id`'s sidebar shows. */
export const folderOf = (id: string): string => (id === ws.active ? app.workspace : (metaOf(id)?.folder ?? ""));

/** Bring up tab `tabId` of workspace `id`: in the window that shows its board, else here. */
export async function showTab(id: string, tabId: string) {
  const board = boardOfTab(tabId)?.board;
  const other = board && boardWindow(board);
  if (other) {
    await emitTo(other, "show-tab", { id, board, tab: tabId });
    return focusWindow(other);
  }
  activate(id, board);
  reveal(tabId);
}

function reveal(tabId: string) {
  closeUsage(), closeSkills(), closeAgents(), closeSettings(), closeMcp(), closeWar(), closeForum(); // the panes come back from a full-page view

  if (app.board.hidden.includes(tabId)) restoreTab(tabId);
  else activateTab(tabId);
  setTimeout(() => focusTerm(tabId)); // a terminal that was already its pane's active one doesn't remount (and focus)
}

const focusWindow = async (label: string) => (await Window.getByLabel(label))?.setFocus();

/** Open workspace `id` here, on a board no window has. When every one is in another window: a new board, or that
 * window brought up. */
export async function openHere(id: string) {
  if (ws.open.includes(id)) return activate(id);
  const board = freeBoard(id);
  const other = workspaceWindows(id)[0];
  if (board || !other) return activate(id, board);
  const v = await pick(`Every board of “${nameOf(id)}” is open in another window`, [
    { label: "New Board", detail: "An empty board of it, here", value: "new" },
    { label: `Go to Window ${windowNumber(other)}`, value: "go" },
  ]);
  if (v === "new") activate(id, addBoard(id));
  else if (v === "go") focusWindow(other);
}

/** Show board `board` here. One another window has is brought up there instead, unless `pull`: then it comes here. */
export async function openBoard(board: string, pull = false) {
  const id = workspaceOfBoard(board);
  if (!id) return;
  const other = boardWindow(board);
  if (!other) return activate(id, board);
  if (!pull) return focusWindow(other);
  // The other window lets go of it first (saving it), then hands it over: only one window ever writes a board.
  const done = new Promise<boolean>((resolve) => {
    const timeout = setTimeout(() => resolve(false), 1500);
    pulls.set(board, () => (clearTimeout(timeout), resolve(true)));
  });
  await emitTo(other, "give-board", { board, to: win.label });
  if (!(await done)) message(`The window with “${boardName(board)}” didn't answer. Try again, or switch to it there.`, { kind: "warning" });
  pulls.delete(board);
}
const pulls = new Map<string, () => void>();

/** Stop showing board `board` here (another window takes it): its workspace switches to another free board, else its
 * tab closes, else (the window's only tab) it gets a new empty board. */
function letGo(board: string) {
  const id = workspaceOfBoard(board);
  if (!id || ws.board[id] !== board) return;
  const other = freeBoard(id);
  if (id === ws.active && (other || ws.open.length === 1)) return activate(id, other ?? addBoard(id));
  if (!other) return release(id);
  const tabs = park(board);
  held.delete(board);
  ws.board[id] = other;
  for (const t of tabs) dispose(t, false);
  save();
}

const base = (folder: string) => folder.slice(folder.lastIndexOf("/") + 1) || folder;
const defaultName = (name: string) => /^Workspace \d+$/.test(name);
const freeName = () => {
  let n = 1;
  while (ws.all.some((m) => m.name === `Workspace ${n}`)) n++;
  return `Workspace ${n}`;
};
/** A new workspace in the list, its one board "Main" holding `layout`. */
function newMeta(name: string, folder: string, layout: Layout): { id: string; board: string } {
  const id = L.uid(), board = L.uid();
  store.set("board:" + board, stored(layout));
  updateMeta((all) => all.push({ id, name, folder, boards: [{ id: board, name: "Main" }], last: board }));
  return { id, board };
}

/** A new workspace on `folder` ("" = none yet: the welcome screen), named after it. */
export function createWorkspace(folder = "") {
  const { id, board } = newMeta(folder ? base(folder) : freeName(), folder, fresh());
  activate(id, board);
}

/** Open `folder`: the workspace already on it if there is one, else this one if it has no folder yet, else a new one. */
export function openFolder(folder: string) {
  const have = ws.all.find((m) => folderOf(m.id) === folder);
  if (have) return openHere(have.id);
  if (ws.active && !app.workspace) {
    const id = ws.active;
    withMeta(id, (m) => (m.folder = folder));
    openWorkspace(folder);
    if (defaultName(nameOf(id))) renameWorkspace(id, base(folder));
    return;
  }
  createWorkspace(folder);
}

/** The folder dialog, then openFolder. */
export async function pickFolder() {
  const dir = await open({ directory: true });
  if (typeof dir === "string") openFolder(dir);
}

export function renameWorkspace(id: string, name: string) {
  if (!name.trim()) return;
  withMeta(id, (m) => (m.name = name.trim()));
  if (id === ws.active) win.setTitle(titleOf(id));
}

/** A new board of workspace `id`, shown here: empty, or the arrangement of its board here again ("same"). */
export function createBoard(id: string, mode: "empty" | "same" = "empty") {
  const from = mode === "same" ? layoutOf(ws.board[id]) : null;
  activate(id, addBoard(id, from ? B.cloneBoard($state.snapshot(from.board) as L.Board, from.focused, L.uid) : fresh()));
}

export function renameBoard(board: string, name: string) {
  const id = workspaceOfBoard(board);
  if (!id || !name.trim()) return;
  withMeta(id, (m) => m.boards.forEach((b) => b.id === board && (b.name = name.trim())));
  if (id === ws.active) win.setTitle(titleOf(id));
}

/** Delete board `board` (not its workspace's last one, nor one another window shows). Its panes move to board
 * `moveTo`, or (none given) are closed, their shells too, once confirmed. Resolves to whether it was deleted. */
export async function deleteBoard(board: string, moveTo?: string) {
  const id = workspaceOfBoard(board);
  if (!id || boardsOf(id).length < 2) return false;
  if (boardWindow(board)) return message(`“${boardName(board)}” is open in another window. Delete it from there.`), false;
  const tabs = tabsOn(board);
  if (!moveTo && tabs.length) {
    const busy = tabs.filter((t) => shells.all[t.id]?.busy).length;
    const panes = tabs.length === 1 ? "its pane" : `its ${tabs.length} panes`;
    const working = busy ? ` ${busy === 1 ? "An agent is" : `${busy} agents are`} still working there.` : "";
    if (!(await ask(`Delete board “${boardName(board)}” and close ${panes}?${working}`, { kind: "warning", okLabel: "Delete" }))) return false;
  }
  if (ws.board[id] === board) {
    // Shown here: switch to another board first (the one the panes go to, if no other window has it)
    const to = moveTo && !boardWindow(moveTo) ? moveTo : freeBoard(id, board);
    if (!to) return message(`Every other board of “${nameOf(id)}” is open in another window.`), false;
    activate(id, to);
  }
  const l = layoutOf(board);
  held.delete(board);
  for (const t of l?.board.items ?? []) {
    if (moveTo) deliver(id, t, l?.drafts?.[t.id], moveTo);
    else dispose(t);
  }
  store.remove("board:" + board);
  withMeta(id, (m) => {
    m.boards = m.boards.filter((b) => b.id !== board);
    if (m.last === board) m.last = m.boards[0].id;
  });
  if (id === ws.active) win.setTitle(titleOf(id));
  return true;
}

/** Add `tab` to a layout, after its focused pane. */
function addTo(l: Layout, tab: L.Tab) {
  L.insertAfter(l.board, tab, l.focused);
  l.focused = tab.id;
}

/** Hand `tab` to board `board` of workspace `id` (default: its last one), wherever the board is: shown or held here,
 * shown in another window, or free. `draft`: the tab's unsaved editor text, which goes with it. */
function deliver(id: string, tab: L.Tab, draft?: string, board = metaOf(id)?.last ?? "") {
  if (shownHere(board) && draft !== undefined) queueDraft(tab.id, draft);
  if (board === current()) return addTo(snapshot(), tab);
  const h = held.get(board);
  if (h) return addTo(h, tab), store.set("board:" + board, stored(h)); // held ones are saved only when left
  const other = boardWindow(board);
  if (other) return void emitTo(other, "adopt-tab", { id, board, tab, draft });
  const l = loadLayout(board) ?? fresh();
  addTo(l, tab);
  if (draft !== undefined) l.drafts = { ...l.drafts, [tab.id]: draft };
  store.set("board:" + board, stored(l));
}

/** Take tab `tabId` off the board shown, to deliver it elsewhere. */
function take(tabId: string) {
  const f = L.findTab(app.board, tabId);
  if (!f) return null;
  const tab = $state.snapshot(f) as L.Tab;
  const draft = tab.kind === "file" ? draftOf(tab.id) : undefined; // unsaved edits go with it
  const next = L.remove(app.board, tabId);
  if (app.focused === tabId) app.focused = next;
  dispose(tab, false);
  return { tab, draft };
}

/** Move a tab of the board shown to workspace `to` (its last board; "" = a new workspace, opened in the background
 * here). A terminal's shell keeps running and re-attaches there. */
export function moveTabTo(tabId: string, to: string) {
  const t = take(tabId);
  if (!t) return;
  const { tab, draft } = t;
  if (to) return deliver(to, tab, draft);
  const l = fresh([tab]);
  const { id, board } = newMeta(freeName(), (tab.kind === "term" ? tabOwner(tab) : "") || app.workspace, l);
  held.set(board, l);
  ws.board[id] = board;
  ws.open.push(id);
  if (draft !== undefined) queueDraft(tab.id, draft);
  save();
}

/** The active workspace's board `delta` places from the one shown (wrapping), or its `n`th (1-based) with `n`. */
function boardBy(delta: number, n?: number) {
  const bs = boardsOf(ws.active);
  const i = n !== undefined ? n - 1 : (bs.findIndex((b) => b.id === current()) + delta + bs.length) % bs.length;
  return bs[i]?.id;
}
/** ⌘1–9 (`n`) and ⌃⌘←/→ (`delta`): show that board (or bring up the window that has it). */
export function stepBoard(delta: number, n?: number) {
  const b = boardBy(delta, n);
  if (b && b !== current()) openBoard(b);
}
/** ⌃⇧⌘←/→: move the focused pane to the board before or after this one. */
export function moveFocusedToBoard(delta: number) {
  const b = boardBy(delta);
  if (b && b !== current() && app.focused) moveTabToBoard(app.focused, b);
}

/** Move a tab of the board shown to another board of its workspace ("" = a new one, left in the background). */
export function moveTabToBoard(tabId: string, board: string) {
  if (!L.findTab(app.board, tabId)) return;
  const target = board || addBoard(ws.active);
  const t = take(tabId);
  if (t) deliver(ws.active, t.tab, t.draft, target);
}

/** Move tab `tabId` from board `from` to board `to` of the same workspace (the overview's drag). A board another
 * window shows can't give one up from here: that window writes it. */
export function moveTabBetween(tabId: string, from: string, to: string) {
  if (from === to || boardWindow(from) || workspaceOfBoard(from) !== workspaceOfBoard(to)) return;
  let moved: { tab: L.Tab; draft?: string } | null = null;
  if (from === current()) moved = take(tabId);
  else {
    const l = layoutOf(from);
    const f = l && L.findTab(l.board, tabId);
    if (!l || !f) return;
    const tab = $state.snapshot(f) as L.Tab;
    const draft = l.drafts?.[tabId] ?? (tab.kind === "file" ? draftOf(tabId) : undefined);
    const next = L.remove(l.board, tabId);
    if (l.focused === tabId) l.focused = next;
    if (held.has(from)) dispose(tab, false); // its view lives in this window
    else {
      if (l.drafts) delete l.drafts[tabId];
      store.set("board:" + from, stored(l));
    }
    moved = { tab, draft };
  }
  if (moved) deliver(workspaceOfBoard(to), moved.tab, moved.draft, to);
}

/** Persist board `board` (shown or held here) with its unsaved editor text, so whichever window shows it next gets
 * both. Returns its tabs. */
function park(board: string): L.Tab[] {
  const l = board === current() ? snapshot() : held.get(board);
  if (!l) return [];
  const tabs = $state.snapshot(l.board.items) as L.Tab[];
  const drafts = Object.fromEntries(tabs.flatMap((t) => (t.kind === "file" && draftOf(t.id) !== undefined ? [[t.id, draftOf(t.id)!]] : [])));
  store.set("board:" + board, stored({ ...l, drafts }));
  return tabs;
}

/** Take workspace `id` out of this window. Its shells keep running and unsaved edits are kept for when it's shown again. */
function release(id: string) {
  const i = ws.open.indexOf(id);
  // Switch away first: leaving a workspace saves it (without drafts), which would overwrite what park stores.
  if (id === ws.active) activate(ws.open[i + 1] ?? ws.open[i - 1]);
  const board = ws.board[id];
  const tabs = park(board);
  held.delete(board);
  ws.open.splice(ws.open.indexOf(id), 1);
  delete ws.board[id];
  for (const t of tabs) dispose(t, false);
  save();
}

/** Close a workspace tab (the workspace stays in the list; reopen it from +). A window keeps at least one. */
export async function closeWorkspace(id: string) {
  if (ws.open.length > 1) release(id);
}

/** Delete `id` for good, once confirmed (unless another window has it open). Resolves to whether it was deleted. */
export async function deleteWorkspace(id: string) {
  if (workspaceWindows(id).length) return message(`“${nameOf(id)}” is open in another window. Delete it from there.`), false;
  if (!(await ask(`Delete workspace “${nameOf(id)}”? Its terminals will be closed and unsaved changes discarded.`, { kind: "warning" }))) return false;
  const boards = boardsOf(id).map((b) => b.id);
  const tabs = tabsIn(id);
  if (ws.open.includes(id)) {
    if (ws.open.length === 1) createWorkspace();
    release(id);
  }
  for (const t of tabs) dispose(t); // kills shells, also ones no window is showing
  for (const b of boards) store.remove("board:" + b), held.delete(b);
  updateMeta((all) => all.splice(all.findIndex((m) => m.id === id), 1));
  return true;
}

/** Whether board `board` can go to another window without leaving this one empty. */
export const canDetach = (id: string, board = ws.board[id]) =>
  !!board && !boardWindow(board) && (!shownHere(board) || ws.open.length > 1 || !!freeBoard(id, board));

/** Move board `board` (default: workspace `id`'s board here) into a new window next to this one (menu action; dragging
 * a tab out does this live, see tearOut). */
export async function openInNewWindow(id: string, board = ws.board[id]) {
  if (!canDetach(id, board)) return;
  if (shownHere(board)) boardsOf(id).length > 1 ? letGo(board) : release(id);
  const label = "w-" + L.uid().slice(0, 8);
  store.set("win:" + label, JSON.stringify({ open: [id], active: id, board: { [id]: board } } satisfies B.Win));
  try {
    // Sizes and positions from Tauri, not the DOM: WKWebView reports window.outerWidth/screenX as 0.
    const scale = await win.scaleFactor();
    const size = (await win.innerSize()).toLogical(scale);
    const here = (await win.outerPosition()).toLogical(scale);
    newWindow(label, { x: here.x + 40, y: here.y + 40, width: Math.max(size.width, 800), height: Math.max(size.height, 500) }, true, id);
  } catch (e) {
    newWindow(label, { width: 1400, height: 900 }, true, id);
    message(`Couldn't place the new window: ${e}`, { kind: "warning" });
  }
}

// Chrome-style tear-off: once a tab is dragged off the bar, its window follows the cursor until the mouse button is
// released. The following runs in the backend (follow_cursor), which tells us when it's dropped.

/** Start a tear-off of workspace `id` (its board here), or of its board `board` (dragging a board's pill). `grab` =
 * where the cursor sits in the follower's content area, logical px: `window` when this window itself goes (nothing
 * would be left here), else `tab`, on the new window's first tab. */
export async function tearOut(id: string, grabs: { window: { x: number; y: number }; tab: { x: number; y: number } }, board?: string) {
  const b = board ?? ws.board[id];
  if (!b || boardWindow(b)) return;
  // Nothing would be left here: the window itself goes
  const solo = !canDetach(id, b);
  const grab = solo ? grabs.window : grabs.tab;
  const scale = await win.scaleFactor();
  const titleBar = (await win.innerPosition()).y - (await win.outerPosition()).y;
  const [dx, dy] = [grab.x * scale, grab.y * scale + titleBar];
  let label = win.label;
  if (solo && (await win.isFullscreen())) return; // a full-screen window stays put
  if (!solo) {
    const size = (await win.innerSize()).toLogical(scale);
    const c = await cursorPosition();
    if (board) letGo(b);
    else release(id);
    label = "w-" + L.uid().slice(0, 8);
    store.set("win:" + label, JSON.stringify({ open: [id], active: id, board: { [id]: b } } satisfies B.Win));
    newWindow(label, { x: (c.x - dx) / scale, y: (c.y - dy) / scale, width: size.width, height: size.height, focus: false }, false, id);
  }
  invoke("follow_cursor", { label, id, source: win.label, dx, dy });
}

/** Our tear-off was released: over another window's bar (`target`, found by the backend) → merge into it, else the
 * follower stays where it was dropped. */
async function tearDropped({ label, target }: { label: string; target: string | null }) {
  if (!target) return focusWindow(label);
  if (label === win.label) return mergeInto(target);
  // The torn-off window holds the board (and its unsaved edits) now, so it merges itself. It may still be starting
  // up: it also checks this key on boot.
  store.set("merge:" + label, target);
  emitTo(label, "merge-into", target);
}

/** Move this window's active board into window `target`; an emptied window closes. */
async function mergeInto(target: string) {
  store.remove("merge:" + win.label);
  const id = ws.active, board = current();
  if (!id) return;
  if (ws.open.length > 1) release(id);
  else {
    park(board);
    ws.open = [];
    ws.active = "";
    ws.board = {};
    store.remove("win:" + win.label);
  }
  await emitTo(target, "adopt-workspace", { id, board });
  if (!ws.open.length) win.destroy();
}

/** Open a window for `label`. It starts hidden and the backend shows it (`show`: right away; else follow_cursor does,
 * for a tear-off): created visible while the app is in full screen, it would hang the app (see show_window). */
function newWindow(label: string, opts: { x?: number; y?: number; width: number; height: number; focus?: boolean }, show = true, forId?: string) {
  // Background = the surface of the palette the new window will show (its workspace's own, else the global),
  // so a torn-off window doesn't flash white (or another workspace's colour) while loading.
  const pal = forId ? effectivePaletteOf(forId) : theme.palette;
  const el = document.createElement("div");
  el.dataset.palette = pal;
  el.hidden = true;
  document.documentElement.appendChild(el);
  let backgroundColor: string;
  try {
    backgroundColor = cssHex("--surface", el).slice(0, 7);
  } finally {
    el.remove();
  }
  const w = new WebviewWindow(label, {
    url: "/", title: "Pretorium", dragDropEnabled: false, focus: true, backgroundColor,
    // Same chrome as the main window (tauri.conf.json): the top bar is the title bar
    titleBarStyle: "overlay", hiddenTitle: true, trafficLightPosition: new LogicalPosition(18, 22),
    ...opts,
    visible: false,
  });
  if (show) w.once("tauri://created", () => invoke("show_window", { label }));
  w.once("tauri://error", (e) => {
    store.remove("win:" + label); // else its boards stay "open in another window" that doesn't exist
    message(`Couldn't open the window: ${JSON.stringify(e.payload)}`, { kind: "error" });
  });
  return w;
}

/** Reorder this window's workspace tabs: `id` takes `to`'s place. */
export function moveWorkspace(id: string, to: string) {
  const [i, j] = [ws.open.indexOf(id), ws.open.indexOf(to)];
  if (i < 0 || j < 0 || i === j) return;
  ws.open.splice(i, 1);
  ws.open.splice(j, 0, id);
}

/** Reorder workspace `id`'s boards: `board` takes `to`'s place. */
export function moveBoard(id: string, board: string, to: string) {
  withMeta(id, (m) => {
    const [i, j] = [m.boards.findIndex((b) => b.id === board), m.boards.findIndex((b) => b.id === to)];
    if (i >= 0 && j >= 0 && i !== j) m.boards.splice(j, 0, ...m.boards.splice(i, 1));
  });
}

/** Put every board of this window in storage with its unsaved edits (they reopen with them): the window is going away,
 * closed, reloaded or quitting. */
function parkAll() {
  save();
  leaving = true;
  for (const id of ws.open) park(ws.board[id]);
}

/** Quitting (or restarting, or closing the last window) stops every shell: ask first if agents are still working. */
async function confirmQuit(restart = false) {
  const n = Object.values(shells.all).filter((s) => s.busy).length;
  if (!n) return true;
  const [verb, Verb] = restart ? ["Restarting", "Restart"] : ["Quitting", "Quit"];
  return ask(`${n === 1 ? "An agent is" : `${n} agents are`} still working. ${verb} stops ${n === 1 ? "it" : "them"}.`, {
    title: `${Verb} Pretorium?`, kind: "warning", okLabel: Verb, cancelLabel: "Cancel",
  });
}

/** ⌘Q (the backend's Quit sends it to one window): ask, have every window store its boards, then quit. */
async function quit(restart = false) {
  if (!(await confirmQuit(restart))) return;
  let left = (await getAllWebviewWindows()).length;
  await new Promise<void>((done) => {
    const timeout = setTimeout(done, 1500); // a window that doesn't answer mustn't keep the app from quitting
    listen("parked", () => --left || (clearTimeout(timeout), done())).then(() => emit("park"));
  });
  invoke("quit", { restart });
}

/** Restart into a freshly installed update, the way ⌘Q quits (agents asked about, unsaved edits kept). */
export const restartApp = () => quit(true);

/** Start this window's workspaces. If what's stored can't be used, offer to start over instead of a blank window. */
export async function initWorkspaces() {
  try {
    init();
  } catch (e) {
    console.error(e);
    const reset = await ask(`Pretorium couldn't restore your workspaces (${e}).\n\nReset them? Your files and folders aren't touched; open tabs and layouts are.`, {
      title: "Couldn't restore workspaces", kind: "error", okLabel: "Reset", cancelLabel: "Quit",
    });
    if (!reset) return invoke("quit");
    for (const k of Object.keys(localStorage)) if (k === "workspaces" || /^(ws|board|win|merge):/.test(k)) store.remove(k);
    location.reload();
  }
}

/** Workspaces from before boards: each one's layout becomes its board "Main". */
function migrateAll() {
  if (loadMeta().every((m) => m.boards.length)) return;
  updateMeta((all) => {
    for (const [i, m] of all.entries()) {
      if (m.boards.length) continue;
      const { meta, layout } = B.migrate(m, B.readLegacy(load<unknown>("ws:" + m.id, null)), L.uid());
      store.set("board:" + meta.last, stored(layout));
      store.remove("ws:" + m.id);
      all[i] = meta;
    }
  });
}

function init() {
  ws.all = loadMeta();
  // First run with workspaces: the single shared layout becomes "Workspace 1".
  if (!ws.all.length) {
    const id = L.uid();
    const folder = store.get("workspace") ?? "";
    const legacy = load<unknown>("layout", load<unknown>("layout:" + folder, null));
    ws.all = [{ id, name: "Workspace 1", folder: "", boards: [], last: "" }];
    saveMeta();
    store.set("ws:" + id, JSON.stringify({ folder, root: legacy, focused: "" })); // migrated just below
    store.set("win:main", JSON.stringify({ open: [id], active: id }));
  }
  // Only the main window migrates: it opens the others after this, so none of them reads the old format meanwhile.
  if (win.label === "main") migrateAll();
  // The main window always opens on launch, even if it was closed before quitting: then it becomes one of the windows
  // that were still open, rather than coming back with a workspace no window had.
  if (win.label === "main" && !store.get("win:main")) {
    const k = Object.keys(localStorage).find((k) => k.startsWith("win:"));
    if (k) store.set("win:main", store.get(k)!), store.remove(k);
  }

  // The boards this window had, unless another window has one now: then another free board of that workspace; with
  // none, the workspace is left out.
  const w = loadWin("win:" + win.label);
  for (const id of w?.open ?? []) {
    const m = metaOf(id);
    if (!m || ws.open.includes(id)) continue;
    const had = w!.board[id];
    const board = had && m.boards.some((b) => b.id === had) && !shownAnywhere(had) ? had : B.pickBoard(m, shownAnywhere);
    if (!board) continue;
    ws.open.push(id);
    ws.board[id] = board;
  }
  if (!ws.open.length) {
    const free = ws.all.find((m) => B.pickBoard(m, shownAnywhere));
    if (free) ws.open.push(free.id), (ws.board[free.id] = B.pickBoard(free, shownAnywhere)!);
  }
  // Everything else is open elsewhere: a fresh one. (Not a return: the listeners below, the close handler and
  // reopening last session's windows must still be set up.)
  if (!ws.open.length) createWorkspace();
  else activate(w && ws.open.includes(w.active) ? w.active : ws.open[0]);

  const here = getCurrentWebviewWindow();
  // Another window dropped one of its boards onto this one.
  here.listen<{ id: string; board: string }>("adopt-workspace", ({ payload }) => (activate(payload.id, payload.board), win.setFocus()));
  // Tear-offs: ours was released / we were torn off and dropped onto another window's bar.
  here.listen<{ label: string; target: string | null }>("tear-dropped", ({ payload }) => tearDropped(payload));
  here.listen<string | null>("merge-hint", ({ payload }) => (ws.incoming = payload ?? ""));
  here.listen<string>("merge-into", ({ payload }) => mergeInto(payload));
  here.listen<{ id: string; board: string; tab: L.Tab; draft?: string }>("adopt-tab", ({ payload: { id, board, tab, draft } }) => {
    if (shownHere(board)) return deliver(id, tab, draft, board);
    // Left this window in the meantime: it's in storage now (or another window's, which will pick it up from there)
    const l = loadLayout(board);
    if (!l) return;
    addTo(l, tab);
    if (draft !== undefined) l.drafts = { ...l.drafts, [tab.id]: draft };
    store.set("board:" + board, stored(l));
  });
  // The sidebar's Fleet in another window jumps to one of our tabs.
  here.listen<{ id: string; board: string; tab: string }>("show-tab", ({ payload }) => {
    if (!shownHere(payload.board)) return;
    activate(payload.id, payload.board);
    reveal(payload.tab);
  });
  // Another window pulls one of our boards over (openBoard): let go of it (which saves it), then hand it over.
  here.listen<{ board: string; to: string }>("give-board", ({ payload }) => {
    if (!shownHere(payload.board)) return;
    letGo(payload.board);
    emitTo(payload.to, "adopt-board", payload.board);
  });
  here.listen<string>("adopt-board", ({ payload }) => {
    if (!pulls.has(payload)) return; // we stopped waiting for it
    const id = workspaceOfBoard(payload);
    if (id) activate(id, payload);
    pulls.get(payload)?.();
  });
  const merge = store.get("merge:" + win.label);
  if (merge) mergeInto(merge);

  // Names, boards, deletions and palette changes made in other windows.
  window.addEventListener("storage", (e) => {
    if (e.key !== "workspaces") return;
    ws.all = loadMeta();
    if (!ws.active) return;
    applyWorkspacePalette(paletteOf(ws.active) ?? null);
    win.setTitle(titleOf(ws.active));
  });

  // Closing a window gives its boards back, unsaved edits included; the last window's are kept to reopen on launch
  // (closing it quits, so it asks about working agents first).
  win.onCloseRequested(async (event) => {
    const last = (await getAllWebviewWindows()).length <= 1;
    if (last && !(await confirmQuit())) return event.preventDefault();
    parkAll();
    if (!last) store.remove("win:" + win.label);
  });
  // Reload (⌘R): the editors go, their unsaved text comes back from storage.
  window.addEventListener("pagehide", () => leaving || parkAll());
  here.listen("quit-requested", () => quit());
  listen("park", () => (leaving || parkAll(), emit("parked")));

  // Reopen the other windows from last session (skipped when it's just the main window reloading).
  if (win.label === "main")
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i)!;
      if (!k.startsWith("win:") || k === "win:main") continue;
      const label = k.slice(4);
      WebviewWindow.getByLabel(label).then((existing) => existing || newWindow(label, { width: 1400, height: 900 }, true, loadWin(k)?.active || undefined));
    }
}
