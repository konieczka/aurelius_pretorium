<script lang="ts">
  import { fmtSpan } from "./fleet";
  import type { ForumData } from "./forumGit";
  import { openReview } from "./forumView.svelte";

  let { data }: { data: ForumData } = $props();
</script>

{#if !data.branches.length}
  <p class="empty">No other branches ahead of {data.main ?? "main"}.</p>
{:else}
  <ul>
    {#each data.branches as b (b.name)}
      <li>
        <span class="main">
          <b>{b.name}</b>
          <span class="meta">{b.subject} · {fmtSpan(Math.max(0, Date.now() - b.time * 1000))} ago</span>
        </span>
        <button type="button" class="go" onclick={() => openReview(b.name)} aria-label="Review {b.name}">Review</button>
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
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 4px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  b {
    font-family: var(--font-mono, monospace);
    font-weight: 600;
  }
  .meta {
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .go {
    flex: none;
    padding: 4px 10px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .go:hover {
    background: var(--muted);
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
