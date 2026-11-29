<script lang="ts">
  // GitHub's pull requests or issues for the project, as the last sync saw them, with a form for a new one. Agent runs
  // show on the PRs whose branch they work on: GitHub can't know that.
  import { CircleCheck, CircleDot, CircleSlash, GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft } from "@lucide/svelte";
  import { shells } from "./agents.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { agentOn, type Run } from "./forum";
  import { act, ago, checksOf, labelInk, reviewOf, whyReadOnly, writable, type GhIssue, type GhPull, type GhView } from "./gh";

  let { repo, view, kind, runs, branches, onopen }: { repo: string; view: GhView; kind: "pr" | "issue"; runs: Run[]; branches: string[]; onopen: (n: number) => void } = $props();

  let showing = $state<"open" | "closed">("open");
  let query = $state("");
  const d = $derived(view.data);
  const page = $derived(d ? (kind === "pr" ? (showing === "open" ? d.open : d.done) : showing === "open" ? d.openIssues : d.doneIssues) : null);
  const items = $derived.by((): (GhPull | GhIssue)[] => {
    const list: (GhPull | GhIssue)[] = page?.nodes ?? [];
    const q = query.trim().toLowerCase();
    return q ? list.filter((i) => i.title.toLowerCase().includes(q) || String(i.number) === q.replace("#", "") || i.labels.nodes.some((l) => l.name.toLowerCase().includes(q))) : list;
  });
  // The sync reads a page of each list: say so when there are more
  const cut = $derived(page && page.totalCount > page.nodes.length ? page.totalCount : 0);
  const openCount = $derived(d ? (kind === "pr" ? d.open.totalCount : d.openIssues.totalCount) : 0);
  const isPull = (i: GhPull | GhIssue): i is GhPull => "headRefName" in i;

  // ---- new issue / PR ----
  let creating = $state(false);
  let title = $state("");
  let body = $state("");
  let head = $state("");
  let base = $state("");
  let draft = $state(false);
  let busy = $state(false);
  let error = $state("");
  const candidates = $derived(branches.filter((b) => b !== d?.defaultBranchRef?.name && !d?.open.nodes.some((p) => p.headRefName === b)));
  function start() {
    creating = true;
    error = "";
    head ||= candidates[0] ?? "";
    base ||= d?.defaultBranchRef?.name ?? "main";
  }
  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!title.trim() || busy) return;
    busy = true;
    error = "";
    try {
      if (kind === "issue") await act.issueCreate(repo, title.trim(), body);
      else {
        // gh pr create needs the branch on GitHub: push it first (sets its upstream, as a terminal push -u would)
        const remote = view.remote?.name ?? "origin";
        await invoke<string>("git", { cwd: repo, args: ["push", "-u", remote, `${head}:${head}`] });
        await act.pullCreate(repo, head, base, title.trim(), body, draft);
      }
      creating = false;
      title = body = "";
      draft = false;
    } catch (x) {
      error = String(x);
    } finally {
      busy = false;
    }
  }
</script>

<div class="bar">
  <div class="seg" role="radiogroup" aria-label="Show">
    <button type="button" role="radio" aria-checked={showing === "open"} class:on={showing === "open"} onclick={() => (showing = "open")}>Open{#if openCount}<span class="n">{openCount}</span>{/if}</button>
    <button type="button" role="radio" aria-checked={showing === "closed"} class:on={showing === "closed"} onclick={() => (showing = "closed")}>Closed</button>
  </div>
  <input class="q" type="search" placeholder="Filter by title, #number or label" bind:value={query} aria-label="Filter" />
  {#if view.state !== "noauth" && view.state !== "nogh" && view.state !== "none"}
    <button type="button" class="new" onclick={start} disabled={creating || !writable(view) || (kind === "pr" && !candidates.length)} title={whyReadOnly(view) || (kind === "pr" && !candidates.length ? "No local branch without a pull request" : "")}>{kind === "pr" ? "New pull request" : "New issue"}</button>
  {/if}
</div>

{#if creating}
  <form class="create" onsubmit={create}>
    {#if kind === "pr"}
      <div class="row">
        <label>From <select bind:value={head}>{#each candidates as b (b)}<option value={b}>{b}</option>{/each}</select></label>
        <label>into <input bind:value={base} class="mono" /></label>
        <label class="check"><input type="checkbox" bind:checked={draft} /> Draft</label>
      </div>
    {/if}
    <!-- svelte-ignore a11y_autofocus -->
    <input bind:value={title} placeholder="Title" aria-label="Title" autofocus />
    <textarea bind:value={body} rows="5" placeholder="Description (Markdown)" aria-label="Description"></textarea>
    {#if error}<p class="err">{error}</p>{/if}
    <div class="row end">
      <button type="button" class="ghost" onclick={() => (creating = false)}>Cancel</button>
      <button type="submit" class="primary" disabled={!title.trim() || busy || !writable(view)} title={whyReadOnly(view)}>{busy ? (kind === "pr" ? "Pushing and creating…" : "Creating…") : kind === "pr" ? "Create pull request" : "Create issue"}</button>
    </div>
  </form>
{/if}

{#if !d}
  <p class="empty">{view.state === "live" || view.state === "limited" ? "Loading…" : "Nothing from GitHub yet."}</p>
{:else if !items.length}
  <p class="empty">{query ? "Nothing matches." : showing === "open" ? (kind === "pr" ? "No open pull requests." : "No open issues.") : "Nothing closed recently."}</p>
{:else}
  <ul>
    {#each items as i (i.number)}
      <li>
        <button type="button" onclick={() => onopen(i.number)}>
          <span class="glyph {i.state.toLowerCase()}">
            {#if isPull(i)}
              {#if i.state === "MERGED"}<GitMerge size={15} strokeWidth={1.5} />{:else if i.state === "CLOSED"}<GitPullRequestClosed size={15} strokeWidth={1.5} />{:else if i.isDraft}<GitPullRequestDraft size={15} strokeWidth={1.5} />{:else}<GitPullRequest size={15} strokeWidth={1.5} />{/if}
            {:else if i.state === "OPEN"}<CircleDot size={15} strokeWidth={1.5} />{:else if i.stateReason === "NOT_PLANNED"}<CircleSlash size={15} strokeWidth={1.5} />{:else}<CircleCheck size={15} strokeWidth={1.5} />{/if}
          </span>
          <span class="main">
            <b>{i.title}</b>
            <span class="meta">
              <span>#{i.number}</span>
              {#if isPull(i)}<span class="branch">{i.headRefName} → {i.baseRefName}</span>{/if}
              <span>{i.author?.login ?? "ghost"} · {ago(i.updatedAt)} ago</span>
              {#if i.comments.totalCount}<span>{i.comments.totalCount} comment{i.comments.totalCount === 1 ? "" : "s"}</span>{/if}
              {#each i.labels.nodes as l (l.name)}<span class="label" style="background:#{l.color};color:{labelInk(l.color)}">{l.name}</span>{/each}
            </span>
          </span>
          <span class="side">
            {#if isPull(i)}
              {@const a = agentOn(runs, i.headRefName, shells.all)}
              {@const c = checksOf(i)}
              {@const r = reviewOf(i)}
              {#if a}<span class="agent" title="An agent works on {i.headRefName}">{a.agent}{a.status ? ` · ${a.status.label}` : ""}</span>{/if}
              {#if i.state === "OPEN" && i.mergeable === "CONFLICTING"}<span class="bad">Conflicts</span>{/if}
              {#if r}<span class:bad={r === "Changes requested"} class:good={r === "Approved"}>{r}</span>{/if}
              {#if c}<span class="checks {c.state}">{c.label}</span>{/if}
              <span class="add">+{i.additions}</span><span class="del">-{i.deletions}</span>
            {/if}
          </span>
        </button>
      </li>
    {/each}
  </ul>
  {#if cut && !query}
    <p class="more">Showing the {page?.nodes.length} most recently updated of {cut}. <button type="button" class="link" onclick={() => invoke("open_url", { url: `${d?.url}/${kind === "pr" ? "pulls" : "issues"}?q=${encodeURIComponent(`is:${kind} is:${showing}`)}` }).catch(() => {})}>See all on GitHub</button></p>
  {/if}
{/if}

<style>
  .more {
    margin: 10px 2px 0;
    font-size: 12px;
    color: var(--muted-foreground);
  }
  .more .link {
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    padding: 12px 0;
  }
  .seg {
    display: flex;
    gap: 2px;
  }
  .seg button,
  .new,
  .ghost,
  .primary {
    height: 26px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--muted);
    color: var(--foreground);
    font-weight: 600;
  }
  .n {
    margin-left: 5px;
    font-weight: 400;
  }
  .q {
    flex: 1;
    min-width: 160px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font: inherit;
    font-size: 12px;
  }
  .new,
  .ghost {
    border-color: var(--input);
    background: var(--background);
    color: var(--foreground);
  }
  .primary {
    background: var(--primary);
    color: var(--primary-foreground);
    font-weight: 600;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .create {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 12px;
    padding: 12px;
    border-radius: 10px;
    background: var(--hover);
  }
  .create input:not([type="checkbox"]),
  .create textarea,
  .create select {
    padding: 6px 8px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font: inherit;
    font-size: 13px;
  }
  .create textarea {
    resize: vertical;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: center;
    font-size: 12px;
  }
  .row label {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .row.end {
    justify-content: flex-end;
  }
  .mono,
  .branch {
    font-family: var(--font-mono);
  }
  .err {
    margin: 0;
    color: var(--destructive);
    font-size: 12px;
    white-space: pre-wrap;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    border-bottom: 1px solid var(--border);
  }
  li button {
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
  }
  li button:hover {
    background: var(--muted);
  }
  .glyph {
    padding-top: 1px;
    color: var(--fi-green);
  }
  .glyph.merged {
    color: var(--fi-purple, oklch(0.6 0.17 300));
  }
  .glyph.closed {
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
    gap: 4px 10px;
    align-items: center;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .label {
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
  }
  .side {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: 8px;
    justify-content: flex-end;
    max-width: 45%;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .agent {
    color: var(--foreground);
  }
  .bad,
  .checks.failed {
    color: var(--diff-del-gutter);
    font-weight: 600;
  }
  .good,
  .checks.passed,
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
