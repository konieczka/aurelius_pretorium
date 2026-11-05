import { closeUsage } from "./usageView.svelte";
import { closeSkills } from "./skillsView.svelte";
import { closeAgents } from "./agentsView.svelte";
import { closeSettings } from "./settingsView.svelte";
import { closeMcp } from "./mcpView.svelte";
import { closeForum } from "./forumView.svelte";
import type { WarView } from "./war";

// The War Table stands in for this window's panes while open, taking turns with Usage, Skills, MCP, Agents and
// Settings. Open per window, not saved; the layout picked (Castra or Front line) and the Front line's columns, if
// arranged by hand, are remembered. An agent's terminal can be opened beside it (the side terminal), its width kept.
const KEY = "war:view", ORDER = "war:order", DOCK_W = "war:dock-w";
const read = (k: string) => {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
};
const write = (k: string, v: string | null) => {
  try {
    if (v === null) localStorage.removeItem(k);
    else localStorage.setItem(k, v);
  } catch {}
};
const savedOrder = (() => {
  try {
    const o = JSON.parse(read(ORDER) ?? "[]");
    return Array.isArray(o) ? o.filter((k): k is string => typeof k === "string") : [];
  } catch {
    return [];
  }
})();
export const DOCK_MIN = 360;
const savedDockW = Number(read(DOCK_W)) || 560;
export const war = $state({ open: false, view: (read(KEY) === "front" ? "front" : "castra") as WarView, order: savedOrder, dock: "", dockW: savedDockW });

export function toggleWar() {
  war.open = !war.open;
  if (!war.open) war.dock = "";
  else (closeUsage(), closeSkills(), closeAgents(), closeSettings(), closeMcp(), closeForum());
}
export const closeWar = () => ((war.open = false), (war.dock = ""));

/** Open agent `id`'s terminal (its tab's, or a detached shell's id) beside the table. */
export const openDock = (id: string) => (war.dock = id);
export const closeDock = () => (war.dock = "");

/** The side terminal's width, kept from DOCK_MIN to 60% of the window. */
export function setDockWidth(w: number) {
  war.dockW = Math.round(Math.max(DOCK_MIN, Math.min(w, innerWidth * 0.6)));
  write(DOCK_W, String(war.dockW));
}

export function setWarView(v: WarView) {
  war.view = v;
  write(KEY, v);
}

/** The Front line's columns by project, left to right; [] goes back to the workspaces' order. */
export function setWarOrder(keys: string[]) {
  war.order = keys;
  write(ORDER, keys.length ? JSON.stringify(keys) : null);
}
