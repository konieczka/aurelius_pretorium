<script lang="ts">
  // One GitHub issue or pull request: its description, conversation, checks and files, and what you can do with it.
  // Read with gh when opened and again after each action; every action is a gh command (see gh.ts).
  import { ask } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowLeft, ExternalLink } from "@lucide/svelte";
  import { openReview } from "./forumView.svelte";
  import { act, ago, checkOutcome, detail, labelInk, runIdOf, whyReadOnly, writable, type GhDetail, type GhView, type MergeHow } from "./gh";
  import { blockLinks, renderMarkdown } from "./markdown";

  let { repo, kind, number, view, branches, mergeStrategy, onclose }: { repo: string; kind: "issue" | "pr"; number: number; view: GhView; branches: string[]; mergeStrategy: string; onclose: () => void } = $props();

  let d = $state<GhDetail | null>(null);
  let error = $state("");
  let busy = $state("");
  let note = $state("");
  let draft = $state("");
  let how = $state<MergeHow>("merge");
  let deleteBranch = $state(true);
  let auto = $state(false); // merge once the required checks pass
  // Busy with an action, or GitHub can't be written to now (offline, signed out)
  const locked = $derived(!!busy || !writable(view));
  const lockedWhy = $derived(whyReadOnly(view));
  $effect(() => {
    how = (["merge", "squash", "rebase"].includes(mergeStrategy) ? mergeStrategy : "merge") as MergeHow;
  });

  async function load() {
    try {
      d = await detail(repo, kind, number);
      error = "";
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void number;
    d = null;
    load();
  });
  // A sync that saw this item change reads it again
  let seen = "";
  $effect(() => {
    const list = view.data ? [...view.data.open.nodes, ...view.data.done.nodes, ...view.data.openIssues.nodes, ...view.data.doneIssues.nodes] : [];
    const stamp = list.find((i) => i.number === number)?.updatedAt ?? "";
    if (stamp && seen && stamp !== seen) load();
    seen = stamp;
  });

  async function run(label: string, f: () => Promise<unknown>, done?: string) {
    busy = label;
    note = "";
    try {
      await f();
      if (done) note = done;
      await load();
    } catch (e) {
      note = String(e);
    } finally {
      busy = "";
    }
  }
  const send = (f: () => Promise<unknown>, label: string) =>
    run(label, async () => {
      await f();
      draft = "";
    });

  const timeline = $derived(d ? [...d.comments.map((c) => ({ ...c, kind: "comment" })), ...(d.reviews ?? []).filter((r) => r.body || r.state !== "COMMENTED").map((r) => ({ ...r, kind: "review" }))].sort((a, b) => a.createdAt.localeCompare(b.createdAt)) : []);
  const checks = $derived(d?.statusCheckRollup ?? []);
  const failedRuns = $derived([...new Set(checks.filter((c) => checkOutcome(c) === "failed").map((c) => runIdOf(c.detailsUrl)).filter((x): x is string => !!x))]);
  const open = $derived(d?.state === "OPEN");
  const local = $derived(d?.headRefName && branches.includes(d.headRefName) ? d.headRefName : "");
  const reviewWord: Record<string, string> = { APPROVED: "approved", CHANGES_REQUESTED: "requested changes", COMMENTED: "reviewed", DISMISSED: "review dismissed" };

  async function merge() {
    if (!d) return;
    const ok = await ask(`${how === "squash" ? "Squash and merge" : how === "rebase" ? "Rebase and merge" : "Merge"} #${d.number} into ${d.baseRefName}${auto ? " once its checks pass" : ""}${deleteBranch ? `, then delete ${d.headRefName} on GitHub` : ""}?`, { title: "Merge pull request", kind: "warning" });
    if (ok) run("merge", () => act.merge(repo, d!.number, how, deleteBranch, auto), auto ? "It merges once its checks pass." : "Merged.");
  }
  async function close(notPlanned = false) {
    if (!d) return;
    const ok = await ask(`Close #${d.number}${kind === "issue" ? (notPlanned ? " as not planned" : " as completed") : ""}?`, { title: kind === "pr" ? "Close pull request" : "Close issue", kind: "warning" });
    if (ok) run("close", () => (draft.trim() ? act.comment(repo, kind, d!.number, draft).then(() => (draft = "")) : Promise.resolve()).then(() => act.close(repo, kind, d!.number, notPlanned)));
  }
  // ---- labels and assignees: edited as comma lists, sent as what was added and removed ----
  let editing = $state(false);
  let labelsText = $state("");
  let assigneesText = $state("");
  const words = (t: string) => [...new Set(t.split(",").map((w) => w.trim()).filter(Boolean))];
  function startEdit() {
    labelsText = (d?.labels ?? []).map((l) => l.name).join(", ");
    assigneesText = (d?.assignees ?? []).map((a) => a.login).join(", ");
    editing = true;
  }
  function saveEdit() {
    if (!d) return;
    const [wasL, wasA] = [(d.labels ?? []).map((l) => l.name), (d.assignees ?? []).map((a) => a.login)];
    const [nowL, nowA] = [words(labelsText), words(assigneesText)];
    const change = {
      addLabels: nowL.filter((l) => !wasL.includes(l)),
      removeLabels: wasL.filter((l) => !nowL.includes(l)),
      addAssignees: nowA.filter((a) => !wasA.includes(a)),
      removeAssignees: wasA.filter((a) => !nowA.includes(a)),
    };
    editing = false;
    if (Object.values(change).some((v) => v.length)) run("edit", () => act.edit(repo, kind, d!.number, change));
  }

  // ---- a comment on one line of a file, as a one-comment review ----
  let lineAt = $state<string | null>(null); // the file being commented on
  let lineNo = $state(1);
  let lineBody = $state("");
  function sendLine() {
    const [path, slug, commit] = [lineAt, view.remote?.slug, d?.headRefOid];
    if (!d || !path || !slug || !commit || !lineBody.trim()) return;
    run("line", async () => {
      await act.lineComment(repo, slug, d!.number, commit, path, lineNo, lineBody);
      lineAt = null;
      lineBody = "";
    }, `Commented on ${path}:${lineNo}.`);
  }

  async function develop() {
    if (!d) return;
    const name = `issue-${d.number}-${d.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 40)}`;
    const base = view.data?.defaultBranchRef?.name ?? "main";
    // Linked to the issue on GitHub, then fetched so the branch is here to work on
    run("develop", async () => {
      await act.develop(repo, d!.number, name, base);
      await invoke<string>("git", { cwd: repo, args: ["fetch", view.remote?.name ?? "origin", `${name}:${name}`] });
    }, `Created ${name}, linked to #${d.number}. Start an agent on it from Local › Branches.`);
  }
</script>

<div class="item">
  <div class="top">
    <button type="button" class="back" onclick={onclose}><ArrowLeft size={14} strokeWidth={1.5} />{kind === "pr" ? "Pull requests" : "Issues"}</button>
    {#if d}<button type="button" class="out" onclick={() => invoke("open_url", { url: d!.url }).catch(() => {})} title="Open on GitHub" aria-label="Open on GitHub"><ExternalLink size={13} strokeWidth={1.5} /></button>{/if}
  </div>
  {#if error}
    <p class="err">Couldn't read #{number}: {error}</p>
  {:else if !d}
    <p class="empty">Loading #{number}…</p>
  {:else}
    <h2>{d.title} <span class="num">#{d.number}</span></h2>
    <div class="meta">
      <span class="state {d.state.toLowerCase()}">{d.isDraft && open ? "Draft" : d.state[0] + d.state.slice(1).toLowerCase()}</span>
      {#if kind === "pr"}<span class="mono">{d.headRefName} → {d.baseRefName}</span>{/if}
      <span>{d.author?.login ?? "ghost"} opened {ago(d.createdAt)} ago</span>
      {#each d.labels ?? [] as l (l.name)}<span class="label" style="background:#{l.color};color:{labelInk(l.color)}">{l.name}</span>{/each}
      {#if d.assignees?.length}<span>assigned to {d.assignees.map((a) => a.login).join(", ")}</span>{/if}
      <button type="button" class="link" disabled={locked} title={lockedWhy} onclick={startEdit}>Labels and assignees</button>
      {#if local}<button type="button" class="link" onclick={() => openReview(local)}>Review the diff</button>{/if}
    </div>

    {#if editing}
      <form class="edit" onsubmit={(e) => (e.preventDefault(), saveEdit())}>
        <label>Labels <input bind:value={labelsText} placeholder="bug, ui" /></label>
        <label>Assignees <input bind:value={assigneesText} placeholder="@me, octocat" /></label>
        <button type="button" class="btn" onclick={() => (editing = false)}>Cancel</button>
        <button type="submit" class="btn primary" disabled={locked}>Save</button>
      </form>
    {/if}

    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="md" onclick={blockLinks}>{@html renderMarkdown(d.body || "_No description._")}</div>

    {#if kind === "pr" && checks.length}
      <h3>Checks</h3>
      <ul class="checks">
        {#each checks as c, i (i)}
          {@const o = checkOutcome(c)}
          <li><span class="dot {o}"></span>{c.workflowName ? `${c.workflowName} / ` : ""}{c.name ?? c.context}<span class="muted">{o}</span></li>
        {/each}
      </ul>
      {#if failedRuns.length}
        <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => run("rerun", () => Promise.all(failedRuns.map((id) => act.rerunFailed(repo, id))), "Rerunning the failed jobs.")}>Rerun failed jobs</button>
      {/if}
    {/if}

    {#if kind === "pr" && d.files?.length}
      <h3>{d.files.length} file{d.files.length === 1 ? "" : "s"} changed</h3>
      <ul class="files">
        {#each d.files as f (f.path)}
          <li>
            <span class="mono">{f.path}</span><span class="add">+{f.additions}</span><span class="del">-{f.deletions}</span>
            {#if open}<button type="button" class="link" disabled={locked} title={lockedWhy} onclick={() => ((lineAt = f.path), (lineNo = 1))}>Comment on a line</button>{/if}
          </li>
          {#if lineAt === f.path}
            <li class="line-form">
              <label>Line <input type="number" min="1" bind:value={lineNo} /></label>
              <textarea bind:value={lineBody} rows="2" placeholder="Comment on line {lineNo} of the new version" aria-label="Line comment"></textarea>
              <button type="button" class="btn" onclick={() => (lineAt = null)}>Cancel</button>
              <button type="button" class="btn primary" disabled={locked || !lineBody.trim()} onclick={sendLine}>{busy === "line" ? "Sending…" : "Comment"}</button>
            </li>
          {/if}
        {/each}
      </ul>
    {/if}

    <h3>Conversation</h3>
    {#if !timeline.length}<p class="muted small">No comments yet.</p>{/if}
    {#each timeline as c, i (i)}
      <div class="comment">
        <div class="who"><b>{c.author?.login ?? "ghost"}</b>{#if c.kind === "review"}<span class="rv {c.state?.toLowerCase()}">{reviewWord[c.state ?? ""] ?? "reviewed"}</span>{/if}<span class="muted">{ago(c.createdAt)} ago</span></div>
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        {#if c.body}<div class="md" onclick={blockLinks}>{@html renderMarkdown(c.body)}</div>{/if}
      </div>
    {/each}

    <div class="compose">
      <textarea bind:value={draft} rows="4" placeholder="Leave a comment (Markdown)" aria-label="Comment"></textarea>
      <div class="actions">
        {#if kind === "pr" && open}
          <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => send(() => act.review(repo, d!.number, "approve", draft), "approve")}>Approve</button>
          <button type="button" class="btn" title={lockedWhy} disabled={locked || !draft.trim()} onclick={() => send(() => act.review(repo, d!.number, "request-changes", draft), "changes")}>Request changes</button>
        {/if}
        <span class="grow"></span>
        {#if open}
          {#if kind === "issue"}
            <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={develop}>Create a branch</button>
            <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => close(true)}>Close as not planned</button>
          {/if}
          <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => close()}>{draft.trim() ? "Comment and close" : "Close"}</button>
        {:else if d.state !== "MERGED"}
          <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => run("reopen", () => act.reopen(repo, kind, d!.number))}>Reopen</button>
        {/if}
        <button type="button" class="btn primary" title={lockedWhy} disabled={locked || !draft.trim()} onclick={() => send(() => act.comment(repo, kind, d!.number, draft), "comment")}>{busy === "comment" ? "Sending…" : "Comment"}</button>
      </div>
    </div>

    {#if kind === "pr" && open}
      <div class="merge">
        {#if d.isDraft}
          <span>This pull request is a draft.</span>
          <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => run("ready", () => act.ready(repo, d!.number))}>Ready for review</button>
        {:else}
          <span class:bad={d.mergeable === "CONFLICTING"}>{d.mergeable === "CONFLICTING" ? "It conflicts with the base branch: resolve that first." : d.reviewDecision === "CHANGES_REQUESTED" ? "Changes were requested." : "Ready to merge when you are."}</span>
          <select bind:value={how} aria-label="How to merge">
            <option value="merge">Merge commit</option>
            <option value="squash">Squash</option>
            <option value="rebase">Rebase</option>
          </select>
          <label class="small"><input type="checkbox" bind:checked={deleteBranch} /> Delete the branch</label>
          <label class="small" title="gh pr merge --auto: GitHub merges it once the required checks pass"><input type="checkbox" bind:checked={auto} /> When checks pass</label>
          <button type="button" class="btn" title={lockedWhy} disabled={locked} onclick={() => run("draft", () => act.ready(repo, d!.number, true))}>Back to draft</button>
          <button type="button" class="btn primary" title={lockedWhy} disabled={locked || d.mergeable === "CONFLICTING"} onclick={merge}>{busy === "merge" ? "Merging…" : "Merge"}</button>
        {/if}
      </div>
    {/if}
    {#if note}<p class="note">{note}</p>{/if}
  {/if}
</div>

<style>
  .edit,
  .line-form {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
    margin: 8px 0;
  }
  .edit input {
    width: 180px;
  }
  .line-form input {
    width: 64px;
  }
  .line-form textarea {
    flex: 1 1 100%;
  }
  .item {
    padding-top: 12px;
    font-size: 13px;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .back,
  .link {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .link {
    color: var(--foreground);
    text-decoration: underline;
  }
  .out {
    padding: 2px;
    border: 0;
    background: none;
    color: var(--muted-foreground);
    cursor: pointer;
  }
  h2 {
    margin: 12px 0 6px;
    font-size: 18px;
    font-weight: 600;
    text-wrap: balance;
  }
  .num {
    color: var(--muted-foreground);
    font-weight: 400;
  }
  h3 {
    margin: 22px 0 8px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted-foreground);
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 12px;
    align-items: center;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .state {
    padding: 1px 8px;
    border-radius: 10px;
    background: var(--muted);
    color: var(--foreground);
    font-weight: 600;
  }
  .state.open {
    background: color-mix(in oklch, var(--fi-green) 22%, transparent);
  }
  .state.merged {
    background: color-mix(in oklch, oklch(0.6 0.17 300) 22%, transparent);
  }
  .label {
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
  }
  .mono {
    font-family: var(--font-mono);
  }
  .md {
    margin-top: 12px;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }
  .md :global(pre) {
    overflow-x: auto;
    padding: 8px;
    border-radius: 6px;
    background: var(--muted);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .checks li,
  .files li {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 4px 0;
    border-bottom: 1px solid var(--border);
  }
  .files li .mono {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .checks .muted {
    margin-left: auto;
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--fi-amber);
  }
  .dot.passed {
    background: var(--diff-add-gutter);
  }
  .dot.failed {
    background: var(--diff-del-gutter);
  }
  .dot.skipped {
    background: var(--muted-foreground);
  }
  .add {
    color: var(--diff-add-gutter);
  }
  .del,
  .bad {
    color: var(--diff-del-gutter);
  }
  .comment {
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
  }
  .who {
    display: flex;
    gap: 8px;
    align-items: baseline;
    font-size: 12px;
  }
  .rv.approved {
    color: var(--diff-add-gutter);
  }
  .rv.changes_requested {
    color: var(--diff-del-gutter);
  }
  .muted {
    color: var(--muted-foreground);
  }
  .small {
    font-size: 12px;
  }
  .compose {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 16px;
  }
  textarea {
    padding: 8px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font: inherit;
    resize: vertical;
  }
  .actions,
  .merge {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .merge {
    margin-top: 16px;
    padding: 12px;
    border-radius: 10px;
    background: var(--hover);
  }
  .merge > span {
    flex: 1;
    min-width: 200px;
  }
  .grow {
    flex: 1;
  }
  .btn,
  select {
    height: 28px;
    padding: 0 10px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn.primary {
    border-color: transparent;
    background: var(--primary);
    color: var(--primary-foreground);
    font-weight: 600;
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .note {
    margin: 10px 0 0;
    color: var(--muted-foreground);
    font-size: 12px;
    white-space: pre-wrap;
  }
  .err,
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    text-align: center;
  }
</style>
