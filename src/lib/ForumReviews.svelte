<script lang="ts">
  import { FolderGit2, GitPullRequest } from "@lucide/svelte";
  import { fmtSpan } from "./fleet";
  import type { ForumData } from "./forumGit";
  import { openReview } from "./forumView.svelte";

  let { data }: { data: ForumData } = $props();
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const plural = (n: number, s: string) => `${n} ${s}${n === 1 ? "" : "s"}`;
</script>

{#if !data.reviews.length}
  <p class="empty">No work to review yet. A branch shows here once it has a worktree or a task, and commits or changes of its own.</p>
{:else}
  <ul>
    {#each data.reviews as r (r.branch)}
      {@const size = data.sizes[r.branch]}
      <li data-branch={r.branch}>
        <button type="button" onclick={() => openReview(r.branch)}>
          <span class="glyph"><GitPullRequest size={15} strokeWidth={1.5} /></span>
          <span class="main">
            <b>{r.task?.title ?? r.subject}</b>
            <span class="meta">
              <span class="branch">{r.branch}</span>
              {#if r.worktree}<span class="at" title={r.worktree}><FolderGit2 size={12} strokeWidth={1.5} />{base(r.worktree)}</span>{/if}
              <span>{fmtSpan(Math.max(0, Date.now() - r.time * 1000))} ago</span>
            </span>
          </span>
          <span class="side">
            {#if r.dirty}<span class="dirty">{plural(r.dirty, "uncommitted file")}</span>{/if}
            {#if size}<span class="add">+{size.added}</span><span class="del">-{size.removed}</span>{/if}
          </span>
        </button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    border-bottom: 1px solid var(--border);
  }
  button {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    width: 100%;
    padding: 10px 4px;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
    transition: background-color var(--dur-quick) var(--ease-standard);
  }
  button:hover {
    background: var(--muted);
  }
  .glyph {
    padding-top: 1px;
    color: var(--muted-foreground);
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  b {
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .branch {
    font-family: var(--font-mono, monospace);
  }
  .at {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .side {
    display: flex;
    flex: none;
    gap: 8px;
    font-size: 12px;
  }
  .dirty {
    color: var(--muted-foreground);
  }
  .add {
    color: var(--diff-add-gutter);
  }
  .del {
    color: var(--diff-del-gutter);
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
