import { invoke } from "@tauri-apps/api/core";
import { ask, message } from "@tauri-apps/plugin-dialog";
import * as L from "./layout";
import { disposeTerm, queueInput } from "./Terminal.svelte";
import { disposeEditor, revealLine } from "./Editor.svelte";
import { disposeBrowser, focusAddress } from "./Browser.svelte";
import { hasPreview, isDrawing, mediaKind } from "./media";
import { artifactUrl, linkViewer, type LocalLink } from "./localLinks";
import { toast } from "./Toast.svelte";
import { closeUsage } from "./usageView.svelte";
import { closeSkills } from "./skillsView.svelte";
import { closeForum, dock, showPanesBesideDock } from "./forumView.svelte";
import { shells } from "./agents.svelte";

/** Opening a tab brings the panes back from the Usage, Skills or Forum view. */
const closeViews = () => (closeUsage(), closeSkills(), closeForum());

// localStorage is shared by all windows of the app.
export const store = {
  get: (k: string) => { try { return localStorage.getItem(k); } catch { return null; } },
  set: (k: string, v: string) => { try { localStorage.setItem(k, v); } catch {} },
  remove: (k: string) => { try { localStorage.removeItem(k); } catch {} },
};

export function load<T>(key: string, fallback: T): T {
  try { return JSON.parse(store.get(key) ?? "null") ?? fallback; } catch { return fallback; }
}

// root/minimized/focused/workspace belong to the active workspace (workspaces.svelte.ts swaps them); tabs from any folder can
// sit in it while the sidebar shows another one.
export type SidebarMode = "files" | "git" | "fleet" | "infra";
/** Order the unfolded sidebar lays its views out in, whatever order they were picked in. */
const sidebarOrder: SidebarMode[] = ["fleet", "files", "git", "infra"];

export const app = $state({
  workspace: "", // the workspace's folder, for good: the file tree's root
  scope: "", // the checkout Source Control is on (the focused pane's, with Follow focus); "" = the workspace folder
  scopeRef: "", // a branch with no worktree, shown read-only from its commits; scope is then any checkout of the repo
  board: L.board(), // the workspace's panes, one tab each; minimized ones wait in the workspace bar
  recent: load<string[]>("recent", []), // opened folders, most recent first
  repos: {} as Record<string, Repo>, // folder -> its git checkout, for the header above each tab
  focused: "", // id of the focused pane's tab
  floating: false, // a menu of ours (the + button's) is over the panes: pages (native views, drawn above) step aside
  dirty: {} as Record<string, boolean>, // tab id -> unsaved
  titles: {} as Record<string, string>, // tab id -> terminal title
  treeVersion: 0,
  dragging: false, // a tab is being dragged: panes show drop zones
  expanded: {} as Record<string, boolean>, // folder path -> open in the tree
  selectedDir: "", // where New File / New Folder go (last clicked folder, or the clicked file's folder)
  creating: null as null | { dir: string; kind: "file" | "dir" }, // inline name input in the tree
  dropDir: "", // folder highlighted while dragging a tree entry
  selectedPath: "", // tree row ⌘⌫ deletes
  renaming: "", // tree path with the inline rename input
  cut: "", // tree path Cut to the clipboard: pasting it in the tree moves it (elsewhere, e.g. Finder, it's a copy)
  sidebar: "files" as SidebarMode, // the view last picked; the only one shown unless the sidebar is unfolded
  unfolded: load<boolean>("sidebarUnfolded", false), // several views at once, side by side (or stacked)
  shown: load<SidebarMode[]>("sidebarShown", ["files"]), // the views an unfolded sidebar shows
  sidebarRows: load<boolean>("sidebarRows", false), // unfolded views stacked in rows instead of columns
  followFocus: load<boolean>("followFocus", true), // Source Control moves to the focused pane's checkout
  sidebarOpen: load<boolean>("sidebarOpen", true), // ⌘B / the header button hide the whole sidebar
  conflicts: {} as Record<string, number>, // tab id -> conflict blocks in the editor
  gitVersion: 0, // bumped on save / git ops: diff views refetch
  treeFocused: false, // last interaction was in the sidebar: ⌘Z / ⌘⌫ go to the tree, not the editor/terminal
  hints: {} as Record<string, L.Dir>, // ⇧⌘ held: pane id -> the arrow that focuses it
});

/** The checkout Source Control is on (the focused pane's repo), where new terminals start. */
export const scopeDir = () => app.scope || app.workspace;
/** Put Source Control on another checkout (or, with `ref`, on a branch that has none) without leaving the workspace: its
 * layout, tabs and terminals stay as they are. The tree shows the workspace folder either way, unless a branch is shown. */
export function setScope(dir: string, ref = "") {
  const was = app.scopeRef ? scopeDir() : app.workspace;
  app.scope = dir === app.workspace ? "" : dir;
  app.scopeRef = ref;
  if ((app.scopeRef ? scopeDir() : app.workspace) !== was) {
    app.selectedDir = scopeDir();
    app.selectedPath = "";
    app.creating = null;
    app.expanded = {};
  }
  app.treeVersion++;
}
/** Review what an agent did: the sidebar's Source Control shows the checkout `folder` is in (its worktree). */
export async function reviewFolder(folder: string) {
  await refreshRepo(folder);
  setScope(app.repos[folder]?.root || folder);
  showMode("git", false, true);
  if (!app.sidebarOpen) toggleSidebar();
}

const under = (p: string, root: string) => p === root || p.startsWith(root + "/");
/** The opened folder a path belongs to (deepest match); if none, the path itself for a folder, else its parent dir. */
export const ownerOf = (path: string, dir = false) =>
  app.recent.filter((r) => under(path, r)).sort((a, b) => b.length - a.length)[0] ?? (dir ? path : path.slice(0, path.lastIndexOf("/")));
const tabPath = (t: L.Tab) => (t.kind === "term" ? t.cwd : t.kind === "web" ? "" : t.kind === "db" ? t.target.root : t.path);
/** Folder a tab belongs to ("" for an unsaved note or a web page). A terminal's follows its shell's `cd`. */
export const tabOwner = (t: L.Tab) => (tabPath(t) ? ownerOf(tabPath(t), t.kind === "term") : "");
/** Folder whose checkout (worktree / branch) a tab shows: a terminal's own directory, as an agent may have moved into
 * a worktree nested in the opened folder (e.g. .claude/worktrees/x); a file's own folder, as the workspace folder may
 * hold several repos; else the folder it belongs to. */
export const repoKey = (t: L.Tab) => (t.kind === "term" ? t.cwd : t.kind === "file" || t.kind === "diff" ? t.path.slice(0, t.path.lastIndexOf("/")) || tabOwner(t) : tabOwner(t));
/** Folder a tab belongs to, or "" when it's in the current workspace. */
export function foreignOwner(t: L.Tab) {
  const p = tabPath(t);
  return !p || under(p, app.workspace) ? "" : tabOwner(t);
}

/** root = toplevel; main = the main checkout's toplevel when this is a linked worktree. "" root = not a repo. */
export type Repo = { root: string; branch: string; main: string };
const repoLooks: Record<string, number> = {};
const repoLookedAt: Record<string, number> = {};
/** Look up `folder`'s checkout; agents may switch branches at any time, so GitPanel calls this on every poll. */
export async function refreshRepo(folder: string) {
  repoLookedAt[folder] = Date.now();
  const git = (args: string[]) => invoke<string>("git", { cwd: folder, args }).then((o) => o.trim());
  // Looks overlap (header, polls): only the latest one started may write, else a slow one shows an old branch.
  const look = (repoLooks[folder] = (repoLooks[folder] ?? 0) + 1);
  const set = (r: Repo) => {
    const was = app.repos[folder];
    if (look === repoLooks[folder] && (!was || was.root !== r.root || was.branch !== r.branch || was.main !== r.main)) app.repos[folder] = r;
  };
  try {
    const [[root, gitDir, common], branch] = await Promise.all([
      git(["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir"]).then((o) => o.split("\n")),
      git(["branch", "--show-current"]).then((b) => b || git(["rev-parse", "--short", "HEAD"])).catch(() => ""),
    ]);
    const main = gitDir === common ? "" : common.replace(/\/\.git\/?$/, "");
    set({ root, branch, main });
  } catch {
    set({ root: "", branch: "", main: "" });
  }
}

/** `refreshRepo`, unless `folder` was looked up in the last `ms`: for polls, which overlap (agents', Fleet's, the
 * Forum's), each running two or three git processes per folder. */
export function refreshRepoIfStale(folder: string, ms: number) {
  if (Date.now() - (repoLookedAt[folder] ?? 0) >= ms) return refreshRepo(folder);
}

/** Every tab of the workspace, minimized ones included. */
export const allTabs = () => app.board.items;
/** Tabs on screen now (not minimized; in Focus, only the focused one). */
export const onScreen = () => L.visible(app.board, app.focused);

/** The focused pane's tab (or the first one on screen). */
export function activeTab(): L.Tab | undefined {
  const v = onScreen();
  return v.find((t) => t.id === app.focused) ?? v[0];
}

export function toggleSidebar() {
  app.sidebarOpen = !app.sidebarOpen;
  store.set("sidebarOpen", String(app.sidebarOpen));
}

/** The sidebar's views, in layout order. */
/** Turn Source Control's following of the focused pane on or off (picking a checkout in its list turns it off). */
export function setFollow(on: boolean) {
  app.followFocus = on;
  store.set("followFocus", String(on));
}

export const sidebarModes = (): SidebarMode[] => (app.unfolded ? sidebarOrder.filter((m) => app.shown.includes(m)) : [app.sidebar]);
export const isShown = (m: SidebarMode) => sidebarModes().includes(m);

function saveSidebar() {
  store.set("sidebarUnfolded", String(app.unfolded));
  store.set("sidebarShown", JSON.stringify(app.shown));
  store.set("sidebarRows", String(app.sidebarRows));
}

/** A mode button: folded, switch to `m`; unfolded (or ⌘-click, which unfolds), add or remove it. `reveal` only ever adds. */
export function showMode(m: SidebarMode, add = false, reveal = false) {
  if (app.unfolded || add) {
    if (!app.unfolded) {
      app.shown = [app.sidebar];
      app.unfolded = true;
    }
    if (!app.shown.includes(m)) app.shown = [...app.shown, m];
    else if (!reveal && app.shown.length > 1) app.shown = app.shown.filter((x) => x !== m);
  }
  app.sidebar = app.unfolded && !app.shown.includes(m) ? app.shown[0] : m;
  saveSidebar();
}

/** Unfold the sidebar (starting from the view it shows) or fold it back to its last picked view. */
export function toggleUnfold() {
  if (!app.unfolded && !app.shown.includes(app.sidebar)) app.shown = [app.sidebar];
  app.unfolded = !app.unfolded;
  saveSidebar();
}

export function toggleSidebarRows() {
  app.sidebarRows = !app.sidebarRows;
  saveSidebar();
}

/** ⇧⌘J: show the sidebar's Fleet mode, or hide the sidebar when it's already showing it. */
export function toggleFleet() {
  if (app.sidebarOpen && isShown("fleet")) return toggleSidebar();
  showMode("fleet", false, true);
  if (!app.sidebarOpen) toggleSidebar();
}

/** Lay the panes out with `preset` (Main + stack: the focused one becomes the main one). Custom: as last placed, or
 * if never, as they are now. */
export function setPreset(preset: L.Preset) {
  if (preset === "custom" && app.board.tree === undefined) app.board.tree = L.treeOf(app.board, onScreen().map((t) => t.id));
  app.board.preset = preset;
  if (preset !== "main") return;
  const i = app.board.items.findIndex((t) => t.id === app.focused);
  if (i > 0) app.board.items.unshift(...app.board.items.splice(i, 1));
}

const term = (): L.Tab => ({ id: L.uid(), kind: "term", cwd: scopeDir() });

// Re-read before changing: another window may have opened or forgotten a folder since this one loaded the list.
const recentList = () => load<string[]>("recent", app.recent);
function setRecent(list: string[]) {
  app.recent = list;
  store.set("recent", JSON.stringify(list));
}

/** Stop tracking `path`: it leaves the folder switcher. Its files and any open tabs are untouched. */
export const forgetFolder = (path: string) => setRecent(recentList().filter((r) => r !== path));

/** Show `path` in the sidebar. Open tabs are untouched. */
export function openWorkspace(path: string) {
  app.workspace = path;
  app.scope = "";
  app.scopeRef = "";
  setRecent([path, ...recentList().filter((r) => r !== path)].slice(0, 15));
  app.selectedDir = path;
  app.creating = null;
  app.selectedPath = "";
  if (!app.board.items.length) app.board.items.push(term());
  fixFocus();
}

/** Put `t` in a pane of its own after the focused one (or after `after`), or at `spot` (the edge +), and focus it. */
function add(t: L.Tab, after = app.focused, spot?: L.Spot) {
  closeViews();
  if (spot) L.insertAt(app.board, t, spot, app.focused);
  else L.insertAfter(app.board, t, after);
  app.focused = t.id;
}

/** A pane for shell `id`, already running (a side terminal's): its agent comes along, and is started again on a reload. */
export const adoptTerminal = (id: string, cwd: string, agent?: string) => add({ id, kind: "term", cwd, agent });

/** Take tab `tabId` off this board without asking or ending its shell: something else ended it. */
export function dropTab(tabId: string) {
  const t = L.findTab(app.board, tabId);
  if (!t) return;
  dispose(t, false);
  const next = L.remove(app.board, tabId);
  if (app.focused === tabId) app.focused = next;
  fixFocus();
}

/** A terminal after the focused pane (or at `spot`): in `cwd`, else where Source Control is (the focused pane's repo). */
export const newTerminal = (cwd = scopeDir(), spot?: L.Spot) => add({ id: L.uid(), kind: "term", cwd }, undefined, spot);

// Notes and canvases live in the project's .pretorium folder (its main checkout's, so removing a worktree keeps them),
// made on first use. Git is left alone: whoever doesn't want them committed puts .pretorium/ in .gitignore.
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const stamp = (d = new Date()) => `${d.getDate()} ${MONTHS[d.getMonth()]} ${String(d.getHours()).padStart(2, "0")}.${String(d.getMinutes()).padStart(2, "0")}`;

/** The focused pane's project, else the workspace folder. */
function herePlace() {
  const t = activeTab();
  return (t && app.repos[repoKey(t)]?.root) || app.workspace;
}

/** A new, empty file "<Kind> 29 Nov 14.32.<ext>" in `place`'s .pretorium/<sub>: its path. */
async function pretoriumFile(place: string, sub: "notes" | "canvases", kind: string, ext: string) {
  if (!place) throw new Error(`Open a folder first: a ${kind.toLowerCase()} is saved in its .pretorium folder`); // else "/.pretorium"
  if (!app.repos[place]) await refreshRepo(place);
  const r = app.repos[place];
  const dir = `${r?.main || r?.root || place}/.pretorium`;
  for (const d of [dir, `${dir}/${sub}`]) await invoke("create_dir", { path: d }).catch(() => {}); // there already
  const name = `${kind} ${stamp()}`;
  let why = "every name is taken";
  for (let n = 1; n < 50; n++) {
    const path = `${dir}/${sub}/${name}${n > 1 ? ` ${n}` : ""}.${ext}`;
    try {
      await invoke("create_file", { path });
      app.treeVersion++;
      return path;
    } catch (e) {
      why = String(e);
      if (!/exists/i.test(why)) break; // unwritable, gone…: another name won't help
    }
  }
  throw new Error(`Couldn't make a ${kind.toLowerCase()} in ${dir}/${sub}: ${why}`);
}

/** A Markdown note in the project's .pretorium/notes, after the focused pane (or at `spot`), saved as it's typed. */
export async function newNote(spot?: L.Spot, place = herePlace()) {
  try {
    add({ id: L.uid(), kind: "file", path: await pretoriumFile(place, "notes", "Note", "md") }, undefined, spot);
  } catch (e) {
    fail(e);
  }
}

/** An Excalidraw canvas in the project's .pretorium/canvases (an empty file opens as a blank drawing). */
export async function newCanvas(spot?: L.Spot, place = herePlace()) {
  try {
    add({ id: L.uid(), kind: "file", path: await pretoriumFile(place, "canvases", "Canvas", "excalidraw"), preview: true }, undefined, spot);
  } catch (e) {
    fail(e);
  }
}

/** Browser pane after the focused one, or after `after`. No `url`: its address bar waits for one.
 * One opened from another (a link to a new window) shares its project: a sign-in popup must see its cookies. */
export function openBrowser(url = "", after?: string, spot?: L.Spot) {
  const from = after ? L.findTab(app.board, after) : undefined;
  const t: L.Tab = { id: L.uid(), kind: "web", url, ...(from?.kind === "web" && from.project !== undefined ? { project: from.project } : {}) };
  add(t, from ? after : app.focused, spot);
  if (!url) setTimeout(() => focusAddress(t.id)); // once it's mounted
}

/** Browser pane next to tab `beside`'s (a link opened from a terminal), with its folder's logins. */
export function openBrowserBeside(url: string, beside: string) {
  const at = L.findTab(app.board, beside);
  if (!at) return openBrowser(url);
  add({ id: L.uid(), kind: "web", url, folder: tabOwner(at) || undefined }, beside);
}

/** A database's pane: brought up if one is open for it, else a new one. */
export function openDb(target: L.DbTarget, name: string) {
  const same = (t: L.DbTarget) => t.engine === target.engine && t.host === target.host && t.port === target.port && t.container === target.container && t.file === target.file;
  const existing = app.board.items.find((t) => t.kind === "db" && same(t.target));
  if (existing) return activate(existing.id);
  add({ id: L.uid(), kind: "db", name, target });
}

/** New terminal that runs `command` once its shell starts, after the focused pane (or at `spot`). Returns its id. */
export function runInTerminal(cwd: string, command: string, spot?: L.Spot) {
  const t: L.Tab = { id: L.uid(), kind: "term", cwd };
  queueInput(t.id, command + "\r");
  add(t, undefined, spot);
  return t.id;
}

// Files and diffs share a viewer: opening one replaces what the last one on screen shows (unless it has unsaved edits),
// so clicking through the tree or Source Control doesn't pile up panes. A new viewer goes next to the source.
const viewing = (t: L.Tab) => (t.kind === "file" && !!t.path && !app.dirty[t.id]) || t.kind === "diff";
function view(t: L.Tab, beside?: string) {
  const on = onScreen().filter((x) => x.id !== beside); // keep the document that linked here
  const v = on.find((x) => x.id === app.focused && viewing(x)) ?? on.findLast(viewing);
  if (!v) return add(t, beside);
  closeViews();
  L.replace(app.board, v.id, t);
  dispose(v);
  app.focused = t.id;
}

export function openFile(path: string) {
  const existing = app.board.items.find((t) => t.kind === "file" && t.path === path);
  if (existing) {
    if (existing.kind === "file" && isDrawing(path)) existing.preview = true; // a drawing opens as one, not its JSON
    return activate(existing.id);
  }
  view({ id: L.uid(), kind: "file", path, preview: hasPreview(path) });
}

/** One click from a terminal or a local document. Recheck even paths that existed when the pointer first hit them. */
export async function openLinkedFile(ev: MouseEvent, ref: LocalLink, bases: string[], from?: string) {
  const board = app.board;
  try {
    const { path, binary } = await invoke<{ path: string; binary: boolean }>("linked_file", { bases, path: ref.path });
    if (app.board !== board) return;
    const beside = from && L.findTab(board, from) ? from : undefined;
    const viewer = linkViewer(path, binary, ref.line);
    if (viewer === "finder") {
      await invoke("reveal_path", { path });
      return;
    }
    if (from && dock.shell?.id === from && !dock.shell.idle) showPanesBesideDock();
    if (viewer === "browser") {
      const url = artifactUrl(path, ref.suffix);
      const existing = board.items.find((t) => t.kind === "web" && t.artifact === path);
      if (existing?.kind === "web") {
        restoreTab(existing.id);
        if (existing.url !== url) {
          existing.url = url;
          await invoke("web_navigate", { id: existing.id, url });
        }
      } else add({ id: L.uid(), kind: "web", url, artifact: path }, beside);
    } else {
      const line = mediaKind(path) || isDrawing(path) ? undefined : ref.line;
      const preview = !line && hasPreview(path);
      const existing = board.items.find((t) => t.kind === "file" && t.path === path);
      const id = existing?.id ?? L.uid();
      if (existing?.kind === "file") {
        if (line || !app.dirty[id]) existing.preview = preview;
        restoreTab(id);
      } else view({ id, kind: "file", path, preview }, beside);
      if (line) revealLine(id, line, ref.col);
    }
  } catch {
    toast("Can’t open this file", ev.clientX, ev.clientY, "error");
  }
}

/** Diff: staged = index vs HEAD, else working tree vs index; with `ref`, that commit's change; with `base` = `ref`,
 * the file as it is at `ref` (read-only, nothing to compare). `root`: the checkout git runs in, for a file that only
 * exists on `ref` (its folder may not be on disk). */
export function openDiff(path: string, staged: boolean, orig?: string, ref?: string, base?: string, root?: string) {
  const existing = app.board.items.find((t) => t.kind === "diff" && t.path === path && t.staged === staged && t.ref === ref && t.base === base && t.root === root);
  if (existing) return activate(existing.id);
  view({ id: L.uid(), kind: "diff", path, staged, orig, ref, base, root });
}

// Panes focused lately, latest first: ⇧⌘ + arrow goes back to where it came from (layout.ts `neighbor`).
const recentFocus: string[] = [];
export function noteFocus(id: string) {
  if (!id || recentFocus[0] === id) return;
  const i = recentFocus.indexOf(id);
  if (i >= 0) recentFocus.splice(i, 1);
  recentFocus.unshift(id);
  recentFocus.length = Math.min(recentFocus.length, 20);
}

const paneEl = (id: string) => document.querySelector<HTMLElement>(`[data-pane="${CSS.escape(id)}"]`);
const paneRects = (): L.Rect[] =>
  onScreen().flatMap((t) => {
    const r = paneEl(t.id)?.getBoundingClientRect();
    return r && r.width ? [{ id: t.id, x: r.left, y: r.top, w: r.width, h: r.height }] : [];
  });
const ARROWS: Record<L.Dir, string> = { up: "↑", down: "↓", left: "←", right: "→" };
export const arrowOf = (d: L.Dir) => ARROWS[d];
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Put the keyboard in pane `id`'s content: the terminal, the editor, the drawing (or nothing, so keys stop going to
 * the pane it came from). */
function focusContent(id: string) {
  const el = paneEl(id)?.querySelector<HTMLElement>(".body textarea, .body [contenteditable='true'], .body input, .body [tabindex]:not([tabindex='-1'])");
  if (el) el.focus();
  else (document.activeElement as HTMLElement | null)?.blur();
}

/** ⇧⌘ + arrow: focus the pane that way on screen. In Focus (one pane shown) ← and → step through the others. */
export function moveFocus(dir: L.Dir) {
  const from = app.focused;
  let to: string | undefined;
  if (app.board.preset === "focus") {
    const all = app.board.items.filter((t) => !app.board.hidden.includes(t.id));
    const i = all.findIndex((t) => t.id === from);
    to = dir === "left" ? all[i - 1]?.id : dir === "right" ? all[i + 1]?.id : undefined;
  } else to = L.neighbor(paneRects(), from, dir, recentFocus);
  const el = paneEl(from);
  if (!to) {
    // Nothing that way: the pane nudges toward it and stays.
    const [x, y] = { up: [0, -5], down: [0, 5], left: [-5, 0], right: [5, 0] }[dir];
    if (!still()) el?.animate([{ transform: "none" }, { transform: `translate(${x}px, ${y}px)` }, { transform: "none" }], { duration: 220, easing: "cubic-bezier(0.22, 1, 0.36, 1)" });
    return;
  }
  const a = el?.getBoundingClientRect();
  activate(to);
  setTimeout(() => {
    focusContent(to);
    const b = paneEl(to)?.getBoundingClientRect();
    if (!a || !b || still() || app.board.preset === "focus") return;
    // The ring glides from the old pane to the new one, so the eye follows it.
    const ghost = document.body.appendChild(document.createElement("div"));
    ghost.className = "focus-ghost";
    Object.assign(ghost.style, { left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px` });
    const at = (r: DOMRect) => `translate(${r.left - b.left}px, ${r.top - b.top}px) scale(${r.width / b.width}, ${r.height / b.height})`;
    ghost.animate([{ transform: at(a), opacity: 1 }, { transform: "none", opacity: 1 }, { opacity: 0 }], { duration: 260, easing: "cubic-bezier(0.22, 1, 0.36, 1)" }).finished.finally(() => ghost.remove());
  });
}

/** ⇧⌘ held: which arrow reaches each pane next to the focused one (shown on them), or {} to hide. */
export function showHints(on: boolean) {
  const hints: Record<string, L.Dir> = {};
  if (on && app.board.preset !== "focus") {
    const rects = paneRects();
    for (const d of ["up", "down", "left", "right"] as L.Dir[]) {
      const id = L.neighbor(rects, app.focused, d, recentFocus);
      if (id && !hints[id]) hints[id] = d;
    }
  }
  app.hints = hints;
}

/** Bring up a tab: back from the workspace bar if minimized, and focused. */
export function activate(tabId: string) {
  if (!L.findTab(app.board, tabId)) return;
  L.restore(app.board, tabId);
  app.focused = tabId;
}

/** Closing `t` loses work: unsaved edits, or a terminal's agent (closing ends the shell). Ask first. */
async function okToClose(t: L.Tab) {
  if (app.dirty[t.id]) return ask("Discard unsaved changes?", { kind: "warning" });
  const agent = t.kind === "term" && shells.all[t.id]?.agent;
  if (!agent) return true;
  return ask(`${agent} is running in this terminal. Closing it stops ${agent}${shells.all[t.id].busy ? " in the middle of its work" : ""}.`, {
    title: "Close terminal?", kind: "warning", okLabel: "Close", cancelLabel: "Cancel",
  });
}

export async function closeTab(tabId: string) {
  const t = L.findTab(app.board, tabId);
  if (!t || !(await okToClose(t))) return;
  if (!L.findTab(app.board, tabId)) return; // closed some other way while asking
  dispose(t);
  const next = L.remove(app.board, tabId);
  if (app.focused === tabId) app.focused = next;
  fixFocus();
}

const fixFocus = () => L.findTab(app.board, app.focused) || (app.focused = onScreen()[0]?.id ?? "");

/** Park a pane in the workspace bar; its shell keeps running. */
export function minimizeTab(tabId: string) {
  const next = L.minimize(app.board, tabId);
  if (app.focused === tabId) app.focused = next;
  fixFocus();
}

/** Put a minimized pane back where it was in the order, and focus it. */
export function restoreTab(tabId: string) {
  closeViews();
  activate(tabId);
}

/** Drop a tab's view; `kill = false` leaves a terminal's shell or a page running (its workspace moved or was closed). */
export function dispose(t: L.Tab, kill = true) {
  if (t.kind === "term") disposeTerm(t.id, kill);
  else if (t.kind === "web") disposeBrowser(t.id, kill);
  else if (t.kind === "file") disposeEditor(t.id);
  delete app.dirty[t.id];
  delete app.titles[t.id];
  delete app.conflicts[t.id];
}

const parent = (path: string) => path.slice(0, path.lastIndexOf("/"));
const fail = (e: unknown) => message(String(e), { kind: "error" });

export function startCreate(kind: "file" | "dir") {
  const dir = app.selectedDir || app.workspace;
  app.expanded[dir] = true;
  app.creating = { dir, kind };
}

export async function finishCreate(name: string) {
  const c = app.creating;
  app.creating = null;
  name = name.trim();
  if (!c || !name) return;
  if (name.includes("/") || name === "." || name === "..") return fail(`Invalid name: ${name}`);
  const path = `${c.dir}/${name}`;
  try {
    await invoke(c.kind === "file" ? "create_file" : "create_dir", { path });
  } catch (e) {
    return fail(e);
  }
  record({ kind: "create", path });
  app.treeVersion++;
  app.selectedPath = path;
  if (c.kind === "file") openFile(path);
  else app.selectedDir = path;
}

// Undo history for tree operations (in memory, per workspace).
type Op = { kind: "move"; from: string; to: string } | { kind: "create"; path: string } | { kind: "delete"; path: string; held: string };
let history: Op[] = [];
function record(op: Op) {
  history.push(op);
  if (history.length > 50) history.shift();
}
async function doMove(from: string, to: string) {
  try {
    await invoke("move_path", { from, to });
  } catch (e) {
    fail(e);
    return false;
  }
  L.movePath(app.board, from, to);
  if (app.expanded[from]) app.expanded[to] = true;
  if (under(app.selectedDir, from)) app.selectedDir = parent(to);
  if (under(app.selectedPath, from)) app.selectedPath = to;
  app.treeVersion++;
  return true;
}

/** Move a file or folder into `dir` (drag and drop in the tree). */
export async function moveInto(from: string, dir: string) {
  // No-op onto its own folder; a folder can't go inside itself.
  if (parent(from) === dir || under(dir, from)) return;
  const to = `${dir}/${from.slice(from.lastIndexOf("/") + 1)}`;
  if (await doMove(from, to)) record({ kind: "move", from, to });
}

/**
 * Recoverable delete: the backend parks the item in a holding folder (undo moves it back).
 * Closes tabs under `path` first, asking about unsaved ones.
 * Returns the held path; "" if done but not undoable (went to system Trash, or failed); null if the user cancelled.
 */
async function softDelete(path: string): Promise<string | null> {
  const tabsUnder = () => app.board.items.filter((t) => t.kind === "file" && under(t.path, path));
  for (const t of tabsUnder()) await closeTab(t.id);
  if (tabsUnder().length) return null;
  let held: string | null;
  try {
    held = await invoke<string | null>("trash_path", { path });
  } catch (e) {
    fail(e);
    return "";
  }
  if (under(app.selectedDir, path)) app.selectedDir = parent(path);
  if (under(app.selectedPath, path)) app.selectedPath = "";
  app.treeVersion++;
  if (held === null) message(`Moved to the Trash: ${path}\n(It's on another disk, so this can't be undone here.)`);
  return held ?? "";
}

/** Tree rename (inline input). */
export async function finishRename(from: string, name: string) {
  if (app.renaming !== from) return; // already finished (Enter, then the blur from unmounting)
  app.renaming = "";
  name = name.trim();
  if (!name || name === from.slice(from.lastIndexOf("/") + 1)) return;
  if (name.includes("/") || name === "." || name === "..") return fail(`Invalid name: ${name}`);
  const to = `${parent(from)}/${name}`;
  if (await doMove(from, to)) record({ kind: "move", from, to });
}

/** Tree Cut/Copy: the file goes on the system clipboard, like Finder's Copy. */
export async function clipFile(path: string, cut: boolean) {
  try {
    await invoke("clipboard_set_file", { path });
  } catch (e) {
    return fail(e);
  }
  app.cut = cut ? path : "";
}

export const clipboardFiles = () => invoke<string[]>("clipboard_files");

/** Paste the clipboard's files (from the tree, Finder...) into `dir`: our own Cut moves, the rest is copied.
 * No files but an image (a screenshot, a browser's Copy Image) is saved as "Pasted image.png". */
export async function paste(dir: string) {
  const files = await clipboardFiles();
  if (!files.length) {
    let path: string | null;
    try {
      path = await invoke<string | null>("clipboard_image", { dir });
    } catch (e) {
      return fail(e);
    }
    if (path) added(path, dir);
    return;
  }
  const copies: string[] = [];
  for (const from of files) {
    if (from !== app.cut) {
      copies.push(from);
      continue;
    }
    app.cut = "";
    await moveInto(from, dir);
  }
  await addFiles(copies, dir);
}

/** Copy files or folders (pasted, or dropped from Finder) into `dir`. */
export async function addFiles(paths: string[], dir: string) {
  for (const from of paths) {
    if (under(dir, from)) {
      fail("Can't paste a folder into itself.");
      continue;
    }
    try {
      added(await invoke<string>("copy_path", { from, dir }), dir);
    } catch (e) {
      fail(e);
    }
  }
}

function added(path: string, dir: string) {
  record({ kind: "create", path });
  app.expanded[dir] = true;
  app.selectedPath = path;
  app.treeVersion++;
}

/** Paths of files dropped from outside (Finder etc.). The webview only hands over the files' contents, so their paths
 * come from the drag pasteboard; a file without one (an image from a browser) is saved to a temp folder first. */
export async function droppedPaths(dt: DataTransfer): Promise<string[]> {
  const files = [...dt.files];
  if (!files.length) return [];
  const known = await invoke<string[]>("drag_files").catch(() => [] as string[]);
  return Promise.all(
    files.map(
      async (f) =>
        known.find((p) => p.slice(p.lastIndexOf("/") + 1) === f.name) ??
        invoke<string>("save_drop", await f.arrayBuffer(), { headers: { name: encodeURIComponent(f.name) } }),
    ),
  );
}

/** What a file drag was last over (a terminal tab, or a tree folder), for the drops that never reach the page
 * (screenshot thumbnails: the backend sends them as "promise-drop"). */
export const dragTarget = { kind: "", id: "", at: 0 };
export const markDragTarget = (kind: "term" | "tree", id: string) => Object.assign(dragTarget, { kind, id, at: performance.now() });
/** The target of a drag that just ended, if it was a `kind` (taken: one drop goes to one place). */
export function takeDragTarget(kind: "term" | "tree") {
  const hit = dragTarget.kind === kind && performance.now() - dragTarget.at < 1000;
  dragTarget.kind = "";
  return hit ? dragTarget.id : "";
}

/** Resolves to whether it worked (a failure is shown). */
export const copyText = (text: string) => navigator.clipboard.writeText(text).then(() => true, (e) => (fail(e), false));

export async function deleteSelected() {
  const path = app.selectedPath;
  if (!path || path === app.workspace) return;
  const held = await softDelete(path);
  if (held) record({ kind: "delete", path, held });
}

export async function undoTree() {
  const op = history.pop();
  if (!op) return;
  if (op.kind === "move") await doMove(op.to, op.from);
  else if (op.kind === "delete") (await doMove(op.held, op.path)) && (app.selectedPath = op.path);
  else if ((await softDelete(op.path)) === null) history.push(op); // kept unsaved changes: undo stays available
}
