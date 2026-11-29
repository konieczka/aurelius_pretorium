<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { emit, listen } from "@tauri-apps/api/event";
  import { untrack } from "svelte";
  import { ChevronsUpDown, X } from "@lucide/svelte";
  import { shells } from "./agents.svelte";
  import { fleetRows, type Row } from "./fleet";
  import { forumProjects, type ForumTab } from "./forum";
  import { ghForum, syncLine, type GhView } from "./gh";
  import GhBranches from "./GhBranches.svelte";
  import GhItem from "./GhItem.svelte";
  import GhList from "./GhList.svelte";
  import { loadForum, type ForumData } from "./forumGit";
  import { closeForum, closeItem, closeReview, forum, openItem } from "./forumView.svelte";
  import ForumBranches from "./ForumBranches.svelte";
  import ForumReviews from "./ForumReviews.svelte";
  import ForumTasks from "./ForumTasks.svelte";
  import { pick } from "./QuickPick.svelte";
  import ReviewPage from "./ReviewPage.svelte";
  import { app, refreshRepoIfStale, runInTerminal } from "./state.svelte";
  import { disposeTerm } from "./Terminal.svelte";
  import WarDock from "./WarDock.svelte";
  import { war } from "./warView.svelte";
  import { folderOf, tabsIn, ws } from "./workspaces.svelte";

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

  // GitHub's side: the backend decides whether it's due (10 s in sight, 60 s behind), so asking on every look is cheap
  let gh = $state<GhView | null>(null);
  let ghLooking = false;
  async function lookGitHub(force = false) {
    const at = repo;
    if (!at || ghLooking) return;
    ghLooking = true;
    try {
      const v = await ghForum(at, force);
      if (at === repo) gh = v;
    } catch (e) {
      // Never reached GitHub at all (no gh_forum, say): only Local, as with no remote
      if (at === repo) gh = { state: gh?.remote ? "stale" : "none", message: String(e), remote: gh?.remote ?? null, data: gh?.data ?? null, fetchedAt: gh?.fetchedAt ?? 0, limitedUntil: 0 };
    } finally {
      ghLooking = false;
    }
  }

  async function look() {
    const at = repo;
    if (!at) return;
    lookGitHub();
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
      gh = null;
      closeReview();
      closeItem();
      look();
    });
  });
  // What the CLI or an agent wrote to .pretorium: every window's pages hear it as a change, as for the app's own writes
  let stamp: { repo: string; at: number } | null = null;
  async function lookFiles() {
    const at = repo;
    const t = await invoke<number>("forum_stamp", { repo: at }).catch(() => null);
    if (t === null || at !== repo) return;
    if (stamp?.repo === at && t !== stamp.at) emit("tasks-changed");
    stamp = { repo: at, at: t };
  }
  $effect(() => {
    void shells.polled;
    untrack(() => {
      if (document.visibilityState !== "visible") return;
      lookFiles();
      const every = document.hasFocus() ? 5000 : 15_000;
      if (Date.now() - lookedAt >= every) look();
    });
  });
  $effect(() => {
    const off = listen("tasks-changed", () => look());
    return () => void off.then((f) => f?.());
  });

  // The side terminal, for a run. Until its agent shows up it isn't in Fleet's list, and the dock needs a row to open the
  // terminal that starts it.
  const dockRow = $derived.by((): Row | undefined => {
    if (!war.dock) return undefined;
    const row = fleetRows(ws.all.map((m) => ({ id: m.id, tabs: tabsIn(m.id) })), shells.all).find((r) => r.id === war.dock);
    if (row) return row;
    const d = forum.docked;
    return d?.run.shellId === war.dock ? { id: war.dock, ws: null, tab: null, agent: d.run.agent, status: "asleep", asking: null, label: d.label, doing: null, about: null, cwd: d.run.worktree, since: null } : undefined;
  });
  // A shell sends to one window: letting go of its terminal here means whichever window opens it next gets it all replayed.
  $effect(() => {
    const id = war.dock;
    return () => {
      if (id) disposeTerm(id, false);
    };
  });

  const review = $derived(forum.review ? data?.reviews.find((r) => r.branch === forum.review) : undefined);
  const loose = $derived(forum.review ? data?.branches.find((b) => b.name === forum.review) : undefined);

  // GitHub unless the project has no GitHub remote (or you picked Local)
  const hasGitHub = $derived(!!gh && gh.state !== "none");
  const source = $derived(hasGitHub ? forum.source : "local");
  const sync = $derived(syncLine(gh));
  const localBranches = $derived(data ? [...new Set([...data.reviews.map((r) => r.branch), ...data.branches.map((b) => b.name)])] : []);
  const worktrees = $derived(Object.fromEntries((data?.reviews ?? []).filter((r) => r.worktree).map((r) => [r.branch, r.worktree!])));
  const counts = $derived<Record<ForumTab, number | null>>(
    source === "github"
      ? { pulls: gh?.data?.open.nodes.length ?? null, issues: gh?.data?.openIssues.nodes.length ?? null, branches: null }
      : { issues: data ? data.tasks.filter((t) => t.state === "open").length : null, pulls: data?.reviews.length ?? null, branches: data?.branches.length ?? null },
  );
  const tabs: { id: ForumTab; label: string }[] = [
    { id: "pulls", label: "Pull requests" },
    { id: "issues", label: "Issues" },
    { id: "branches", label: "Branches" },
  ];
  const pickTab = (t: ForumTab) => ((forum.tab = t), closeItem());
  const pickSource = (s: "github" | "local") => ((forum.source = s), closeItem());

  // gh asks its questions in a terminal: one opens on the board with the login running
  function signIn() {
    const host = gh?.remote?.host ?? "github.com";
    closeForum();
    runInTerminal(repo, `gh auth login -h ${host}`);
  }

  async function pickProject() {
    const v = await pick("Show which project?", projects.map((p) => ({ label: p.name, detail: p.key, hint: p.key === project?.key ? "showing" : "", value: p.key })));
    if (v) forum.repo = v;
  }
</script>

<div class="forum-shell">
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
      <ReviewPage at={repo} main={data.main} mainTip={data.mainTip} branch={forum.review} tip={review?.tip ?? loose?.tip ?? ""} worktree={review?.worktree ?? null} dirty={review?.dirty ?? 0} task={review?.task ?? data.tasks.find((t) => t.branch === forum.review) ?? null} runs={data.runs} onchange={look} />
    {:else}
      <div class="tabbar">
        <div class="tabs" role="tablist">
          {#each tabs as t (t.id)}
            <button type="button" role="tab" aria-selected={forum.tab === t.id} class:on={forum.tab === t.id} onclick={() => pickTab(t.id)}>
              {t.label}{#if counts[t.id]}<span class="count">{counts[t.id]}</span>{/if}
            </button>
          {/each}
        </div>
        {#if hasGitHub}
          <div class="source" role="radiogroup" aria-label="Show">
            <button type="button" role="radio" aria-checked={source === "github"} class="gh" class:on={source === "github"} onclick={() => pickSource("github")}>GitHub</button>
            <button type="button" role="radio" aria-checked={source === "local"} class="loc" class:on={source === "local"} onclick={() => pickSource("local")}>Local</button>
          </div>
        {/if}
      </div>
      {#if source === "github" && gh}
        {#if gh.state === "noauth"}
          <button type="button" class="sync {sync.tone}" onclick={signIn} title="Open a terminal with gh auth login"><span class="dot"></span>{sync.text}</button>
        {:else}
          <button type="button" class="sync {sync.tone}" onclick={() => lookGitHub(true)} title="Check GitHub now"><span class="dot"></span>{sync.text}</button>
        {/if}
      {/if}
      {#if error}
        <p class="empty">Couldn't read this repository: {error}</p>
      {:else if !data}
        <p class="empty">Loading…</p>
      {:else if source === "github" && gh}
        {#if forum.item}
          <GhItem {repo} kind={forum.tab === "issues" ? "issue" : "pr"} number={forum.item} view={gh} branches={localBranches} mergeStrategy={data.mergeStrategy} onclose={closeItem} />
        {:else if forum.tab === "pulls"}
          <GhList {repo} view={gh} kind="pr" runs={data.runs} branches={localBranches} onopen={openItem} />
        {:else if forum.tab === "issues"}
          <GhList {repo} view={gh} kind="issue" runs={data.runs} branches={localBranches} onopen={openItem} />
        {:else}
          <GhBranches {repo} view={gh} runs={data.runs} {worktrees} onopen={(n) => ((forum.tab = "pulls"), openItem(n))} />
        {/if}
      {:else if forum.tab === "pulls"}
        <ForumReviews {data} />
      {:else if forum.tab === "branches"}
        <ForumBranches {data} />
      {:else}
        <ForumTasks {data} onchange={look} />
      {/if}
    {/if}
  </div>
</div>
{#if war.dock}<WarDock row={dockRow} />{/if}
</div>

<style>
  /* Plane 2: a slab, like the panes it stands in for */
  .forum-shell {
    grid-column: 3;
    grid-row: 2;
    display: flex;
    gap: var(--gap);
    min-width: 0;
    min-height: 0;
  }
  .forum {
    flex: 1;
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
  .tabbar {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
    border-bottom: 1px solid var(--border);
  }
  .tabs {
    display: flex;
    gap: 16px;
  }
  .source {
    display: flex;
    margin-bottom: 5px;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .source button {
    padding: 3px 10px;
    border: 0;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .source button.on {
    background: var(--muted);
    color: var(--foreground);
    font-weight: 600;
  }
  .sync {
    display: flex;
    gap: 6px;
    align-items: center;
    margin-top: 8px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 11.5px;
    cursor: pointer;
  }
  .sync .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--diff-add-gutter);
  }
  .sync.warn .dot {
    background: var(--fi-amber);
  }
  .sync.bad .dot {
    background: var(--diff-del-gutter);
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
