<script module lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { message } from "@tauri-apps/plugin-dialog";
  import type { Provider } from "./usageStats";
  import type * as L from "./layout";
  import { activeTab, app, load, repoKey, runInTerminal, store } from "./state.svelte";
  import { repoFor, repos } from "./repos.svelte";

  type Launch = { agent: Provider; command: string | null };
  // The agents installed (looked up again on every opening: agents get installed meanwhile), the one started last
  // (New Agent starts it again), and whether new agents get a worktree of their own.
  export const made = $state({
    launchers: null as Launch[] | null,
    last: load<Provider>("lastAgent", "claude"),
    ownWorktree: load("agentWorktree", false),
    lastDir: load("lastAgentDir", ""),
    menu: false, // the menu is open: it takes ⌘A/⌘T/⌘N/⌘E/⇧⌘T to make panes in the folder it shows
  });

  /** Where a new pane starts by default: the focused pane's repo, else the first repo, else the workspace folder. */
  export const focusedPlace = () => {
    const t = activeTab();
    return (t && repoFor(repoKey(t))?.root) || repos.list[0]?.root || app.workspace;
  };
  const isRepo = (dir: string) => repos.list.some((r) => r.root === dir);

  /** ⌘A: an agent with the last used agent, worktree setting and folder (when it's in this workspace), else the defaults.
   * `spot`: where the edge + points (⌥-click on it). */
  export function quickAgent(spot?: L.Spot) {
    const d = made.lastDir;
    const at = d && (isRepo(d) || d === app.workspace) ? d : focusedPlace();
    startAgent(at, undefined, made.ownWorktree && isRepo(at), spot);
  }
  export async function lookLaunchers() {
    try {
      made.launchers = await invoke<Launch[]>("agent_launchers");
    } catch {
      made.launchers ??= [];
    }
  }

  /** Start an agent in `cwd` (one of the workspace's repos, or its folder): `provider`, else the last one started (or
   * the first installed). `worktree`: in a fresh one of the repo `cwd` is, on a branch of its own. `spot`: its pane
   * there (the edge +), else after the focused one. */
  export async function startAgent(cwd: string, provider?: Provider, worktree = false, spot?: L.Spot) {
    if (!made.launchers) await lookLaunchers();
    const all = made.launchers ?? [];
    const l = all.find((x) => x.agent === (provider ?? made.last) && x.command) ?? all.find((x) => x.command);
    if (!l?.command) return void message("No coding agent is installed. Install one (Claude Code, Codex…) and try again.", { kind: "warning" });
    made.last = l.agent;
    made.lastDir = cwd;
    store.set("lastAgent", JSON.stringify(l.agent));
    store.set("lastAgentDir", JSON.stringify(cwd));
    let at = cwd;
    if (worktree)
      try {
        at = (await invoke<{ path: string; branch: string }>("agent_worktree", { repo: cwd, name: `${l.agent}-${crypto.randomUUID().slice(0, 4)}` })).path;
      } catch (e) {
        return void message(`Couldn't make a worktree for the agent: ${e}`, { kind: "error" });
      }
    runInTerminal(at, l.command, spot);
  }
</script>


<script lang="ts">
  // The + on the panes' borders: it shows up where the pointer nears one, and what it makes goes there, splitting the
  // pane on that side (layout.ts insertAt), or along a whole side of the area from its outer rim. A ghost shows where.
  // With no panes it sits in the middle. Makes an agent, a terminal, a note or a browser.
  // shortcut: pages (native views drawn over their pane) get the pointer, so near a browser pane the + only shows over
  // the gap beside it; to do better the page would have to report pointer moves near its edges.
  import { Bot, Folder, Globe, NotebookPen, PenTool, Plus, SquareTerminal } from "@lucide/svelte";
  import KindTile from "./KindTile.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { tabLabel } from "./Pane.svelte";
  import { providerName } from "./usageStats";
  import { newCanvas, newNote, newTerminal, openBrowser } from "./state.svelte";
  import * as Lay from "./layout";

  let { empty = false }: { empty?: boolean } = $props();

  type Rect = { x: number; y: number; w: number; h: number };
  type Hit = { spot: Lay.Spot; x: number; y: number; ghost: Rect; label: string };
  const RIM = 8, EDGE = 24, R = 14; // px: the area's rim, how near a pane's edge, the +'s radius
  let layer: HTMLElement;
  let hit = $state<Hit | null>(null);
  let w = $state(0), h = $state(0);
  // The ghost waits until the pointer stays on one spot (the same pane edge) a while: shown at once it's distracting.
  const SETTLE = 1200; // ms
  const spotKey = $derived(hit ? `${hit.spot.id}:${hit.spot.side}` : "");
  let settled = $state(false);
  $effect(() => {
    settled = false;
    if (!spotKey) return;
    const t = setTimeout(() => (settled = true), SETTLE);
    return () => clearTimeout(t);
  });

  /** What the pointer at (x, y) in the area points at, if anything. */
  function look(x: number, y: number): Hit | null {
    const board = layer.parentElement!;
    const box = board.getBoundingClientRect();
    const gap = parseFloat(getComputedStyle(board).columnGap) || 8;
    const W = box.width, H = box.height;
    const vertical = (s: Lay.Side) => s === "left" || s === "right";
    const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
    const rim: Record<Lay.Side, number> = { left: x, right: W - x, top: y, bottom: H - y };
    const near = (Object.keys(rim) as Lay.Side[]).reduce((a, b) => (rim[a] <= rim[b] ? a : b));
    if (rim[near] < RIM) {
      const third = ((vertical(near) ? W : H) - gap) / 3;
      const ghost = near === "left" ? { x: 0, y: 0, w: third, h: H } : near === "right" ? { x: W - third, y: 0, w: third, h: H } : near === "top" ? { x: 0, y: 0, w: W, h: third } : { x: 0, y: H - third, w: W, h: third };
      return { spot: { id: "", side: near }, x: clamp(near === "left" ? 0 : near === "right" ? W : x, R, W - R), y: clamp(near === "top" ? 0 : near === "bottom" ? H : y, R, H - R), ghost, label: `New ${vertical(near) ? "column" : "row"} · ${near} of everything` };
    }
    let best: { id: string; r: Rect; side: Lay.Side; d: number } | null = null;
    for (const c of board.querySelectorAll<HTMLElement>(":scope > [data-pane]")) {
      const b = c.getBoundingClientRect();
      if (!b.width) continue;
      const r = { x: b.left - box.left, y: b.top - box.top, w: b.width, h: b.height };
      const inside = x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h ? 0 : 0.5; // on a shared border, the pane under the pointer wins
      const sides: [Lay.Side, number][] = [];
      if (y >= r.y && y <= r.y + r.h) sides.push(["left", Math.abs(x - r.x)], ["right", Math.abs(x - r.x - r.w)]);
      if (x >= r.x && x <= r.x + r.w) sides.push(["top", Math.abs(y - r.y)], ["bottom", Math.abs(y - r.y - r.h)]);
      for (const [side, d] of sides) if (d < EDGE && (!best || d + inside < best.d)) best = { id: c.dataset.pane!, r, side, d: d + inside };
    }
    if (!best) return null;
    const { r, side, id } = best;
    const half = (vertical(side) ? r.w : r.h) / 2 - gap / 2;
    const ghost = side === "left" ? { ...r, w: half } : side === "right" ? { ...r, x: r.x + r.w - half, w: half } : side === "top" ? { ...r, h: half } : { ...r, y: r.y + r.h - half, h: half };
    const edgeX = side === "left" ? r.x - gap / 2 : side === "right" ? r.x + r.w + gap / 2 : clamp(x, r.x + R + 4, r.x + r.w - R - 4);
    const edgeY = side === "top" ? r.y - gap / 2 : side === "bottom" ? r.y + r.h + gap / 2 : clamp(y, r.y + R + 4, r.y + r.h - R - 4);
    const tab = Lay.findTab(app.board, id);
    return { spot: { id, side }, x: clamp(edgeX, R, W - R), y: clamp(edgeY, R, H - R), ghost, label: `Split “${tab ? tabLabel(tab) : "pane"}” · ${side}` };
  }

  // Watched on the whole area, in the capture phase: terminals and editors don't pass pointer moves on.
  $effect(() => {
    const board = layer.parentElement!;
    const move = (e: PointerEvent) => {
      if (open || press) return;
      if (empty || e.buttons || app.dragging || app.floating) return void (hit = null); // resizing, moving a pane, a menu up
      // A control near a pane's edge (a pager, a column header) stays clickable: the + would cover it
      if ((e.target as Element).closest?.("[data-pane] :is(button, a, input, select, textarea, [role=button], [role=columnheader], [role=tab])")) return void (hit = null);
      const box = board.getBoundingClientRect();
      const next = look(e.clientX - box.left, e.clientY - box.top);
      // Reaching for the + keeps what it points at, unless that's on to the very rim (a + by the rim covers it)
      if ((e.target as Element).closest?.(".fab") && next?.spot.id !== "") return;
      hit = next;
    };
    const leave = () => !open && !press && (hit = null);
    board.addEventListener("pointermove", move, true);
    board.addEventListener("pointerleave", leave);
    return () => (board.removeEventListener("pointermove", move, true), board.removeEventListener("pointerleave", leave));
  });

  // Pressing and dragging the + resizes the gap under it, as if it weren't there: once it moves, the press goes to the
  // handle under the + (where the gap is) and the + gets out of the way. A press that doesn't move is a click.
  let press: { x: number; y: number; at: { x: number; y: number } } | null = null;
  let pressed = false;
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    press = { x: e.clientX, y: e.clientY, at: { x: b.left + b.width / 2, y: b.top + b.height / 2 } };
    pressed = false;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function drag(e: PointerEvent) {
    if (!press || Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4) return;
    const p = press;
    press = null;
    pressed = true;
    hit = null;
    (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    const handle = document.elementsFromPoint(p.at.x, p.at.y).find((el) => el.classList.contains("handle"));
    handle?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: p.x, clientY: p.y, pointerId: e.pointerId, button: 0, buttons: 1, isPrimary: true }));
  }
  const up = () => (press = null);

  // The menu
  let open = $state(false);
  $effect(() => void (app.floating = made.menu = open));
  let startIn = $state("");
  let at = $state<Lay.Spot | undefined>(undefined); // where what's made goes: the +'s spot as the menu opened
  let atLabel = $state("");
  const rootIsRepo = $derived(repos.list.some((r) => r.root === app.workspace));
  const places = $derived([...repos.list.map((r) => ({ root: r.root, name: r.name, color: r.color })), ...(rootIsRepo || !app.workspace ? [] : [{ root: app.workspace, name: "root", color: 0 }])]);
  function toggle(e: MouseEvent) {
    if (pressed) return void (pressed = false); // the end of a drag
    at = empty ? undefined : hit?.spot;
    atLabel = hit?.label ?? "";
    if (e.altKey && !open) return void (quickAgent(at), (hit = null));
    open = !open;
    if (!open) return;
    startIn = focusedPlace();
    lookLaunchers();
  }
  function close() {
    open = false;
    hit = null;
  }
  const usable = $derived((made.launchers ?? []).filter((l) => l.command));
  const lead = $derived(usable.find((l) => l.agent === made.last) ?? usable[0]);
  function make(kind: "agent" | "term" | "note" | "canvas" | "web", provider?: Provider) {
    close();
    if (kind === "agent") startAgent(startIn, provider, made.ownWorktree && isRepo(startIn), at);
    else if (kind === "term") newTerminal(startIn, at);
    else if (kind === "note") newNote(at, startIn || undefined);
    else if (kind === "canvas") newCanvas(at, startIn || undefined);
    else openBrowser("", undefined, at);
  }
  function setOwn(on: boolean) {
    made.ownWorktree = on;
    store.set("agentWorktree", String(on));
  }
  // While open, the shortcuts shown (⌘A, ⌘T, ⌘N, ⌘E, ⇧⌘T) make their pane in the folder picked below.
  function key(e: KeyboardEvent) {
    if (!open || (e.target as Element).closest?.("input, textarea") || e.ctrlKey || e.altKey) return;
    const l = e.key.toLowerCase();
    const k = !e.metaKey ? undefined : l === "t" ? (e.shiftKey ? "web" : "term") : e.shiftKey ? undefined : l === "a" ? "agent" : l === "n" ? "note" : l === "e" ? "canvas" : undefined;
    if (e.key === "Escape") close();
    else if (k) make(k);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  // The + sits on the border it points at (or mid-area when there are no panes); the menu opens beside it, kept inside.
  const px = $derived(empty ? w / 2 : (hit?.x ?? 0));
  const py = $derived(empty ? h / 2 - 64 : (hit?.y ?? 0)); // with no panes: above the empty area's hint
  let mw = $state(0), mh = $state(0);
  const GAP = 12;
  const clampTo = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
  const menuX = $derived(clampTo(px + R + GAP + mw <= w - 8 ? px + R + GAP : px - R - GAP - mw, 8, w - mw - 8)); // right of the +, else left
  const menuY = $derived(clampTo(empty ? py + R + GAP : py - 24, 8, h - mh - 8));
</script>

<svelte:window onkeydowncapture={key} onpointerdown={(e) => open && !layer.contains(e.target as Node) && close()} />

<div class="layer" bind:this={layer} bind:clientWidth={w} bind:clientHeight={h}>
  {#if hit && !empty && (settled || open)}
    {@const g = hit.ghost}
    <div class="ghost" style:left="{g.x}px" style:top="{g.y}px" style:width="{g.w}px" style:height="{g.h}px"><span>{hit.label}</span></div>
  {/if}
  {#if empty || hit}
    <button
      class="fab"
      class:open
      class:big={empty}
      style:left="{px}px"
      style:top="{py}px"
      onpointerdown={down}
      onpointermove={drag}
      onpointerup={up}
      onpointercancel={up}
      onclick={toggle}
      title={empty ? "New agent, terminal, note or browser" : `${hit?.label} (⌥-click: a new agent here)`}
      aria-label="Create"
      aria-haspopup="menu"
      aria-expanded={open}
    >
      <Plus size={empty ? 20 : 16} strokeWidth={2} />
    </button>
  {/if}
  {#if open}
    <div class="menu" role="menu" bind:offsetWidth={mw} bind:offsetHeight={mh} style:left="{menuX}px" style:top="{menuY}px">
      <div class="head"><b>Create</b><span>{at ? atLabel : "a pane after the focused one"}</span></div>
      <div class="item">
        <button class="main" role="menuitem" onclick={() => make("agent")} disabled={made.launchers !== null && !lead}>
          <span class="ico"><KindTile family="agent" size={22}><Bot size={13} strokeWidth={1.6} /></KindTile></span>
          <span class="two"><span>New agent</span><small>{lead ? providerName[lead.agent] : "No agent installed"}{made.ownWorktree ? " · own worktree" : ""}</small></span>
        </button>
        <span class="provs">
          {#each usable as l (l.agent)}
            <button class:on={l.agent === lead?.agent} onclick={() => make("agent", l.agent)} title="New {providerName[l.agent]}" aria-label="New {providerName[l.agent]}"><ProviderIcon provider={l.agent} size={13} /></button>
          {/each}
        </span>
        <kbd>⌘A</kbd>
      </div>
      <button class="item main" role="menuitem" onclick={() => make("term")}><span class="ico"><KindTile family="process" size={21}><SquareTerminal size={12} strokeWidth={1.6} /></KindTile></span><span class="two"><span>New terminal</span><small>{places.length > 1 ? "In the folder below" : "In the focused pane's repo"}</small></span><kbd>⌘T</kbd></button>
      <button class="item main" role="menuitem" onclick={() => make("note")}><span class="ico"><KindTile family="document" size={21}><NotebookPen size={10} strokeWidth={1.6} /></KindTile></span><span class="two"><span>New note</span><small>Markdown in the project's .pretorium</small></span><kbd>⌘N</kbd></button>
      <button class="item main" role="menuitem" onclick={() => make("canvas")}><span class="ico"><KindTile family="canvas" size={21}><PenTool size={11} strokeWidth={1.6} /></KindTile></span><span class="two"><span>New canvas</span><small>Excalidraw drawing in .pretorium</small></span><kbd>⌘E</kbd></button>
      <button class="item main" role="menuitem" onclick={() => make("web")}><span class="ico"><KindTile family="window" size={19}><Globe size={9} strokeWidth={1.75} /></KindTile></span><span class="two"><span>New browser</span><small>With this workspace's logins</small></span><kbd>⇧⌘T</kbd></button>
      {#if places.length > 1}
        <div class="sep"></div>
        <div class="opt">
          <span class="label">Start in</span>
          <div class="chips" role="radiogroup" aria-label="Start in">
            {#each places as p (p.root)}
              <button class="chip" class:on={startIn === p.root} role="radio" aria-checked={startIn === p.root} onclick={() => (startIn = p.root)} title={p.root} style:--rc={p.color ? `var(--repo-${p.color})` : "var(--faint)"}>
                {#if p.color}<span class="dot"></span>{:else}<Folder size={12} strokeWidth={1.5} />{/if}{p.name}
              </button>
            {/each}
          </div>
        </div>
      {/if}
      <label class="own" title={isRepo(startIn) ? "A fresh branch, agent/…, checked out beside the repo" : "The folder isn't a repo: agents start in it"}>
        <input type="checkbox" checked={made.ownWorktree} onchange={(e) => setOwn(e.currentTarget.checked)} />
        New agents get their own worktree
      </label>
    </div>
  {/if}
</div>

<style>
  .layer {
    position: absolute;
    inset: 0;
    z-index: 20;
    pointer-events: none;
  }
  .layer > * {
    pointer-events: auto;
  }
  .ghost {
    position: absolute;
    display: grid;
    place-items: center;
    box-sizing: border-box;
    border: 1.5px dashed var(--gold);
    border-radius: var(--r-pane);
    background: var(--gold-soft);
    pointer-events: none !important;
    transition: all var(--dur-quick) var(--ease-standard);
  }
  .ghost span {
    padding: 4px 10px;
    border-radius: 9999px;
    background: var(--float);
    backdrop-filter: var(--blur-float);
    -webkit-backdrop-filter: var(--blur-float);
    box-shadow: var(--sh-float);
    color: var(--foreground);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }
  /* Centered on its spot */
  .fab {
    position: absolute;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    margin: -14px 0 0 -14px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--gold);
    color: oklch(0.2 0.02 75);
    box-shadow: 0 0 0 3px var(--surface), var(--sh-float);
    cursor: pointer;
    touch-action: none;
  }
  .fab.big {
    width: 40px;
    height: 40px;
    margin: -20px 0 0 -20px;
  }
  .fab :global(svg) {
    transition: transform var(--dur-base) var(--ease-out-quint);
  }
  .fab.open :global(svg) {
    transform: rotate(45deg);
  }
  .fab:focus-visible {
    outline: 2px solid var(--gold);
    outline-offset: 3px;
  }
  .menu {
    position: absolute;
    width: 340px;
    padding: 8px;
    border-radius: var(--r-float);
    background: var(--float);
    backdrop-filter: var(--blur-float);
    -webkit-backdrop-filter: var(--blur-float);
    box-shadow: var(--sh-float);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 4px 8px 8px;
    color: var(--muted-foreground);
    font-size: 11px;
  }
  .head b,
  .label {
    color: var(--faint);
    font-size: 10.5px;
    font-weight: 500;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    border-radius: var(--r-control);
  }
  .main {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
    min-width: 0;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--r-control);
    background: none;
    color: var(--foreground);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  button.item.main {
    width: 100%;
  }
  .item:hover,
  .main:focus-visible {
    background: var(--hover);
    outline: none;
  }
  .main:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .ico {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    flex: none;
    border-radius: 10px;
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
  }
  .two {
    display: grid;
    flex: 1;
    min-width: 0;
    line-height: 1.3;
  }
  .two > span {
    font-size: 13px;
    font-weight: 500;
  }
  .two small {
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .provs {
    display: flex;
    gap: 2px;
  }
  .provs button {
    display: grid;
    padding: 3px;
    border: 0;
    border-radius: 6px;
    background: none;
    opacity: 0.55;
    cursor: pointer;
  }
  .provs button:hover,
  .provs button.on {
    background: var(--chip-on);
    opacity: 1;
  }
  kbd {
    flex: none;
    min-width: 30px;
    margin-right: 4px;
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--muted-foreground);
    font: 500 11px/1.2 var(--font-sans);
    letter-spacing: 0.06em;
    text-align: center;
  }
  .item:hover kbd {
    color: var(--foreground);
  }
  .sep {
    height: 1px;
    margin: 6px 8px;
    background: var(--border);
  }
  .opt {
    display: grid;
    gap: 6px;
    padding: 4px 8px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .chip.on {
    border-color: color-mix(in oklch, var(--rc) 60%, transparent);
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--rc);
  }
  .own {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 4px;
    color: var(--muted-foreground);
    font-size: 12px;
    cursor: pointer;
  }
  .own input {
    margin: 0;
    accent-color: var(--gold);
  }
  @media (prefers-reduced-motion: reduce) {
    .fab,
    .fab :global(svg) {
      transition: none;
    }
  }
</style>
