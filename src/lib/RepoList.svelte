<script lang="ts">
  // Source Control: a list of the workspace's repos, each repo's worktrees (agents' ones too, wherever they are) and its
  // branches that have no worktree. Picking one points Source Control at it (the scope); its changes, its diff against
  // main and its history show below. With Follow focus on, the focused pane's checkout is picked for you.
  import { Bot, ChevronRight, GitBranch, Plus, Trash2 } from "@lucide/svelte";
  import GitPanel, { git } from "./GitPanel.svelte";
  import { addWorktree, removeDone } from "./gitActions";
  import { navRepos, summary, wtSummary, type RepoSum, type WtSum } from "./repos.svelte";
  import { app, setFollow, setScope } from "./state.svelte";
  import { diffs, shells } from "./agents.svelte";
  import { fmtSpan, statusOf } from "./fleet";
  import { tabLabel } from "./Pane.svelte";
  import { prompt } from "./QuickPick.svelte";
  import type { Tab } from "./layout";

  const LOOSE_SHOWN = 5;
  let closed = $state<Record<string, boolean>>({}); // repo root -> folded
  let open = $state<Record<string, boolean>>({}); // `${root}\0done` / `${root}\0loose` -> unfolded
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 30000);
    return () => clearInterval(t);
  });

  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const panesIn = (path: string) => app.board.items.filter((t): t is Extract<Tab, { kind: "term" }> => t.kind === "term" && app.repos[t.cwd]?.root === path);
  const isDone = (w: WtSum) => w.done && !w.changes && w.path !== git.root && !panesIn(w.path).length;
  const rows = (r: RepoSum) => r.worktrees.map((w) => wtSummary(r, w));

  function pick(path: string, ref = "") {
    setFollow(false);
    setScope(path, ref);
  }
  async function newWorktree(r: RepoSum) {
    const name = await prompt(`Branch for the new worktree of ${r.name} (existing or new)`);
    if (name) await addWorktree(name, r.root);
  }
</script>

{#snippet pill(t: Tab)}
  {@const sh = shells.all[t.id]}
  {#if sh?.agent}
    {@const st = statusOf(sh)}
    {#if st === "busy"}<span class="pill working"><i></i>{sh.agent} · {fmtSpan(now - (sh.since ?? now))}</span>
    {:else if st === "attention"}<span class="pill needs"><i></i>{sh.agent} · Needs you</span>
    {:else}<span class="pill"><i></i>{sh.agent} · Ready</span>{/if}
  {/if}
{/snippet}

{#snippet worktree(r: RepoSum, w: WtSum, main: boolean)}
  {@const panes = panesIn(w.path)}
  {@const agents = panes.filter((t) => shells.all[t.id]?.agent)}
  {@const d = main ? undefined : diffs[w.path]}
  <button class="wt" class:sel={w.path === git.root && !app.scopeRef} onclick={() => pick(w.path)} title={w.path}>
    <span class="ic">{#if agents.length}<Bot size={13} strokeWidth={1.5} />{:else}<GitBranch size={13} strokeWidth={1.5} />{/if}</span>
    <span class="nm">{w.branch}</span>
    {#if w.changes}<span class="count">{w.changes}</span>{/if}
    <span class="sub">
      {#each agents as t (t.id)}{@render pill(t)}{/each}
      {#if d?.files}<span class="diff"><span class="a">+{d.added}</span> <span class="r">−{d.removed}</span></span>{/if}
      {#if w.behind || w.ahead}<span class="ab">{w.behind ? `↓${w.behind}` : ""}{w.ahead ? `↑${w.ahead}` : ""}</span>
      {:else if !w.upstream && !main && w.branch !== "detached"}<span class="ab">not published</span>{/if}
      {#if !agents.length && panes.length}<span class="here">{tabLabel(panes[0])}{panes.length > 1 ? ` +${panes.length - 1}` : ""}</span>
      {:else if !agents.length && !d?.files && main}<span class="where">{base(w.path)}</span>{/if}
    </span>
  </button>
{/snippet}

<div class="list">
  {#each navRepos() as r (r.root)}
    {@const sum = summary(r)}
    {@const all = rows(r)}
    {@const live = all.filter((w, i) => i === 0 || !isDone(w))}
    {@const done = all.filter((w, i) => i > 0 && isDone(w))}
    {@const total = all.reduce((n, w) => n + w.changes, 0)}
    {@const looseOpen = open[`${r.root}\0loose`]}
    <section class="repo" style:--rc={r.color ? `var(--repo-${r.color})` : "var(--faint)"}>
      <button class="head" onclick={() => (closed[r.root] = !closed[r.root])} aria-expanded={!closed[r.root]} title={r.root}>
        <span class="chev" class:down={!closed[r.root]}><ChevronRight size={12} strokeWidth={1.5} /></span>
        <span class="dot"></span>
        <span class="name">{r.name}</span>
        <span class="ab">{all.length > 1 ? `${all.length} worktrees` : sum.head}</span>
        {#if total}<span class="count">{total}</span>{/if}
      </button>
      {#if !closed[r.root]}
        <div class="body">
          {#each live as w, i (w.path)}{@render worktree(r, w, i === 0)}{/each}
          {#if done.length}
            <div class="grp">
              <button class="gbtn" onclick={() => (open[`${r.root}\0done`] = !open[`${r.root}\0done`])}>
                <span class="chev" class:down={open[`${r.root}\0done`]}><ChevronRight size={11} strokeWidth={1.5} /></span>Done · {done.length}
              </button>
              <button class="icon-btn" onclick={() => removeDone(r.root, done)} title="Remove these worktrees and delete their merged branches" aria-label="Remove all done worktrees"><Trash2 size={12} strokeWidth={1.5} /></button>
            </div>
            {#if open[`${r.root}\0done`]}{#each done as w (w.path)}{@render worktree(r, w, false)}{/each}{/if}
          {/if}
          {#if r.loose.length}
            <div class="grp"><span class="glabel">Branches without a worktree</span></div>
            {#each looseOpen ? r.loose : r.loose.slice(0, LOOSE_SHOWN) as b (b.ref)}
              <button class="br" class:sel={app.scopeRef === b.name && git.root === r.root} onclick={() => pick(r.root, b.name)} title="{b.sha} · {b.subject}">
                <GitBranch size={12} strokeWidth={1.5} /><span class="nm">{b.name}</span><span class="age">{b.time ? fmtSpan(now - b.time * 1000) : ""}</span>
              </button>
            {/each}
            {#if r.loose.length > LOOSE_SHOWN}
              <button class="more" onclick={() => (open[`${r.root}\0loose`] = !looseOpen)}>{looseOpen ? "Fewer" : `${r.loose.length - LOOSE_SHOWN} more`}</button>
            {/if}
          {/if}
          <button class="more" onclick={() => newWorktree(r)}><Plus size={12} strokeWidth={1.5} />New worktree</button>
        </div>
      {/if}
    </section>
  {/each}
</div>
<div class="detail"><GitPanel /></div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 45vh;
    overflow-y: auto;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border);
  }
  .detail {
    padding-top: 8px;
  }
  button {
    border: 0;
    background: none;
    color: var(--foreground);
    font: inherit;
    cursor: pointer;
    text-align: left;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: 28px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
  }
  .head:hover,
  .wt:hover,
  .br:hover,
  .more:hover,
  .gbtn:hover {
    background: var(--hover);
  }
  .chev {
    display: grid;
    color: var(--faint);
    transition: transform var(--dur-quick) var(--ease-standard);
  }
  .chev.down {
    transform: rotate(90deg);
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--rc);
  }
  .name,
  .nm {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ab,
  .where,
  .age {
    color: var(--muted-foreground);
    font: 10.5px var(--font-mono);
    white-space: nowrap;
  }
  .count {
    margin-left: auto;
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: color-mix(in oklch, var(--rc) 22%, transparent);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-left: 11px;
    padding: 2px 0 4px 6px;
    border-left: 1.5px solid color-mix(in oklch, var(--rc) 45%, transparent);
  }
  .wt {
    display: grid;
    grid-template-columns: 16px minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 6px;
    row-gap: 2px;
    padding: 5px 6px;
    border-radius: 8px;
  }
  .wt.sel,
  .br.sel {
    background: var(--gold-soft);
  }
  .ic {
    display: grid;
    color: var(--muted-foreground);
  }
  .wt .nm,
  .br .nm {
    font: 12px var(--font-mono);
  }
  .wt .count {
    margin-left: 0;
  }
  .sub {
    grid-column: 2 / 4;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 11px;
  }
  .sub:empty {
    display: none;
  }
  .diff {
    font: 10.5px var(--font-mono);
    white-space: nowrap;
  }
  .diff .a {
    color: var(--fi-green);
  }
  .diff .r {
    color: var(--fi-red);
  }
  .here {
    overflow: hidden;
    padding: 0 6px;
    border-radius: 9px;
    background: var(--hover);
    color: var(--foreground);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    height: 18px;
    padding: 0 7px;
    border-radius: 9px;
    background: var(--hover);
    color: var(--muted-foreground);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
  }
  .pill i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  .pill.working {
    background: var(--gold-soft);
    color: var(--gold);
  }
  .pill.working i {
    animation: pulse 2.4s ease-in-out infinite;
  }
  .pill.needs {
    background: oklch(0.7 0.17 50 / 16%);
    color: oklch(0.7 0.17 50);
  }
  .grp {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-top: 4px;
    padding: 0 6px;
    color: var(--faint);
    font-size: 11px;
  }
  .gbtn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 4px;
    border-radius: 6px;
    color: var(--faint);
  }
  .glabel {
    padding: 2px 0;
  }
  .br {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 6px;
    border-radius: 7px;
    color: var(--muted-foreground);
  }
  .br .age {
    margin-left: auto;
    color: var(--faint);
  }
  .more {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    align-self: flex-start;
    padding: 3px 6px;
    border-radius: 7px;
    color: var(--faint);
    font-size: 12px;
  }
</style>
