import { closeUsage } from "./usageView.svelte";
import { closeSkills } from "./skillsView.svelte";
import { closeAgents } from "./agentsView.svelte";
import { closeSettings } from "./settingsView.svelte";
import { closeMcp } from "./mcpView.svelte";
import { closeWar, openDock, war } from "./warView.svelte";
import type { ForumSource, ForumTab, Run } from "./forum";

// The Forum stands in for this window's panes while open, taking turns with the other full-page views. Per window, not
// saved. `repo` is the project it shows (a main checkout), "" until one is picked: the workspace's, by default. `review`
// is the branch whose review page is open, if any.
// `source` is GitHub or Local (GitHub when the project has a GitHub remote); `item` is the GitHub issue or PR whose page is open.
export const forum = $state({ open: false, repo: "", tab: "pulls" as ForumTab, source: "github" as ForumSource, item: 0, review: "", docked: null as { run: Run; label: string } | null });

export function toggleForum() {
  forum.open = !forum.open;
  if (forum.open) (closeUsage(), closeSkills(), closeAgents(), closeSettings(), closeMcp(), closeWar());
}
export function closeForum() {
  if (forum.open) war.dock = ""; // the side terminal is shared with the War Table: closes with the page showing it
  forum.open = false;
}
export const openReview = (branch: string) => (forum.review = branch);

/** Open a run's terminal beside the page. It's handed the run, not left to find it in the lists: until the terminal
 * opens there's no shell, so nothing to start the agent, and a just-started run may not be in them yet. */
export function openRunDock(run: Run, label: string) {
  forum.docked = { run, label };
  openDock(run.shellId);
}
export const closeReview = () => (forum.review = "");
export const openItem = (n: number) => (forum.item = n);
export const closeItem = () => (forum.item = 0);
