import { agents } from "./agentsView.svelte";
import { mcp } from "./mcpView.svelte";
import { settings } from "./settingsView.svelte";
import { skills } from "./skillsView.svelte";
import { usage } from "./usageView.svelte";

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

/** Whether the keyboard is in the drawer: its ⌘W / ⌘S / ⌘E act there, and in the panes otherwise. */
export const inDrawer = () => !!document.activeElement?.closest(".drawer");
