<script lang="ts">
  import { ChevronsUpDown, X } from "@lucide/svelte";
  import { forumProjects, type ForumTab } from "./forum";
  import { closeForum, forum } from "./forumView.svelte";
  import { pick } from "./QuickPick.svelte";
  import { app, refreshRepoIfStale } from "./state.svelte";
  import { folderOf, ws } from "./workspaces.svelte";

  const tabs: { id: ForumTab; label: string; empty: string }[] = [
    { id: "tasks", label: "Tasks", empty: "No tasks yet." },
    { id: "reviews", label: "Reviews", empty: "No work to review yet." },
    { id: "branches", label: "Branches", empty: "No other branches ahead of main." },
  ];

  const folders = $derived([...new Set([app.workspace, ...ws.all.map((m) => folderOf(m.id))].filter(Boolean))]);
  const projects = $derived(forumProjects(folders, app.repos));
  // The one picked, while it's still around; else this workspace's
  const here = $derived(forumProjects([app.workspace], app.repos)[0]);
  const project = $derived(projects.find((p) => p.key === forum.repo) ?? here ?? projects[0]);

  $effect(() => {
    for (const f of folders) refreshRepoIfStale(f, 2500);
  });

  async function pickProject() {
    const v = await pick("Show which project?", projects.map((p) => ({ label: p.name, detail: p.key, hint: p.key === project?.key ? "showing" : "", value: p.key })));
    if (v) forum.repo = v;
  }
</script>

<div class="forum slab">
  <div class="page">
    <header>
      <button type="button" class="project" onclick={pickProject} disabled={projects.length < 2} title={project?.key}>
        <h1>{project?.name ?? "Forum"}</h1>
        {#if projects.length > 1}<ChevronsUpDown size={14} strokeWidth={1.5} />{/if}
      </button>
      <button type="button" class="icon-btn" onclick={closeForum} title="Close (⌘W)" aria-label="Close the Forum"><X size={15} strokeWidth={1.5} /></button>
    </header>
    {#if project}
      <div class="tabs" role="tablist">
        {#each tabs as t (t.id)}
          <button type="button" role="tab" aria-selected={forum.tab === t.id} class:on={forum.tab === t.id} onclick={() => (forum.tab = t.id)}>{t.label}</button>
        {/each}
      </div>
      <p class="empty">{tabs.find((t) => t.id === forum.tab)?.empty}</p>
    {:else}
      <p class="empty">Open a git repository to see its tasks and reviews here.</p>
    {/if}
  </div>
</div>

<style>
  /* Plane 2: a slab, like the panes it stands in for */
  .forum {
    grid-column: 2;
    grid-row: 2;
    min-width: 0;
    overflow: auto;
    scrollbar-gutter: stable both-edges;
  }
  .page {
    box-sizing: border-box;
    max-width: var(--page-width);
    margin: 0 auto;
    padding: 28px 32px 48px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 16px;
  }
  .project {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .project:disabled {
    cursor: default;
  }
  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }
  .tabs {
    display: flex;
    gap: 16px;
    border-bottom: 1px solid var(--border);
  }
  .tabs button {
    margin-bottom: -1px;
    padding: 8px 2px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .tabs button.on {
    border-bottom-color: var(--border-strong);
    color: var(--foreground);
    font-weight: 600;
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
