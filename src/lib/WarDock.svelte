<script lang="ts">
  import { ArrowUpRight, GitCompare, GitBranch, MessageCircleQuestion, ShieldQuestion, X } from "@lucide/svelte";
  import { agentProvider } from "./agents.svelte";
  import { fmtSpan, type Row, type Status } from "./fleet";
  import { app, reviewFolder } from "./state.svelte";
  import { providerName } from "./usageStats";
  import { boardWindow, nameOf, showTab } from "./workspaces.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import Terminal from "./Terminal.svelte";
  import { closeDock, setDockWidth, war } from "./warView.svelte";

  // The side terminal: an agent's terminal beside the War Table, to answer it without leaving the table. `row` is
  // the agent the table shows for `war.dock`; gone when its terminal was closed.
  let { row }: { row: Row | undefined } = $props();

  const heading: Record<Status, string> = { attention: "Needs you", busy: "Working", idle: "Idle", asleep: "Not started" };
  const askText = (r: Row) => (r.asking === "approval" ? "Waiting for your approval" : r.asking === "question" ? "Asking you a question" : "Your turn");
  const title = (r: Row) => r.label || (agentProvider[r.agent] ? providerName[agentProvider[r.agent]] : r.agent);
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);

  const provider = $derived(row ? agentProvider[row.agent] : undefined);
  const repo = $derived(row ? app.repos[row.cwd] : undefined);
  // Its shell sends to one window only: one another window has open stays there
  const elsewhere = $derived(row?.board ? boardWindow(row.board) : "");

  const goTo = () => row?.ws && showTab(row.ws, row.id);

  // Wider or narrower by its left edge
  let resizing = $state<{ x: number; w: number } | null>(null);
  function grip(e: PointerEvent) {
    if (e.button !== 0) return;
    resizing = { x: e.clientX, w: war.dockW };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  const drag = (e: PointerEvent) => resizing && setDockWidth(resizing.w + resizing.x - e.clientX);
</script>

<aside class="war-dock" class:resizing={!!resizing} style:--w="{war.dockW}px" aria-label="Side terminal">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="grip" title="Drag to resize" onpointerdown={grip} onpointermove={drag} onpointerup={() => (resizing = null)} onpointercancel={() => (resizing = null)}></div>
  <div class="plate" data-status={row?.status}>
    <header>
      {#if row}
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
            <span>{row.ws ? nameOf(row.ws) : "Detached"}</span>
            <span class="sep"></span>
            <span title={row.cwd}>{base(repo?.root || row.cwd)}</span>
            {#if repo?.branch}<span class="sep"></span><span class="br"><GitBranch size={11} strokeWidth={1.5} />{repo.branch}</span>{/if}
          </p>
        {/key}
      {:else}
        <div class="who"><div class="name"><b>Terminal closed</b></div></div>
      {/if}
      <div class="acts">
        {#if row}<button type="button" class="icon-btn" onclick={() => reviewFolder(row.cwd)} title="Review its changes: Source Control shows its worktree" aria-label="Review its changes"><GitCompare size={15} strokeWidth={1.5} /></button>{/if}
        {#if row?.ws}<button type="button" class="icon-btn" onclick={goTo} title="Open in its workspace" aria-label="Open in its workspace"><ArrowUpRight size={15} strokeWidth={1.5} /></button>{/if}
        <button type="button" class="icon-btn" onclick={closeDock} title="Close the side terminal (⌘W)" aria-label="Close the side terminal"><X size={15} strokeWidth={1.5} /></button>
      </div>
    </header>

    <div class="core">
      {#if !row}
        <div class="note">
          <b>This agent's terminal was closed</b>
          <p>Pick another agent on the table.</p>
        </div>
      {:else if elsewhere}
        <div class="note">
          <b>Running in another window</b>
          <p>Its terminal is open there, and talks to one window at a time.</p>
          <button type="button" class="go" onclick={goTo}>Go there<span class="arrow"><ArrowUpRight size={13} strokeWidth={1.75} /></span></button>
        </div>
      {:else}
        {#key row.id}<Terminal tabId={row.id} cwd={row.cwd} tab={row.tab ?? undefined} />{/key}
      {/if}
    </div>
  </div>
</aside>

<style>
  /* A slab beside the table's, holding the terminal in a recessed core: slab and core share their curve */
  .war-dock {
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
  /* What needs you is ember everywhere on the table: its plate too */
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

  /* Status glyphs: Fleet's, as on the table */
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
  .note {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 6px;
    padding: 24px;
    text-align: center;
    color: var(--muted-foreground);
  }
  .note b {
    color: var(--foreground);
    font-weight: 600;
    font-size: 14px;
  }
  .note p {
    margin: 0;
    max-width: 34ch;
    font-size: 12.5px;
  }
  .go {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
    padding: 4px 4px 4px 14px;
    border: 0;
    border-radius: 9999px;
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
    font: 500 12.5px var(--font-sans);
    cursor: pointer;
    transition: transform var(--dur-quick) var(--ease-out-quint);
  }
  .go:active {
    transform: scale(0.98);
  }
  .arrow {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 9999px;
    background: var(--hover);
    transition: transform var(--dur-base) var(--ease-out-quint);
  }
  .go:hover .arrow {
    transform: translate(1px, -1px) scale(1.05);
  }

  @media (prefers-reduced-motion: reduce) {
    .war-dock,
    header,
    .glyph.attention {
      animation: none;
    }
  }
</style>
