import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { activeTab, tabOwner } from "./state.svelte";

// Workspace activity: recorded by the backend, on this Mac only, while turned on (Settings). Remembered across launches;
// every window mirrors the switch. Windows tell it when you're here (pointer, keys) and which folder is in front.
export const activity = $state({ on: false, keepDays: 90 as 30 | 90 | 0, record: 0 });

const read = (k: string) => {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
};
const write = (k: string, v: string) => {
  try {
    localStorage.setItem(k, v);
  } catch {}
};

{
  const keep = Number(read("activityKeep") ?? 90); // Number(null) is 0, which means forever
  if (keep === 30 || keep === 0 || keep === 90) activity.keepDays = keep;
}

function set(on?: boolean) {
  invoke<boolean>("activity_record", { on, keepDays: activity.keepDays }).then((v) => (activity.on = v)).catch(() => {});
}

export function setRecording(on: boolean) {
  write("activity", on ? "1" : "");
  set(on);
}

export function setKeepDays(days: 30 | 90 | 0) {
  activity.keepDays = days;
  write("activityKeep", String(days));
  if (activity.on) set(true); // prunes to the new length
}

export const clearActivity = () => invoke("activity_clear");

listen<boolean>("activity-on", ({ payload }) => (activity.on = payload)).catch(() => {});
listen<number>("activity-record", ({ payload }) => {
  if (document.hasFocus()) activity.record = payload; // shown by the window you're in
}).catch(() => {});
set(read("activity") ? true : undefined);

/** While mounted: tell the backend you're here (at most every 20 s) and which folder is in front of you. */
export function trackActivity() {
  let pinged = 0;
  const ping = () => {
    if (!activity.on) return;
    const now = Date.now();
    if (now - pinged < 20_000) return;
    pinged = now;
    invoke("activity_ping").catch(() => {});
  };
  // Only the window you're in says what's in front. Leaving it says "nothing" once no window of the app has focus: the
  // next window's focus may come first ("focusedWindow" is kept by Notices).
  let sent: string | null | undefined;
  const send = (folder: string | null) => {
    if (folder === sent) return;
    sent = folder;
    invoke("activity_focus", { folder }).catch(() => {});
  };
  const focus = () => {
    if (!activity.on) return void (sent = undefined);
    const t = document.hasFocus() ? activeTab() : undefined;
    if (t) send(tabOwner(t) || null);
  };
  const entered = () => ((sent = undefined), focus()); // another window may have said something else since
  let away: ReturnType<typeof setTimeout> | undefined;
  const blur = () => {
    clearTimeout(away);
    away = setTimeout(() => activity.on && !read("focusedWindow") && send(null), 300);
  };
  const events = ["pointerdown", "keydown", "wheel", "pointermove"] as const;
  events.forEach((e) => window.addEventListener(e, ping, { passive: true, capture: true }));
  window.addEventListener("focus", entered);
  window.addEventListener("blur", blur);
  const stop = $effect.root(() => {
    $effect(focus); // the focused pane, or recording, changed
  });
  return () => {
    events.forEach((e) => window.removeEventListener(e, ping, { capture: true }));
    window.removeEventListener("focus", entered);
    window.removeEventListener("blur", blur);
    clearTimeout(away);
    stop();
  };
}
