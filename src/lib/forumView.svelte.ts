import { closeUsage } from "./usageView.svelte";
import { closeSkills } from "./skillsView.svelte";
import { closeAgents } from "./agentsView.svelte";
import { closeSettings } from "./settingsView.svelte";
import { closeMcp } from "./mcpView.svelte";
import { closeWar } from "./warView.svelte";
import type { ForumTab } from "./forum";

// The Forum stands in for this window's panes while open, taking turns with the other full-page views. Per window, not
// saved. `repo` is the project it shows (a main checkout), "" until one is picked: the workspace's, by default. `review`
// is the branch whose review page is open, if any.
export const forum = $state({ open: false, repo: "", tab: "reviews" as ForumTab, review: "" });

/** Hidden until the whole loop works: dev builds, or localStorage's `forum` set by hand. */
export const forumEnabled = (() => {
  if (import.meta.env.DEV) return true;
  try {
    return localStorage.getItem("forum") !== null;
  } catch {
    return false;
  }
})();

export function toggleForum() {
  forum.open = !forum.open;
  if (forum.open) (closeUsage(), closeSkills(), closeAgents(), closeSettings(), closeMcp(), closeWar());
}
export const closeForum = () => (forum.open = false);
export const openReview = (branch: string) => (forum.review = branch);
export const closeReview = () => (forum.review = "");
