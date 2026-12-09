<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { untrack } from "svelte";
  import { Check, Plus, Settings2, X } from "@lucide/svelte";
  import { agentProvider, refreshDiff, shells } from "./agents.svelte";
  import { conflictsWithMain } from "./forumGit";
  import { closeForum, dock, strategy } from "./forumView.svelte";
  import { disposeTerm } from "./Terminal.svelte";
  import { boardOfTab } from "./workspaces.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { navRepos, repos } from "./repos.svelte";
  import { app } from "./state.svelte";
  import { cardState, currentStage, shelf, tally, titleOf, type Board, type Card, type Column } from "./strategy";
  import { agentName, fail } from "./strategyActions";
  import StrategyCard from "./StrategyCard.svelte";
  import StrategyColumn from "./StrategyColumn.svelte";
  import StrategySheet from "./StrategySheet.svelte";

  // Strategy: the workspace's worktrees moving through columns, each column an agent with a prompt. It stands in for the
  // panes like the Forum. The board is the workspace's folder: all of its repos share it, marked in their colours.
  const at = $derived(app.workspace);
  const scanned = $derived(repos.of === app.workspace);
  const repoList = $derived(scanned ? navRepos() : []);
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const colorOf = (repo: string) => repos.list.find((r) => r.root === repo)?.color ?? 0;

  // ---- the board, read on opening, on every change any window makes, and every few seconds in sight (git moves on its own) ----
  let board = $state<Board | null>(null);
  let error = $state("");
  let looking = false;
  let again = false;
  let lookedAt = 0;
  async function look() {
    const was = at;
    if (!was) return;
    if (looking) return void (again = true);
    looking = true;
    lookedAt = Date.now();
    try {
      const b = await invoke<Board>("strategy_get", { board: was });
      if (was === at) (board = b), (error = "");
    } catch (e) {
      if (was === at) error = String(e);
    } finally {
      looking = false;
      if (again) (again = false), look();
    }
  }
  $effect(() => {
    void at;
    untrack(() => {
      board = null;
      sheet = null;
      settings = null;
      look();
    });
  });
  $effect(() => {
    const off = listen("tasks-changed", () => look());
    return () => void off.then((f) => f?.());
  });
  $effect(() => {
    void shells.polled;
    untrack(() => {
      if (document.visibilityState === "visible" && Date.now() - lookedAt >= (document.hasFocus() ? 5000 : 15_000)) look();
    });
  });

  const shellOf = (c: Card) => shells.all[currentStage(c)?.shellId ?? ""];
  const states = $derived(new Map((board?.cards ?? []).map((c) => [c.id, cardState(c, shellOf(c), agentName)])));
  const count = $derived(tally([...states.values()]));
  const shelved = $derived(board ? shelf(repoList, board.cards) : []);
  const cardsIn = (col: number) => (board?.cards ?? []).filter((c) => c.columnId === col);

  // Done cards' agents count as looked at while the board is in sight: they can go to sleep
  $effect(() => {
    const seen = (board?.cards ?? []).flatMap((c) => (states.get(c.id)?.id === "done" ? (currentStage(c)?.shellId ?? []) : []));
    untrack(() => {
      if (seen.join() !== strategy.seen.join()) strategy.seen = seen;
    });
  });
  $effect(() => {
    strategy.board = board;
  });
  $effect(() => () => {
    strategy.seen = [];
    strategy.board = null;
  });

  // A delivered card's agent has nothing left to do once it reported: ended when it's idle and out of sight (a pane, or the
  // side terminal, is in sight), which ends its run too
  $effect(() => {
    void shells.polled;
    const done = board?.delivered ?? [];
    untrack(() => {
      for (const k of done) {
        const s = currentStage(k);
        const sh = s?.shellId ? shells.all[s.shellId] : undefined;
        if (!s?.shellId || !sh || s.state === "started" || sh.busy || sh.asking || dock.shell?.id === s.shellId || boardOfTab(s.shellId)) continue;
        disposeTerm(s.shellId);
      }
    });
  });

  // What git says beyond the backend's look: each card's size, and whether it conflicts with main (both kept by tips)
  let conflicted = $state<Record<number, boolean>>({});
  const tips = new Map<string, string>();
  $effect(() => {
    const b = board;
    if (!b) return;
    untrack(() => {
      for (const c of b.cards) {
        if (tips.get(c.worktree) !== c.tip || shellOf(c)?.busy) tips.set(c.worktree, c.tip), refreshDiff(c.worktree);
        const m = b.mains[c.repo];
        if (c.ahead && c.tip && m?.tip) conflictsWithMain(c.repo, m.branch, m.tip, c.tip).then((x) => conflicted[c.id] !== x && (conflicted[c.id] = x), () => {});
        else if (conflicted[c.id]) delete conflicted[c.id];
      }
    });
  });

  // ---- moving cards: a drop or a button opens the sheet on the column it's going to ----
  type Shelved = (typeof shelved)[number];
  let sheet = $state<{ card: Card | null; column: number } | null>(null);
  let settings = $state<{ column: Column | null } | null>(null); // a column's settings, or a new one's (null)
  $effect(() => void (sheet && untrack(() => (settings = null))));
  $effect(() => void (settings && untrack(() => (sheet = null))));
  let dragging: { card: Card } | { shelf: Shelved } | null = null;
  let over = $state<number | null>(null);

  /** A worktree from the shelf becomes a card first (with no column), so the sheet has one to move. */
  async function cardOf(s: Shelved) {
    if (s.card) return s.card;
    return invoke<Card>("strategy_place", { req: { board: at, repo: s.repo, worktree: s.path, title: titleOf(s.branch), column: null } });
  }
  async function moveTo(column: number, what: typeof dragging) {
    if (!what) return;
    try {
      const card = "card" in what ? what.card : await cardOf(what.shelf);
      if (card.columnId !== column || !currentStage(card)) sheet = { card, column };
    } catch (e) {
      fail(e);
    }
  }
  const dragStart = (e: DragEvent, what: NonNullable<typeof dragging>, label: string) => {
    dragging = what;
    e.dataTransfer?.setData("text/plain", label);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
  };
  function drop(e: DragEvent, column: number) {
    e.preventDefault();
    const what = dragging;
    (dragging = null), (over = null);
    moveTo(column, what);
  }
  const leave = (e: DragEvent) => !(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null) && (over = null);
  const closeSheet = () => ((sheet = null), look());
  const closeSettings = () => ((settings = null), look());
  /** A popover opens rightwards from its column, or leftwards from its right edge when it wouldn't fit in the page. */
  function fit(el: HTMLElement) {
    const pop = el.firstElementChild as HTMLElement | null;
    const page = el.closest(".strategy")?.getBoundingClientRect();
    if (pop && page && el.getBoundingClientRect().left + pop.offsetWidth > page.right) el.classList.add("right");
  }
</script>

<svelte:window ondragend={() => ((dragging = null), (over = null))} onkeydown={(e) => e.key === "Escape" && ((sheet = null), (settings = null))} />

<div class="strategy">
  <header>
    <h1>Strategy</h1>
    {#if count.need}<span class="st hot"><span class="gl hot"></span>{count.need} need{count.need === 1 ? "s" : ""} you</span>{/if}
    {#if count.ready}<span class="st ok"><Check size={14} strokeWidth={2} />{count.ready} ready to move on</span>{/if}
    {#if count.working}<span class="st"><span class="gl busy"></span>{count.working} working</span>{/if}
    <span class="fill"></span>
    {#if board?.columns.length && repoList.length}
      <button class="btn pri new" type="button" onclick={() => (sheet = { card: null, column: board!.columns[0].id })}><Plus size={14} strokeWidth={1.75} />New worktree</button>
    {/if}
    <button class="icon-btn" type="button" onclick={closeForum} title="Close (⌘W)" aria-label="Close Strategy"><X size={15} strokeWidth={1.5} /></button>
  </header>

  {#if scanned && !repoList.length}
    <p class="empty">Open a folder with a git repository to move its work through your agents here.</p>
  {:else if error}
    <p class="empty">Couldn't read the board: {error}</p>
  {:else if !board}
    <p class="empty">Loading…</p>
  {:else}
    <div class="cols">
      {#each board.columns as k (k.id)}
        {@const cards = cardsIn(k.id)}
        {@const p = agentProvider[k.agent]}
        <section class="tray" class:over={over === k.id} aria-label={k.name} ondragover={(e) => (e.preventDefault(), (over = k.id))} ondragleave={leave} ondrop={(e) => drop(e, k.id)}>
          <div class="tray-head">
            <span class="rnd" style:color={p ? `var(--usage-${p})` : undefined}>{#if p}<ProviderIcon provider={p} size={17} />{/if}</span>
            <span class="tray-name">
              <span class="name">{k.name}{#if cards.length}<span class="n">{cards.length}</span>{/if}</span>
              <span class="agent">{k.agent ? agentName(k.agent) : "No agent"}</span>
            </span>
            <button type="button" class="icon-btn gear" class:on={settings?.column?.id === k.id} aria-label="{k.name} settings" title="Settings" onclick={() => (settings = { column: k })}><Settings2 size={15} strokeWidth={1.5} /></button>
          </div>
          <div class="list">
            {#if over === k.id}
              <div class="slot on">{k.agent ? `Drop to ${k.delivers ? "deliver it with" : "start"} ${agentName(k.agent)}` : "Drop to move it here"}</div>
            {:else if !cards.length}
              <div class="slot">{k.delivers ? "Worktrees ready to merge go here" : k.agent ? `Drop a worktree here to start ${agentName(k.agent)} on it` : "Drop a worktree here"}</div>
            {/if}
            {#each cards as c (c.id)}
              <StrategyCard card={c} look={states.get(c.id)!} cols={board.columns} color={colorOf(c.repo)} repoName={base(c.repo)} conflicted={!!conflicted[c.id]} ondrag={(e) => dragStart(e, { card: c }, c.title)} onsheet={(column) => (sheet = { card: c, column })} />
            {/each}
            {#if k.delivers && board.delivered.length}
              <div class="delivered">
                <span class="dh">Delivered to main</span>
                {#each board.delivered.slice(0, 6) as d (d.id)}
                  <div class="drow"><span class="sq" style:--rc="var(--repo-{colorOf(d.repo) || 1})" title={base(d.repo)}></span><span class="dt">{d.title}</span><span class="sha">{d.mergedSha?.slice(0, 7)}</span></div>
                {/each}
              </div>
            {/if}
          </div>
          {#if sheet && sheet.column === k.id}
            <div class="anchor" use:fit>
              {#key sheet}<StrategySheet {board} {at} card={sheet.card} column={sheet.column} repos={repoList.map((r) => ({ root: r.root, name: r.name, color: r.color }))} {colorOf} onclose={closeSheet} />{/key}
            </div>
          {:else if settings?.column?.id === k.id}
            <div class="anchor" use:fit>
              {#key k.id}<StrategyColumn {board} {at} column={settings.column} onclose={closeSettings} onmoved={look} />{/key}
            </div>
          {/if}
        </section>
      {/each}
      <div class="add">
        <button type="button" class="icon-btn" class:on={settings && !settings.column} aria-label="Add a column" title="Add a column" onclick={() => (settings = { column: null })}><Plus size={16} strokeWidth={1.5} /></button>
        {#if settings && !settings.column}
          <div class="anchor right"><StrategyColumn {board} {at} column={null} onclose={closeSettings} onmoved={look} /></div>
        {/if}
      </div>
    </div>
    {#if shelved.length}
      <div class="shelf">
        <span class="sh-label">Not in a column</span>
        {#each shelved as s (s.path)}
          <button class="chip" type="button" draggable="true" title="{s.path}: drag it to a column" ondragstart={(e) => dragStart(e, { shelf: s }, s.branch)} onclick={() => moveTo(board!.columns[0].id, { shelf: s })}><span class="sq" style:--rc="var(--repo-{colorOf(s.repo) || 1})"></span>{s.branch}</button>
        {/each}
      </div>
    {/if}
  {/if}
  {#if sheet || settings}<button class="scrim" type="button" tabindex="-1" aria-label="Cancel" onclick={() => ((sheet = null), (settings = null))}></button>{/if}
</div>

<style>
  /* The board's own surfaces, on the app's colours: recessed trays, raised cards, an ember for what needs you */
  .strategy {
    --chip: oklch(0.998 0.006 82);
    --well: oklch(0.28 0.03 70 / 5%);
    --trough: linear-gradient(oklch(1 0.01 82 / 50%), oklch(1 0.01 82 / 26%));
    --float-solid: oklch(0.992 0.01 82);
    --sh-trough: inset 0 1px 0 oklch(1 0 0 / 70%), 0 0 0 1px oklch(var(--shadow-tint) / 6%);
    --sh-card: inset 0 1px 0 var(--hl), 0 0 0 1px oklch(var(--shadow-tint) / 6%), 0 1px 2px oklch(var(--shadow-tint) / 7%), 0 10px 20px -14px oklch(var(--shadow-tint) / 28%);
    --sh-up: inset 0 1px 0 var(--hl), 0 0 0 1px oklch(var(--shadow-tint) / 8%), 0 2px 4px oklch(var(--shadow-tint) / 7%), 0 20px 32px -18px oklch(var(--shadow-tint) / 42%);
    --sh-hot: inset 0 1px 0 var(--hl), 0 0 0 1px oklch(0.68 0.18 52 / 42%), 0 1px 2px oklch(0.5 0.12 50 / 10%), 0 18px 30px -18px oklch(0.55 0.15 50 / 48%);
    --sh-rest: 0 0 0 1px oklch(var(--shadow-tint) / 6%);
    --ember: oklch(0.68 0.18 52);
    --ember-tx: oklch(0.48 0.14 46);
    --ember-bg: oklch(0.76 0.14 62 / 11%);
    --add: oklch(0.46 0.12 145);
    --del: oklch(0.5 0.17 25);
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    color: var(--foreground);
    font-size: 13px;
    line-height: 1.4;
  }
  :global(.dark) .strategy {
    --chip: oklch(0.245 0.014 66);
    --well: oklch(0.06 0.02 70 / 34%);
    --trough: linear-gradient(oklch(0.95 0.02 80 / 5.5%), oklch(0.95 0.02 80 / 2.5%));
    --float-solid: oklch(0.225 0.015 76);
    --sh-trough: inset 0 1px 0 oklch(0.95 0.01 80 / 5%), 0 0 0 1px oklch(0.95 0.01 80 / 5%);
    --sh-card: inset 0 1px 0 var(--hl), 0 0 0 1px oklch(0.95 0.01 80 / 5%), 0 1px 2px oklch(var(--shadow-tint) / 40%), 0 12px 22px -14px oklch(var(--shadow-tint) / 90%);
    --sh-up: inset 0 1px 0 oklch(0.95 0.01 80 / 12%), 0 0 0 1px oklch(0.95 0.01 80 / 9%), 0 2px 4px oklch(var(--shadow-tint) / 40%), 0 22px 34px -16px oklch(var(--shadow-tint) / 95%);
    --sh-hot: inset 0 1px 0 var(--hl), 0 0 0 1px oklch(0.72 0.16 55 / 50%), 0 18px 34px -18px oklch(0.55 0.15 50 / 55%);
    --sh-rest: 0 0 0 1px oklch(0.95 0.01 80 / 6%);
    --ember-tx: oklch(0.83 0.12 62);
    --ember-bg: oklch(0.72 0.15 58 / 10%);
    --add: oklch(0.78 0.12 145);
    --del: oklch(0.76 0.14 25);
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 20px;
    flex: none;
    padding: 14px 4px 16px 14px;
  }
  h1 {
    margin: 0 6px 0 0;
    font-size: 25px;
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.028em;
  }
  .fill {
    flex: 1;
  }
  .new {
    height: 34px;
    padding: 0 14px 0 11px;
    border-radius: 11px;
  }
  .empty {
    margin: 48px 0;
    color: var(--muted-foreground);
    text-align: center;
  }
  .cols {
    display: flex;
    flex: 1;
    gap: 8px;
    min-height: 0;
    padding: 1px 1px 4px;
    overflow-x: auto;
  }
  .tray {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1 0 252px;
    min-width: 0;
    min-height: 0;
    border-radius: 20px;
    background: var(--trough);
    box-shadow: var(--sh-trough);
    transition: box-shadow var(--dur-base) var(--ease-out-quint);
  }
  .tray.over {
    box-shadow: var(--sh-trough), 0 0 0 2px var(--gold);
  }
  .tray-head {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
    padding: 12px 14px 10px 12px;
  }
  .gear {
    opacity: 0;
    transition: opacity var(--dur-quick) var(--ease-out-quint);
  }
  .tray:hover .gear,
  .gear:focus-visible,
  .gear.on {
    opacity: 1;
  }
  .add {
    position: relative;
    flex: none;
    padding-top: 12px;
  }
  .tray-name {
    display: flex;
    flex-direction: column;
    gap: 1px;
    flex: 1;
    min-width: 0;
  }
  .name {
    display: flex;
    align-items: baseline;
    gap: 7px;
    font-size: 14.5px;
    font-weight: 600;
    letter-spacing: -0.012em;
  }
  .n {
    color: var(--muted-foreground);
    font-size: 12.5px;
    font-weight: 400;
    letter-spacing: 0;
  }
  .agent {
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .list {
    display: flex;
    flex-direction: column;
    flex: 1;
    gap: 6px;
    min-height: 0;
    padding: 2px 6px 6px;
    overflow-y: auto;
    border-radius: 0 0 20px 20px;
  }
  .slot {
    flex: none;
    padding: 18px 16px;
    border: 1.5px dashed var(--border-strong);
    border-radius: 14px;
    color: var(--muted-foreground);
    font-size: 12.5px;
    line-height: 1.45;
    text-align: center;
    text-wrap: balance;
  }
  .slot.on {
    border-color: var(--gold);
    background: var(--gold-soft);
    color: var(--foreground);
    font-weight: 500;
  }
  .delivered {
    display: flex;
    flex-direction: column;
    gap: 11px;
    margin-top: auto;
    padding: 20px 10px 10px;
  }
  .dh {
    padding-bottom: 2px;
    font-weight: 500;
  }
  .drow {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
  }
  .dt {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sha {
    color: var(--muted-foreground);
    font-family: var(--font-mono);
    font-size: 11px;
  }
  /* The sheet hangs from its column's top, over the board; near the right edge it opens leftwards */
  .anchor {
    position: absolute;
    z-index: 6;
    top: 0;
    bottom: 0;
    left: 0;
    pointer-events: none;
  }
  .anchor.right {
    left: auto;
    right: 0;
  }
  .anchor > :global(*) {
    position: relative;
    pointer-events: auto;
  }
  .anchor.right > :global(*) {
    margin-left: auto;
  }
  .shelf {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    flex: none;
    padding: 12px 8px 4px 14px;
    color: var(--muted-foreground);
    font-size: 12.5px;
  }
  .sh-label {
    margin-right: 6px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 28px;
    padding: 0 11px 0 9px;
    border: 0;
    border-radius: 9px;
    background: var(--trough);
    box-shadow: var(--sh-trough);
    color: var(--foreground);
    font-family: var(--font-mono);
    font-size: 11.5px;
    cursor: grab;
  }
  .scrim {
    position: absolute;
    inset: 0;
    z-index: 4;
    padding: 0;
    border: 0;
    background: var(--scrim);
    cursor: default;
    animation: fade var(--dur-base) var(--ease-out-quint);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }

  /* Shared by the board's cards, the sheet and the column settings */
  .strategy :global(.choice) {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
  }
  .strategy :global(.choice label) {
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
  }
  .strategy :global(.choice input) {
    margin: 0;
    accent-color: var(--primary);
  }
  /* Placed by its .anchor */
  .strategy :global(.pop) {
    display: flex;
    flex-direction: column;
    gap: 16px;
    width: 480px;
    max-width: calc(100vw - 32px);
    max-height: 100%;
    padding: 18px;
    overflow-y: auto;
    border-radius: var(--r-float);
    background: var(--float-solid);
    box-shadow: var(--sh-float);
    cursor: default;
    animation: strategy-pop 0.34s var(--ease-out-quint);
  }
  @keyframes -global-strategy-pop {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.98);
    }
  }
  .strategy :global(.top) {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: -4px;
  }
  .strategy :global(.pop h2) {
    flex: 1;
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .strategy :global(.seg) {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    border-radius: 11px;
    background: var(--well);
  }
  .strategy :global(.seg button) {
    flex: 1 1 auto;
    height: 28px;
    padding: 0 8px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
    transition: color var(--dur-quick) var(--ease-out-quint);
  }
  .strategy :global(.seg button:hover) {
    color: var(--foreground);
  }
  .strategy :global(.seg button.on) {
    background: var(--chip);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
    font-weight: 500;
  }
  .strategy :global(.field-row) {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .strategy :global(.lab) {
    font-size: 12.5px;
    font-weight: 500;
  }
  .strategy :global(.mut) {
    color: var(--muted-foreground);
    font-size: 12px;
    font-weight: 400;
  }
  .strategy :global(.field) {
    box-sizing: border-box;
    width: 100%;
    padding: 9px 12px;
    border: 0;
    border-radius: 10px;
    background: var(--chip);
    box-shadow: inset 0 0 0 1px var(--border-strong);
    color: var(--foreground);
    font: inherit;
    font-size: 13px;
    line-height: 1.5;
  }
  .strategy :global(textarea.field) {
    resize: vertical;
  }
  .strategy :global(.field:focus) {
    outline: 0;
    box-shadow:
      inset 0 0 0 1.5px var(--gold),
      0 0 0 4px var(--gold-soft);
  }
  .strategy :global(.acts) {
    position: sticky;
    bottom: -18px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: -4px -18px -18px;
    padding: 12px 18px 18px;
    background: var(--float-solid);
    box-shadow: 0 -10px 12px -2px var(--float-solid);
  }
  .strategy :global(.sq) {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 2.5px;
    background: var(--rc);
  }
  .strategy :global(.repo) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    height: 21px;
    padding: 0 7px;
    border-radius: 6px;
    background: color-mix(in oklab, var(--rc) 12%, transparent);
    color: color-mix(in oklab, var(--rc) 58%, var(--foreground));
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }
  .strategy :global(.br) {
    overflow: hidden;
    min-width: 0;
    color: var(--muted-foreground);
    font-family: var(--font-mono);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .strategy :global(.rnd) {
    display: grid;
    place-items: center;
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--chip);
    box-shadow: var(--sh-chip);
  }
  .strategy :global(.st) {
    display: flex;
    align-items: center;
    gap: 7px;
    font-weight: 500;
  }
  .strategy :global(.st.hot) {
    color: var(--ember-tx);
  }
  .strategy :global(.st.ok) {
    color: var(--add);
  }
  .strategy :global(.st > time) {
    margin-left: auto;
    color: var(--muted-foreground);
    font-size: 12px;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .strategy :global(.gl) {
    flex: none;
    width: 8px;
    height: 8px;
    margin: 0 2px;
    border: 1.5px solid var(--muted-foreground);
    border-radius: 99px;
  }
  .strategy :global(.gl.hot) {
    border: 0;
    background: var(--ember);
    box-shadow: 0 0 0 3px oklch(0.68 0.18 52 / 18%);
  }
  .strategy :global(.gl.busy) {
    border: 0;
    background: var(--gold);
    box-shadow: 0 0 0 3px var(--gold-soft);
  }
  .strategy :global(.gl.wait) {
    border-style: dashed;
  }
  .strategy :global(.btn) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    height: 30px;
    padding: 0 12px;
    border: 0;
    border-radius: 9px;
    background: var(--hover);
    color: var(--foreground);
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color var(--dur-quick) var(--ease-out-quint),
      transform var(--dur-quick) var(--ease-out-quint);
  }
  .strategy :global(.btn:hover) {
    background: color-mix(in oklch, var(--hover), var(--foreground) 5%);
  }
  .strategy :global(.btn:active) {
    transform: scale(0.975);
  }
  .strategy :global(.btn:disabled) {
    opacity: 0.5;
    cursor: default;
  }
  .strategy :global(.btn.pri) {
    background: var(--primary);
    box-shadow: inset 0 1px 0 oklch(1 0 0 / 14%), 0 1px 2px oklch(var(--shadow-tint) / 24%), 0 8px 14px -8px oklch(var(--shadow-tint) / 50%);
    color: var(--primary-foreground);
  }
  .strategy :global(.btn.pri:hover) {
    background: color-mix(in oklch, var(--primary) 88%, var(--primary-foreground));
  }
  .strategy :global(.btn.big) {
    height: 36px;
    padding: 0 14px;
    border-radius: 11px;
    font-size: 13px;
  }
  .strategy :global(.btn kbd) {
    display: inline-grid;
    place-items: center;
    height: 20px;
    margin-right: -6px;
    padding: 0 6px;
    border-radius: 6px;
    background: oklch(1 0 0 / 13%);
    font: 500 11px/1 var(--font-sans);
  }
  .strategy :global(.btn.step) {
    justify-content: flex-start;
    width: 100%;
    height: 32px;
    padding: 0 5px 0 11px;
  }
  .strategy :global(.btn.step.rew) {
    padding: 0 11px 0 5px;
  }
  .strategy :global(.step .arr) {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: var(--chip);
    box-shadow: var(--sh-chip);
    transition: transform 0.24s var(--ease-out-quint);
  }
  .strategy :global(.step:not(.rew) .arr) {
    margin-left: auto;
  }
  .strategy :global(.step:hover .arr) {
    transform: translateX(2px);
  }
  .strategy :global(.step.rew:hover .arr) {
    transform: translateX(-2px);
  }
  @media (prefers-reduced-motion: reduce) {
    .strategy :global(*),
    .strategy :global(*::before),
    .strategy :global(*::after) {
      animation: none !important;
      transition: none !important;
    }
  }
</style>
