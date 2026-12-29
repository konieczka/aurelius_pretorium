<script lang="ts">
  import { FileText, GitCompare, GitBranch, MessageCircleQuestion, PanelsTopLeft, ShieldQuestion, X } from "@lucide/svelte";
  import { agentProvider, shells } from "./agents.svelte";
  import { fleetRows, fmtSpan, type Row, type Status } from "./fleet";
  import { app, reviewFolder } from "./state.svelte";
  import { providerName } from "./usageStats";
  import ProviderIcon from "./ProviderIcon.svelte";
  import Terminal, { disposeTerm } from "./Terminal.svelte";
  import { closeDock, dock, setDockWidth, strategy, type Docked } from "./forumView.svelte";
  import { documentLink, renderLocalMarkdown } from "./markdown";
  import { currentStage } from "./strategy";
  import { fail, openAsPane, resumeCard } from "./strategyActions";

  // The side terminal: the terminal of an agent with no tab, beside the Forum or the panes, to answer it from there.
  // For a Strategy card's agent it also shows the card's path through the columns, and each step's note.
  let { shell }: { shell: Docked } = $props();

  const card = $derived(shell.card ? strategy.board?.cards.find((c) => c.id === shell.card) : undefined);
  const stages = $derived(card?.stages.filter((s) => s.state !== "queued") ?? []);
  const current = $derived(card && currentStage(card));
  let picked = $state<number | null>(null); // a stage before this one, its note shown over the terminal
  $effect(() => {
    void shell.id;
    picked = null;
  });
  const note = $derived(picked === null ? null : stages.find((s) => s.id === picked));
  let resuming = $state(false);
  async function resume() {
    if (!card || resuming) return;
    resuming = true;
    await resumeCard(app.workspace, card).catch(fail);
    resuming = false;
  }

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
            <b title={card?.title ?? title(row)}>{card?.title ?? title(row)}</b>
            <span class="state" class:hot={row.status === "attention"}>
              <span class="glyph {row.status}"></span>
              {#if row.asking === "approval"}<ShieldQuestion size={12} strokeWidth={1.75} />{:else if row.asking === "question"}<MessageCircleQuestion size={12} strokeWidth={1.75} />{/if}
              {row.status === "attention" ? askText(row) : shell.idle ? "Not running" : heading[row.status]}{#if row.since !== null}<span class="faint">· {fmtSpan(row.since)}</span>{/if}
            </span>
          </div>
        </div>
        <p class="meta">
          <span>{current?.columnName ?? "Detached"}</span>
          <span class="sep"></span>
          <span title={row.cwd}>{base(card?.repo || repo?.root || row.cwd)}</span>
          {#if card}<span class="sep"></span><span class="br"><GitBranch size={11} strokeWidth={1.5} />{card.branch}</span>{:else if repo?.branch}<span class="sep"></span><span class="br"><GitBranch size={11} strokeWidth={1.5} />{repo.branch}</span>{/if}
        </p>
      {/key}
      <div class="acts">
        {#if !shell.idle}<button type="button" class="icon-btn" onclick={() => openAsPane(shell)} title="Open as a pane: the panes come back, with this one among them" aria-label="Open as a pane"><PanelsTopLeft size={15} strokeWidth={1.5} /></button>{/if}
        <button type="button" class="icon-btn" onclick={() => reviewFolder(row.cwd)} title="Review its changes: Source Control shows its worktree" aria-label="Review its changes"><GitCompare size={15} strokeWidth={1.5} /></button>
        <button type="button" class="icon-btn" onclick={closeDock} title="Close the side terminal (⌘W)" aria-label="Close the side terminal"><X size={15} strokeWidth={1.5} /></button>
      </div>
    </header>

    {#if stages.length > 1 || (stages.length && shell.idle)}
      <div class="stops" role="tablist" aria-label="Steps">
        {#each stages as s (s.id)}
          {@const live = s.id === current?.id}
          <button type="button" role="tab" class="stop" class:on={live ? picked === null : picked === s.id} class:done={s.state === "done"} class:problem={s.state === "problem"} aria-selected={live ? picked === null : picked === s.id} onclick={() => (picked = live ? null : s.id)}><i></i>{s.columnName}</button>
        {/each}
      </div>
    {/if}
    <div class="core">
      {#if !shell.idle}{#key id}<Terminal tabId={id} cwd={row.cwd} />{/key}{/if}
      {#if note || shell.idle}
        {@const s = note ?? current}
        <div class="paper">
          {#if s?.note}
            <span class="file"><FileText size={13} strokeWidth={1.5} />{s.noteFile}{#if s.summary}<span class="sum">· {s.summary}</span>{/if}</span>
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (delegated anchor clicks) -->
            <div class="md md-content" onclick={(ev) => documentLink(ev, `${s.dir}/.pretorium/strategy/${s.noteFile}`, shell.id)}>{@html renderLocalMarkdown(s.note)}</div>
          {:else if s}
            <p class="none">{s.columnName}'s agent left no note.</p>
          {/if}
          {#if shell.idle && !note}
            <div class="gone">
              <p>{agentProvider[row.agent] ? providerName[agentProvider[row.agent]] : row.agent} isn't running: the app was closed since, or its terminal was.</p>
              <button type="button" class="resume" disabled={resuming} onclick={resume}>Resume {agentProvider[row.agent] ? providerName[agentProvider[row.agent]] : row.agent}</button>
            </div>
          {/if}
        </div>
      {/if}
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

  /* A card's steps, as stops on a line */
  .stops {
    display: flex;
    gap: 0;
    padding: 0 10px 8px 12px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .stop {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex: none;
    height: 28px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12.5px;
    white-space: nowrap;
    cursor: pointer;
  }
  .stop + .stop::before {
    content: "";
    width: 18px;
    height: 1.5px;
    margin: 0 3px 0 10px;
    border-radius: 2px;
    background: var(--border-strong);
  }
  .stop i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--faint);
  }
  .stop.done i {
    background: var(--diff-add-gutter);
  }
  .stop.problem i {
    background: oklch(0.68 0.18 52);
  }
  .stop:hover {
    color: var(--foreground);
  }
  .stop.on {
    color: var(--foreground);
    font-weight: 600;
  }
  .stop.on i {
    box-shadow: 0 0 0 3px var(--gold-soft);
  }
  /* A step's note, over the terminal (which keeps running under it) */
  .paper {
    position: absolute;
    inset: 0;
    z-index: 1;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 20px 22px;
    overflow-y: auto;
    background: var(--surface);
  }
  .file {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted-foreground);
    font: 11.5px var(--font-mono);
  }
  .sum {
    overflow: hidden;
    font-family: var(--font-sans);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .md {
    max-width: 66ch;
    font-size: 13.5px;
    line-height: 1.6;
  }
  .none {
    margin: 0;
    color: var(--muted-foreground);
  }
  .gone {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    margin-top: auto;
    padding: 14px;
    border-radius: 12px;
    background: color-mix(in oklch, var(--foreground) 4%, transparent);
    color: var(--muted-foreground);
    font-size: 12.5px;
  }
  .gone p {
    margin: 0;
  }
  .resume {
    height: 32px;
    padding: 0 14px;
    border: 0;
    border-radius: 10px;
    background: var(--primary);
    color: var(--primary-foreground);
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }
  .resume:disabled {
    opacity: 0.5;
  }
  @media (prefers-reduced-motion: reduce) {
    .side-term,
    header,
    .glyph.attention {
      animation: none;
    }
  }
</style>
