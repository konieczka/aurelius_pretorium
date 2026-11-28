<script module lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { message } from "@tauri-apps/plugin-dialog";
  import type { Provider } from "./usageStats";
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
    menu: false, // the menu is open: it takes ⌘A/⌘T/⌘N/⇧⌘T to make panes in the folder it shows
  });

  /** Where a new pane starts by default: the focused pane's repo, else the first repo, else the workspace folder. */
  export const focusedPlace = () => {
    const t = activeTab();
    return (t && repoFor(repoKey(t))?.root) || repos.list[0]?.root || app.workspace;
  };
  const isRepo = (dir: string) => repos.list.some((r) => r.root === dir);

  /** ⌘A: an agent with the last used agent, worktree setting and folder (when it's in this workspace), else the defaults. */
  export function quickAgent() {
    const d = made.lastDir;
    const at = d && (isRepo(d) || d === app.workspace) ? d : focusedPlace();
    startAgent(at, undefined, made.ownWorktree && isRepo(at));
  }
  export async function lookLaunchers() {
    try {
      made.launchers = await invoke<Launch[]>("agent_launchers");
    } catch {
      made.launchers ??= [];
    }
  }

  /** Start an agent in `cwd` (one of the workspace's repos, or its folder): `provider`, else the last one started (or
   * the first installed). `worktree`: in a fresh one of the repo `cwd` is, on a branch of its own. */
  export async function startAgent(cwd: string, provider?: Provider, worktree = false) {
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
    runInTerminal(at, l.command);
  }
</script>

<script lang="ts">
  // The + over the panes: makes an agent, a terminal, a note or a browser. It sits on the frame of the panes and slides
  // along whichever edge is nearest as it's dragged (arrow keys walk it too), so it can always be out of the way.
  import { Bot, Folder, Globe, NotebookPen, Plus, SquareTerminal } from "@lucide/svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { providerName } from "./usageStats";
  import { newNote, newTerminal, openBrowser } from "./state.svelte";

  type Edge = "top" | "right" | "bottom" | "left";
  const SIZE = 40, INSET = 14;
  let spot = $state(load<{ edge: Edge; t: number }>("createButton", { edge: "bottom", t: 0.97 }));
  let w = $state(0), h = $state(0); // the panes' area
  const along = (len: number) => INSET + spot.t * Math.max(0, len - 2 * INSET - SIZE);
  const x = $derived(spot.edge === "left" ? INSET : spot.edge === "right" ? w - INSET - SIZE : along(w));
  const y = $derived(spot.edge === "top" ? INSET : spot.edge === "bottom" ? h - INSET - SIZE : along(h));
  const keep = () => store.set("createButton", JSON.stringify(spot));
  // It slides when moved, but not into its first place (from the corner, before the area was measured).
  let placed = $state(false);
  $effect(() => void (w && h && !placed && requestAnimationFrame(() => (placed = true))));

  let press: { x: number; y: number } | null = null;
  let dragging = $state(false);
  let layer: HTMLElement;
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    press = { x: e.clientX, y: e.clientY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!press || (!dragging && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 5)) return;
    if (!dragging) (dragging = true), (open = false);
    const r = layer.getBoundingClientRect();
    const [px, py] = [e.clientX - r.left, e.clientY - r.top];
    const d: Record<Edge, number> = { left: px, right: r.width - px, top: py, bottom: r.height - py };
    const edge = (Object.keys(d) as Edge[]).reduce((a, b) => (d[a] <= d[b] ? a : b));
    const [pos, len] = edge === "top" || edge === "bottom" ? [px, r.width] : [py, r.height];
    spot = { edge, t: Math.min(1, Math.max(0, (pos - INSET - SIZE / 2) / Math.max(1, len - 2 * INSET - SIZE))) };
  }
  function up() {
    if (!press) return;
    press = null;
    if (dragging) setTimeout(() => (dragging = false)), keep(); // the click that ends a drag doesn't open the menu
  }
  function nudge(e: KeyboardEvent) {
    const step = { ArrowLeft: -0.1, ArrowUp: -0.1, ArrowRight: 0.1, ArrowDown: 0.1 }[e.key];
    if (step === undefined || open) return;
    e.preventDefault();
    spot.t = Math.min(1, Math.max(0, spot.t + step));
    keep();
  }

  // The menu
  let open = $state(false);
  $effect(() => void (app.floating = made.menu = open));
  let startIn = $state("");
  const rootIsRepo = $derived(repos.list.some((r) => r.root === app.workspace));
  const places = $derived([...repos.list.map((r) => ({ root: r.root, name: r.name, color: r.color })), ...(rootIsRepo || !app.workspace ? [] : [{ root: app.workspace, name: "root", color: 0 }])]);
  function toggle() {
    if (dragging) return;
    open = !open;
    if (!open) return;
    startIn = focusedPlace();
    lookLaunchers();
  }
  const usable = $derived((made.launchers ?? []).filter((l) => l.command));
  const lead = $derived(usable.find((l) => l.agent === made.last) ?? usable[0]);
  function make(kind: "agent" | "term" | "note" | "web", provider?: Provider) {
    open = false;
    if (kind === "agent") startAgent(startIn, provider, made.ownWorktree && isRepo(startIn));
    else if (kind === "term") newTerminal(startIn);
    else if (kind === "note") newNote();
    else openBrowser();
  }
  function setOwn(on: boolean) {
    made.ownWorktree = on;
    store.set("agentWorktree", String(on));
  }
  // While open, the shortcuts shown (⌘A, ⌘T, ⌘N, ⇧⌘T) make their pane in the folder picked below.
  function key(e: KeyboardEvent) {
    if (!open || (e.target as Element).closest?.("input, textarea") || e.ctrlKey || e.altKey) return;
    const l = e.key.toLowerCase();
    const k = !e.metaKey ? undefined : l === "t" ? (e.shiftKey ? "web" : "term") : e.shiftKey ? undefined : l === "a" ? "agent" : l === "n" ? "note" : undefined;
    if (e.key === "Escape") open = false;
    else if (k) make(k);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  // Opens away from the edge it sits on, kept inside the panes' area.
  let mw = $state(0), mh = $state(0);
  const GAP = 10;
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
  const menuX = $derived(clamp(spot.edge === "left" ? x + SIZE + GAP : spot.edge === "right" ? x - mw - GAP : x + SIZE / 2 - mw / 2, 8, w - mw - 8));
  const menuY = $derived(clamp(spot.edge === "top" ? y + SIZE + GAP : spot.edge === "bottom" ? y - mh - GAP : y + SIZE / 2 - mh / 2, 8, h - mh - 8));
</script>

<svelte:window onkeydowncapture={key} onpointerdown={(e) => open && !layer.contains(e.target as Node) && (open = false)} />

<div class="layer" class:dragging bind:this={layer} bind:clientWidth={w} bind:clientHeight={h}>
  {#if dragging}<div class="track"></div>{/if}
  <button
    class="fab"
    class:placed
    class:open
    style:transform="translate({x}px, {y}px)"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onclick={toggle}
    onkeydown={nudge}
    title="New agent, terminal, note or browser (drag along the edge to move it)"
    aria-label="Create"
    aria-haspopup="menu"
    aria-expanded={open}
  >
    <Plus size={20} strokeWidth={1.75} />
  </button>
  {#if open}
    <div class="menu" role="menu" bind:offsetWidth={mw} bind:offsetHeight={mh} style:left="{menuX}px" style:top="{menuY}px">
      <div class="head"><b>Create</b><span>a pane after the focused one</span></div>
      <div class="item">
        <button class="main" role="menuitem" onclick={() => make("agent")} disabled={made.launchers !== null && !lead}>
          <span class="ico"><Bot size={16} strokeWidth={1.5} /></span>
          <span class="two"><span>New agent</span><small>{lead ? providerName[lead.agent] : "No agent installed"}{made.ownWorktree ? " · own worktree" : ""}</small></span>
        </button>
        <span class="provs">
          {#each usable as l (l.agent)}
            <button class:on={l.agent === lead?.agent} onclick={() => make("agent", l.agent)} title="New {providerName[l.agent]}" aria-label="New {providerName[l.agent]}"><ProviderIcon provider={l.agent} size={13} /></button>
          {/each}
        </span>
        <kbd>⌘A</kbd>
      </div>
      <button class="item main" role="menuitem" onclick={() => make("term")}><span class="ico"><SquareTerminal size={16} strokeWidth={1.5} /></span><span class="two"><span>New terminal</span><small>{places.length > 1 ? "In the folder below" : "In the focused pane's repo"}</small></span><kbd>⌘T</kbd></button>
      <button class="item main" role="menuitem" onclick={() => make("note")}><span class="ico"><NotebookPen size={16} strokeWidth={1.5} /></span><span class="two"><span>New note</span><small>Markdown; ⌘S saves it</small></span><kbd>⌘N</kbd></button>
      <button class="item main" role="menuitem" onclick={() => make("web")}><span class="ico"><Globe size={16} strokeWidth={1.5} /></span><span class="two"><span>New browser</span><small>With this workspace's logins</small></span><kbd>⇧⌘T</kbd></button>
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
  .track {
    position: absolute;
    inset: 12px;
    border: 1.5px dashed var(--border-strong);
    border-radius: 26px;
    pointer-events: none !important;
  }
  .fab {
    position: absolute;
    left: 0;
    top: 0;
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border: 0;
    border-radius: 50%;
    background: var(--primary);
    color: var(--primary-foreground);
    box-shadow: 0 0 0 4px color-mix(in oklch, var(--surface) 70%, transparent), var(--sh-float);
    cursor: grab;
    touch-action: none;
  }
  .fab.placed {
    transition: transform var(--dur-base) var(--ease-out-quint);
  }
  .dragging .fab {
    cursor: grabbing;
    transition: none;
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
