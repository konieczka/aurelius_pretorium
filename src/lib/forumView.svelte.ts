import { closeUsage } from "./usageView.svelte";
import { closeSkills } from "./skillsView.svelte";
import { closeAgents } from "./agentsView.svelte";
import { closeSettings } from "./settingsView.svelte";
import { closeMcp } from "./mcpView.svelte";
import type { ForumSource, ForumTab, Run } from "./forum";
import type { Board } from "./strategy";

// The Forum stands in for this window's panes while open, taking turns with the drawer's views. Per window, not
// saved. The project it shows is always the current workspace's. `review` is the branch whose review page is open, if any.
// `source` is GitHub or Local (GitHub when the project has a GitHub remote); `item` is the GitHub issue or PR whose page is open.
export const forum = $state({ open: false, tab: "pulls" as ForumTab, source: "github" as ForumSource, item: 0, review: "" });
// Strategy (Strategy.svelte) stands in for the panes the same way, taking turns with the Forum. `seen`: the shells of its
// Done cards, which count as looked at while it's in sight (their agents can then go to sleep). `board`: the board it
// shows, for the side terminal of one of its cards.
export const strategy = $state({ open: false, seen: [] as string[], board: null as Board | null });
/** Whether a page stands in for the panes: the Forum or Strategy. */
export const pageOpen = () => forum.open || strategy.open;

// The side terminal, beside the panes or the Forum: the shell it shows, if it's open (one with no tab: a Forum run's, or a
// detached one picked in Fleet), and its width, remembered (under the name it had in the War Table, since removed).
// `card`: the Strategy card it's the agent of. `idle`: there's no shell (the app was restarted, say): nothing to mount, as a
// terminal would start an empty one.
export type Docked = { id: string; agent: string; cwd: string; label: string; card?: number; idle?: boolean };
const DOCK_W = "war:dock-w", DOCK_MIN = 360;
const savedDockW = () => {
  try {
    return Number(localStorage.getItem(DOCK_W)) || 560;
  } catch {
    return 560;
  }
};
export const dock = $state({ shell: null as Docked | null, width: savedDockW() });

/** Kept from DOCK_MIN to 60% of the window. */
export function setDockWidth(w: number) {
  dock.width = Math.round(Math.max(DOCK_MIN, Math.min(w, innerWidth * 0.6)));
  try {
    localStorage.setItem(DOCK_W, String(dock.width));
  } catch {}
}

export function toggleForum() {
  forum.open = !forum.open;
  strategy.open = false;
  closeDock();
  if (forum.open) (closeUsage(), closeSkills(), closeAgents(), closeSettings(), closeMcp());
}
export function toggleStrategy() {
  strategy.open = !strategy.open;
  forum.open = false;
  closeDock();
  if (strategy.open) (closeUsage(), closeSkills(), closeAgents(), closeSettings(), closeMcp());
}
/** Close the page standing in for the panes, the Forum or Strategy. */
export function closeForum() {
  if (pageOpen()) closeDock(); // the side terminal closes with the page; beside the panes it stays
  showPanesBesideDock();
}
/** A link in the side terminal brings back the panes while keeping its agent visible. */
export function showPanesBesideDock() {
  forum.open = false;
  strategy.open = false;
}
export const openReview = (branch: string) => (forum.review = branch);

export const openDock = (shell: Docked) => (dock.shell = shell);
/** Open a run's terminal beside the page. It's handed the run, not left to find it in the lists: until the terminal
 * opens there's no shell, so nothing to start the agent, and a just-started run may not be in them yet. */
export const openRunDock = (run: Run, label: string) => openDock({ id: run.shellId, agent: run.agent, cwd: run.worktree, label });
export const closeDock = () => (dock.shell = null);
export const closeReview = () => (forum.review = "");
export const openItem = (n: number) => (forum.item = n);
export const closeItem = () => (forum.item = 0);
