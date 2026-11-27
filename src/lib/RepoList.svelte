<script lang="ts">
  // Source Control for a folder with several repos: a header per repo, and the one Source Control is on (the focused
  // pane's, or one picked here) opened below its header. A folder with one repo shows just that repo, as before.
  import { ChevronRight, Ellipsis, GitBranch } from "@lucide/svelte";
  import GitPanel, { git } from "./GitPanel.svelte";
  import { pickScope } from "./gitActions";
  import { colorOf, repos, summary, type RepoSum } from "./repos.svelte";
  import { app, setScope } from "./state.svelte";

  // The checkout Source Control is on may be outside the folder (an agent's worktree next to it): it gets a header too.
  const sections = $derived.by(() => {
    const list = repos.list.map(summary);
    if (!git.root || list.some((r) => r.root === git.root)) return list;
    const outside: RepoSum = { ...repos.list[0], root: git.root, name: git.root.slice(git.root.lastIndexOf("/") + 1), color: colorOf(app.repos[git.root] ?? { root: git.root, branch: "", main: "" }), raw: "" };
    return [...list, summary(outside)];
  });
</script>

{#if sections.length < 2}
  <GitPanel />
{:else}
  {#each sections as r (r.root)}
    {@const on = r.root === git.root}
    <section class="repo" class:on style:--rc={r.color ? `var(--repo-${r.color})` : "var(--faint)"}>
      <div class="head">
        <button class="open" onclick={() => !on && setScope(r.root)} title="{r.root}{on ? '' : ' (click to show its changes)'}" aria-expanded={on}>
          <span class="chev" class:down={on}><ChevronRight size={12} strokeWidth={1.5} /></span>
          <span class="dot"></span>
          <span class="name">{r.name}</span>
          {#if r.head}<span class="br"><GitBranch size={10} strokeWidth={1.75} />{r.head}</span>{/if}
          {#if r.behind || r.ahead}<span class="ab">{r.behind ? `↓${r.behind}` : ""}{r.ahead ? `↑${r.ahead}` : ""}</span>{/if}
          {#if r.changes}<span class="count">{r.changes}</span>{/if}
        </button>
        {#if on}<button class="icon-btn" onclick={pickScope} title="Worktrees and branches of {r.name}" aria-label="Worktrees and branches of {r.name}"><Ellipsis size={14} strokeWidth={1.5} /></button>{/if}
      </div>
      {#if on}<div class="body"><GitPanel /></div>{/if}
    </section>
  {/each}
{/if}

<style>
  .repo + .repo {
    margin-top: 2px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 2px;
    border-radius: 9px;
  }
  .repo.on .head {
    background: color-mix(in oklch, var(--rc) 10%, transparent);
  }
  .open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 6px;
    border: 0;
    border-radius: 9px;
    background: none;
    color: var(--foreground);
    font: inherit;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }
  .repo:not(.on) .open:hover {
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
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .br {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    min-width: 0;
    max-width: 110px;
    overflow: hidden;
    padding: 0 5px;
    border-radius: 5px;
    background: color-mix(in oklch, var(--rc) 12%, transparent);
    color: var(--muted-foreground);
    font: 10.5px var(--font-mono);
    text-overflow: ellipsis;
  }
  .ab {
    color: var(--muted-foreground);
    font: 10.5px var(--font-mono);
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
    padding: 4px 0 8px 10px;
    border-left: 1.5px solid color-mix(in oklch, var(--rc) 45%, transparent);
    margin-left: 11px;
  }
</style>
