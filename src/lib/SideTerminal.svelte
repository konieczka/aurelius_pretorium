<script lang="ts">
  import { GitCompare, GitBranch, MessageCircleQuestion, ShieldQuestion, X } from "@lucide/svelte";
  import { agentProvider, shells } from "./agents.svelte";
  import { fleetRows, fmtSpan, type Row, type Status } from "./fleet";
  import { app, reviewFolder } from "./state.svelte";
  import { providerName } from "./usageStats";
  import ProviderIcon from "./ProviderIcon.svelte";
  import Terminal, { disposeTerm } from "./Terminal.svelte";
  import { closeDock, dock, setDockWidth, type Docked } from "./forumView.svelte";

  // The side terminal: the terminal of an agent with no tab, beside the Forum or the panes, to answer it from there.
  let { shell }: { shell: Docked } = $props();

  // Until its agent shows up (this terminal may be what starts it) there's only what it was opened with
  const row = $derived.by((): Row => {
    const s = shells.all[shell.id];
    return (s && fleetRows([], { [shell.id]: s })[0]) ?? { ...shell, ws: null, board: null, tab: null, status: "asleep", asking: null, doing: null, about: null, since: null };
  });
  // A shell sends to one window: letting go of its terminal here means whichever window opens it next gets it all replayed.
  const id = $derived(shell.id); // derived: opening the same one again doesn't let go of it
  $effect(() => {
    const shown = id;
    return () => disposeTerm(shown, false);
  });

  const heading: Record<Status, string> = { attention: "Needs you", busy: "Working", idle: "Idle", asleep: "Not started" };
  const askText = (r: Row) => (r.asking === "approval" ? "Waiting for your approval" : r.asking === "question" ? "Asking you a question" : "Your turn");
  const title = (r: Row) => r.label || (agentProvider[r.agent] ? providerName[agentProvider[r.agent]] : r.agent);
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);

  const provider = $derived(agentProvider[row.agent]);
  const repo = $derived(app.repos[row.cwd]);

  // Wider or narrower by its left edge
  let resizing = $state<{ x: number; w: number } | null>(null);
  function grip(e: PointerEvent) {
    if (e.button !== 0) return;
    resizing = { x: e.clientX, w: dock.width };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  const drag = (e: PointerEvent) => resizing && setDockWidth(resizing.w + resizing.x - e.clientX);
</script>

<aside class="side-term" class:resizing={!!resizing} style:--w="{dock.width}px" aria-label="Side terminal">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="grip" title="Drag to resize" onpointerdown={grip} onpointermove={drag} onpointerup={() => (resizing = null)} onpointercancel={() => (resizing = null)}></div>
  <div class="plate" data-status={row.status}>
    <header>
      {#key row.id}
        <div class="who">
          <span class="badge" style:color={provider ? `var(--usage-${provider})` : undefined}>{#if provider}<ProviderIcon {provider} size={15} />{/if}</span>
          <div class="name">
            <b title={title(row)}>{title(row)}</b>
            <span class="state" class:hot={row.status === "attention"}>
              <span class="glyph {row.status}"></span>
              {#if row.asking === "approval"}<ShieldQuestion size={12} strokeWidth={1.75} />{:else if row.asking === "question"}<MessageCircleQuestion size={12} strokeWidth={1.75} />{/if}
              {row.status === "attention" ? askText(row) : heading[row.status]}{#if row.since !== null}<span class="faint">· {fmtSpan(row.since)}</span>{/if}
            </span>
          </div>
        </div>
        <p class="meta">
          <span>Detached</span>
          <span class="sep"></span>
          <span title={row.cwd}>{base(repo?.root || row.cwd)}</span>
          {#if repo?.branch}<span class="sep"></span><span class="br"><GitBranch size={11} strokeWidth={1.5} />{repo.branch}</span>{/if}
        </p>
      {/key}
      <div class="acts">
        <button type="button" class="icon-btn" onclick={() => reviewFolder(row.cwd)} title="Review its changes: Source Control shows its worktree" aria-label="Review its changes"><GitCompare size={15} strokeWidth={1.5} /></button>
        <button type="button" class="icon-btn" onclick={closeDock} title="Close the side terminal (⌘W)" aria-label="Close the side terminal"><X size={15} strokeWidth={1.5} /></button>
      </div>
    </header>

    <div class="core">
      {#key id}<Terminal tabId={id} cwd={row.cwd} />{/key}
    </div>
  </div>
</aside>

<style>
  /* A slab beside the page's, holding the terminal in a recessed core: slab and core share their curve */
  .side-term {
    --r: var(--r-pane);
    --inset: 6px;
    position: relative;
    flex: none;
    width: min(var(--w), 60%);
    min-width: 0;
    animation: enter var(--dur-base) var(--ease-out-quint);
  }
  @keyframes enter {
    from {
      opacity: 0;
      transform: translateX(24px);
    }
  }
  .grip {
    position: absolute;
    left: calc(-4px - var(--gap) / 2);
    top: 0;
    bottom: 0;
    width: 8px;
    z-index: 1;
    cursor: col-resize;
  }
  .grip::after {
    content: "";
    position: absolute;
    left: 3px;
    top: 50%;
    width: 2px;
    height: 36px;
    border-radius: 9999px;
    translate: 0 -50%;
    background: var(--faint);
    opacity: 0;
    transition: opacity var(--dur-quick) var(--ease-out-quint);
  }
  .grip:hover::after,
  .resizing .grip::after {
    opacity: 0.6;
  }
  .resizing {
    cursor: col-resize;
    user-select: none;
  }
  .plate {
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    height: 100%;
    padding: var(--inset);
    border-radius: var(--r);
    background: color-mix(in oklch, var(--surface) 96.5%, var(--foreground));
    box-shadow: var(--sh-slab);
    transition: box-shadow var(--dur-base) var(--ease-out-quint);
  }
  /* What needs you is ember, as in Fleet */
  .plate[data-status="attention"] {
    box-shadow: var(--sh-slab), 0 0 0 1px oklch(0.7 0.17 50 / 42%);
  }

  /* Rows of whole pixels: a terminal on a fractional one shows a hairline of its viewport at its edges */
  header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-rows: 30px 16px;
    gap: 6px 10px;
    padding: 6px 4px 10px 7px;
    animation: swap var(--dur-base) var(--ease-out-quint);
  }
  @keyframes swap {
    from {
      opacity: 0.4;
    }
  }
  .who {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .badge {
    flex: none;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    background: color-mix(in oklch, currentColor 12%, var(--surface));
    box-shadow: inset 0 0 0 1px color-mix(in oklch, currentColor 35%, transparent);
  }
  .name {
    display: grid;
    gap: 2px;
    min-width: 0;
  }
  .name b {
    overflow: hidden;
    font-weight: 600;
    font-size: 13.5px;
    letter-spacing: -0.005em;
    line-height: 1.25;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted-foreground);
    font-size: 12px;
    font-weight: 500;
  }
  .state.hot {
    color: oklch(0.52 0.16 48);
  }
  :global(.dark) .state.hot {
    color: oklch(0.82 0.13 60);
  }
  .faint {
    color: var(--faint);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 2px;
    grid-row: 1;
    grid-column: 2;
  }
  .meta {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding-left: 40px;
    color: var(--muted-foreground);
    font: 11.5px var(--font-mono);
    min-width: 0;
  }
  .meta span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .sep {
    flex: none;
    width: 3px;
    height: 3px;
    border-radius: 9999px;
    background: var(--faint);
  }
  .br {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  /* Status glyphs: Fleet's */
  .glyph {
    flex: none;
    display: inline-block;
    width: 7px;
    height: 7px;
    box-sizing: border-box;
    border-radius: 9999px;
  }
  .glyph.attention {
    background: oklch(0.68 0.18 52);
    box-shadow: 0 0 0 2px oklch(0.68 0.18 52 / 22%);
    animation: breathe 2.4s var(--ease-out-quint) infinite;
  }
  @keyframes breathe {
    50% {
      opacity: 0.55;
      transform: scale(0.82);
    }
  }
  .glyph.busy {
    border: 1.5px solid var(--gold);
    background: color-mix(in oklch, var(--gold) 30%, transparent);
  }
  .glyph.idle {
    border: 1.5px solid var(--faint);
  }
  .glyph.asleep {
    border: 1.5px dashed var(--faint);
  }

  .core {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    border-radius: calc(var(--r) - var(--inset));
    background: var(--surface);
    box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--foreground) 9%, transparent), inset 0 2px 6px -3px oklch(var(--shadow-tint) / 0.12);
  }
  .core :global(.term) {
    padding: 8px 0 0 12px;
  }
  @media (prefers-reduced-motion: reduce) {
    .side-term,
    header,
    .glyph.attention {
      animation: none;
    }
  }
</style>
