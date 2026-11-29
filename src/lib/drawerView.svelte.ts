import { agents, closeAgents } from "./agentsView.svelte";
import { closeMcp, mcp } from "./mcpView.svelte";
import { closeSettings, settings } from "./settingsView.svelte";
import { closeSkills, skills } from "./skillsView.svelte";
import { closeUsage, usage } from "./usageView.svelte";

// The right drawer holds Skills, MCP, Agents, Usage and Settings beside the board, which stays in view. Which one is
// open lives in each view's own state (they take turns); the drawer only keeps its width, remembered.
const KEY = "drawer:wide";
const read = () => {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
};
export const drawer = $state({ wide: read() });
export const DRAWER_W = 460, DRAWER_WIDE_W = 760;

export function toggleDrawerWide() {
  drawer.wide = !drawer.wide;
  try {
    localStorage.setItem(KEY, drawer.wide ? "1" : "0");
  } catch {}
}

export const drawerOpen = () => usage.open || skills.open || mcp.open || agents.open || settings.open;
export const closeDrawerView = () => (closeUsage(), closeSkills(), closeMcp(), closeAgents(), closeSettings());

/** Whether the keyboard is in the drawer: its ⌘W / ⌘S / ⌘E act there, and in the panes otherwise. */
export const inDrawer = () => !!document.activeElement?.closest(".drawer");
