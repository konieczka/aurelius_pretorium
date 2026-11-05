<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { untrack } from "svelte";
  import { ChevronsUpDown, X } from "@lucide/svelte";
  import { shells } from "./agents.svelte";
  import { forumProjects, type ForumTab } from "./forum";
  import { loadForum, type ForumData } from "./forumGit";
  import { closeForum, closeReview, forum } from "./forumView.svelte";
  import ForumBranches from "./ForumBranches.svelte";
  import ForumReviews from "./ForumReviews.svelte";
  import { pick } from "./QuickPick.svelte";
  import ReviewPage from "./ReviewPage.svelte";
  import { app, refreshRepoIfStale } from "./state.svelte";
  import { folderOf, ws } from "./workspaces.svelte";

  const folders = $derived([...new Set([app.workspace, ...ws.all.map((m) => folderOf(m.id))].filter(Boolean))]);
  const projects = $derived(forumProjects(folders, app.repos));
  // The one picked, while it's still around; else this workspace's
  const here = $derived(forumProjects([app.workspace], app.repos)[0]);
  const project = $derived(projects.find((p) => p.key === forum.repo) ?? here ?? projects[0]);
  const repo = $derived(project?.key ?? "");

  $effect(() => {
    for (const f of folders) refreshRepoIfStale(f, 2500);
  });

  // ---- what the lists show: read while the page is open and in sight, on the agents' poll, no more than `every` ----
  let data = $state<ForumData | null>(null);
  let error = $state("");
  let looking = false;
  let lookedAt = 0;
  let again = false;

  async function look() {
    const at = repo;
    if (!at) return;
    if (looking) return void (again = true); // no overlaps: once this one's done
    looking = true;
    lookedAt = Date.now();
    try {
      const d = await loadForum(at);
      if (at === repo) (data = d), (error = "");
    } catch (e) {
      if (at === repo) error = String(e);
    } finally {
      looking = false;
      if (again) (again = false), look();
    }
  }

  // Another project: nothing of the last one's stays on screen
  $effect(() => {
    void repo;
    untrack(() => {
      data = null;
      error = "";
      closeReview();
      look();
    });
  });
  $effect(() => {
    void shells.polled;
    untrack(() => {
      const every = document.hasFocus() ? 5000 : 15_000;
      if (document.visibilityState === "visible" && Date.now() - lookedAt >= every) look();
    });
  });
  $effect(() => {
    const off = listen("tasks-changed", () => look());
    return () => void off.then((f) => f?.());
  });

  const review = $derived(forum.review ? data?.reviews.find((r) => r.branch === forum.review) : undefined);
  const loose = $derived(forum.review ? data?.branches.find((b) => b.name === forum.review) : undefined);

  const counts = $derived<Record<ForumTab, number | null>>({ tasks: data ? data.tasks.filter((t) => t.state === "open").length : null, reviews: data?.reviews.length ?? null, branches: data?.branches.length ?? null });
  const tabs: { id: ForumTab; label: string }[] = [
    { id: "reviews", label: "Reviews" },
    { id: "tasks", label: "Tasks" },
    { id: "branches", label: "Branches" },
  ];

  async function pickProject() {
    const v = await pick("Show which project?", projects.map((p) => ({ label: p.name, detail: p.key, hint: p.key === project?.key ? "showing" : "", value: p.key })));
    if (v) forum.repo = v;
  }
</script>

<div class="forum slab" class:reviewing={!!forum.review}>
  <div class="page">
    <header>
      <button type="button" class="project" onclick={pickProject} disabled={projects.length < 2} title={project?.key} aria-label="Project: {project?.name ?? 'none'}">
        <h1>{project?.name ?? "Forum"}</h1>
        {#if projects.length > 1}<ChevronsUpDown size={14} strokeWidth={1.5} />{/if}
      </button>
      <button type="button" class="icon-btn" onclick={closeForum} title="Close (⌘W)" aria-label="Close the Forum"><X size={15} strokeWidth={1.5} /></button>
    </header>
    {#if !project}
      <p class="empty">Open a git repository to see its tasks and reviews here.</p>
    {:else if forum.review && data}
      <ReviewPage at={repo} main={data.main} branch={forum.review} tip={review?.tip ?? loose?.tip ?? ""} worktree={review?.worktree ?? null} dirty={review?.dirty ?? 0} />
    {:else}
      <div class="tabs" role="tablist">
        {#each tabs as t (t.id)}
          <button type="button" role="tab" aria-selected={forum.tab === t.id} class:on={forum.tab === t.id} onclick={() => (forum.tab = t.id)}>
            {t.label}{#if counts[t.id]}<span class="count">{counts[t.id]}</span>{/if}
          </button>
        {/each}
      </div>
      {#if error}
        <p class="empty">Couldn't read this repository: {error}</p>
      {:else if !data}
        <p class="empty">Loading…</p>
      {:else if forum.tab === "reviews"}
        <ForumReviews {data} />
      {:else if forum.tab === "branches"}
        <ForumBranches {data} />
      {:else}
        <p class="empty">No tasks yet.</p>
      {/if}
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
  /* A review fills the page: its file list and diff scroll on their own */
  .reviewing {
    display: flex;
    overflow: hidden;
    scrollbar-gutter: auto;
  }
  .reviewing .page {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    max-width: none;
    padding: 16px 20px 16px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 16px;
  }
  .reviewing header {
    margin-bottom: 8px;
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
  .count {
    margin-left: 6px;
    padding: 0 6px;
    border-radius: 9px;
    background: var(--muted);
    font-size: 11px;
    font-weight: 400;
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
