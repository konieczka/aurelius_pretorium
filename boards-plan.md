# Boards: implementation plan

Design: https://claude.ai/artifact/GDokFbfyL2856stCjHygqD (decisions settled there). Branch `feat/boards`, worktree
`../fleet_command-boards`.

The War Table named below (`War*`, `/e2e/war`) has since been removed; its E2E page is now `/e2e/app`.

A workspace (folder, name, palette) has one or more **boards**. A board is today's `L.Board` plus its focused pane and
drafts. A window shows one board per open workspace tab; a board is in at most one window, and only that window writes
it. One pane lives on one board. The sidebar stays per window, the palette per workspace.

The type keeps its name: `L.Board` is already "a workspace's panes". Nothing in `layout.ts`, `Board.svelte` or the
backend changes shape; the work is in who owns which board.

## Storage (v3)

```
workspaces     [{id, name, palette?, folder, boards: [{id, name}], last}]   any window; re-read before every write
board:<id>     {v: 3, board, focused, drafts?}                               only the window showing it
win:<label>    {open: [wsId], active, board: {[wsId]: boardId}}             that window
```

- `folder` moves from `ws:<id>` into the workspace entry: it's set once and every window needs it (`folderOf`).
- `last`: the board most recently shown, where a pane moved from another workspace lands and which a workspace opens on.
- Migration, once, in `init()` before anything reads layouts: each entry without `boards` reads its `ws:<id>` through
  the existing `loadLayout` (so v1 trees still go through `L.migrate`), gets one board "Main" written to `board:<new>`,
  and `ws:<id>` is removed. A `win:` without `board` means each workspace's `last`.
- `loadMeta` must keep the new fields (today it rebuilds entries as `{id, name, palette}` and would drop them).
- Every meta change goes through one `updateMeta(fn)`: `ws.all = loadMeta(); fn(ws.all); saveMeta()`. Two windows adding
  boards at once then can't drop one. Rename, palette, create and delete workspace move onto it too.

## Code map

New pure module **`src/lib/boards.ts`** (no Tauri imports, so `bun test` covers it), with `boards.test.ts`:

| Function | Does |
| --- | --- |
| `readMeta(raw)` | Defensive parse of `workspaces`, v3 fields included |
| `migrate(meta, layout, uid)` | A v2 entry + its layout → v3 entry + `board:` value |
| `readWin(raw)` | `win:` value, `board` map defaulted |
| `ownerOf(wins, boardId)` | Label of the window showing a board, from all `win:` values but ours |
| `pickBoard(meta, owned)` | Board a workspace opens on in a window: `last` if free, else the first free, else none |
| `cloneBoard(board, uid)` | "Same layout": new tab ids, terminals as fresh shells in the same `cwd` (no `agent`), files, diffs, pages and databases reopened; `tree`, `sizes`, `hidden` remapped |
| `nextName(names)` | "Board 2", "Board 3"… |

**`src/lib/workspaces.svelte.ts`** (most of the work):

- `ws` gains `board: Record<wsId, boardId>`: which board this window shows per open tab. `held` is keyed by board id.
- `snapshot()`/`save()` write `board:<ws.board[ws.active]>`; `save()` also writes `win:` with the `board` map.
- `activate(wsId, boardId?)`: same workspace, other board → park the board being left (with drafts) and `dispose(t, false)`
  its tabs, since a left board is free and another window may take it. Other workspace → as today (its board stays held,
  still owned by this window). Target board = `boardId ?? ws.board[wsId] ?? pickBoard(...)`, else a new empty board.
  Sets `last`. Title: `name` alone with one board, `name — board` with more.
- `tabsIn(wsId)` reads every board of the workspace (Fleet, War Table, Notices, Infra, delete). New `boardOfTab(tabId)`.
- `ownerWindow(boardId)` replaces `ownerWindow(wsId)`; new `windowsOf(wsId)` = other windows with the workspace open.
- `showTab(wsId, tabId)`: finds the tab's board, then its window (`show-tab` gains `board`) or activates it here.
- `deliver(wsId, tab, draft, boardId = last)`; `moveTabTo(tabId, wsTo)` (to that workspace's `last` board: nothing
  asks for a chosen board there); new `moveTabToBoard(tabId, boardId)`.
- New: `createBoard(wsId, "empty" | "same")`, `renameBoard`, `deleteBoard(boardId, moveTo?)` (from its own window or
  when free; panes either move to `moveTo` or are closed after a confirm naming working agents).
- `park`/`release`/`parkAll` work per board. `closeWorkspace` releases the tab's board.
- `deleteWorkspace` refuses while `windowsOf(wsId)` is non-empty.
- `openHere(wsId)`: open here on `pickBoard`; with no free board, offer "New board" or "Go to Window N" (QuickPick).
- **Pull here** (⌥-click a board held elsewhere): handshake so only one window ever writes it.
  `emitTo(owner, "give-board", {board, to})` → owner switches that workspace to another free board (or drops the tab,
  or gets a new empty board if it was its only tab), parks, then `emitTo(to, "adopt-board", {ws, board})` → we activate.
  1.5 s timeout → "Window N didn't answer".
- Tear-off and merge carry a board: `tearOut(wsId, grab, boardId?)` writes `board` into the new `win:`;
  `adopt-workspace` and `adopt-tab` payloads gain `board`. Merging onto a window that has the workspace on another board
  replaces that tab's board (the old one is parked and freed). `follow_cursor` passes `id` through untouched, so the
  backend doesn't change.
- `init()`: remembered boards held elsewhere are swapped for `pickBoard`; a workspace with none free is left out.

**`src/lib/WorkspaceBar.svelte`**: the board segment inside the active workspace tab (pills, `+` menu Empty / Same
layout, double-click rename, right-click Rename / Open in New Window / Delete…, drag a pill out to tear it off). With one
board only a `+` shows on hover. Drag a pill along the segment to reorder the boards (`moveBoard`). Past five boards: current name + chevron opening a QuickPick. Inactive tabs show the
board name as a subtitle when the workspace has several. Activity dots per board; the workspace roll-up already reads
`tabsIn`. A board held by another window: dashed, with its window number; click focuses that window.

**`src/lib/Pane.svelte`**: context menu "Move to Board ▸" (other boards of this workspace, then "New Board") above the
existing "Move to Workspace ▸".

**`src/routes/+page.svelte`** keys (codes, not keys, as `⌥⌘0–5` does): `⌘1–9` board N, `⌃⌘←/→` previous/next,
`⌥⌘N` new board, `⌃⇧⌘←/→` move focused pane to the previous/next board, `⇧⌘B` overview.

**Callers of `ownerWindow(wsId)`** move to per-tab or per-board: `Fleet.svelte` (hint: "Board · Window 2"),
`WarDock.svelte`, `WarTable.svelte:316` (`activate` → `openHere`), `WorkspaceBar.add()` ("Open in another window" only
when no board is free). `Notices.svelte` hint gains the board name. `Settings.svelte`, `Infra.svelte`, `Forum.svelte`,
`War*` `nameOf` calls are unaffected.

**New `src/lib/BoardsOverview.svelte`**: a sheet over the panes like the quick pick (`overview.open`; Escape or a
click outside closes it, so it doesn't need a full-page view's own close button and drawer handling), workspaces as rows,
boards as thumbnails drawn with `L.layoutTree` the way `LayoutPicker` does, window badge per board, `+` per workspace.
Click: show here or focus its window. Drag a pane chip onto another thumbnail of the same workspace (`moveTabBetween`:
`moveTabToBoard` for boards that aren't shown, refused across workspaces and for boards another window shows).

`fleet.ts`: `fleetRows` takes `{id, board, tabs}` per board (`boardTabs()`) so rows know their board. Fleet groups by
project (a repo with its worktrees), not by workspace, so instead of a workspace → board grouping each row names its
place, "Workspace / Board" when the workspace has several (`placeOfTab`, shared with Notices), and the hint the window
showing that board ("Open in Window 2").

## Phases (a commit each, app usable after every one)

1. **Model and migration, nothing visible.** `boards.ts` + tests, `updateMeta`, v3 storage, migration, per-board
   ownership inside `workspaces.svelte.ts`, callers updated. Every workspace has one "Main" board; behavior is today's.
2. **Several boards in a window.** Bar segment, `+` menu, rename, delete, pane menu, `⌘1–9` / `⌃⌘←/→` / `⌥⌘N` /
   `⌃⇧⌘←/→`, window title.
3. **A workspace in several windows.** `openHere` on a free board, focus or pull a board held elsewhere, tear a pill off,
   merge with a board, `init` reconciliation.
4. **Overview and Fleet.** `⇧⌘B` overview with drag between thumbnails, Fleet/Notices/War Dock grouping and hints.

## Testing

- `bun test`: `boards.test.ts` (migration of v1 and v2 entries, `pickBoard` with taken boards, `ownerOf`, `cloneBoard`
  remaps tree/sizes/hidden and drops `agent`, `nextName`).
- `bun run check` after each phase.
- e2e: the War/Forum pages seed v1 `ws:` keys, so they now exercise the migration as is. New `e2e/tests/9-boards.e2e.ts`
  on `/e2e/war`: add a board, switch with `⌘2`, move a pane to it, rename, reload with `?keep` and find it all again,
  delete with panes moved.
- Multi-window can't run in e2e (one mocked window): manual checklist in the PR (two windows on one workspace, pull,
  tear-off, merge, close a window and reopen its board elsewhere, quit and relaunch).
- Never `tauri dev` from this worktree while the main checkout's app runs: same bundle id, same localStorage (the
  migration would rewrite the real workspaces). Visual checks use the throwaway vite + stub copy on another port.

## Risks to check early

- **Terminal remount on board switch.** Switching boards in a window now disposes the left board's terminal views
  (`dispose(t, false)`), as moving a workspace between windows does. Check scrollback comes back on re-attach before
  phase 2 ships; if it doesn't, that's a visible regression against switching workspaces today.
- **Browser tabs** are native webviews per window (`web-<tab id>`); moving a board between windows must recreate them,
  as moving a workspace does now. Verify in phase 3.
- **Downgrade**: an older build's `loadMeta` drops `boards`/`folder` and finds no `ws:<id>`. Workspaces would reopen
  empty-foldered. Acceptable for an auto-updating app; mention in release notes, or keep `ws:<id>` for one release.
- **Race at launch**: only the main window migrates; it reopens the other windows after `init()`, so nothing else reads
  v2 meanwhile.
