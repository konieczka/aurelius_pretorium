<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ask } from "@tauri-apps/plugin-dialog";
  import type { EditorView } from "@codemirror/view";
  import { ArrowLeft, FolderGit2, GitBranch, GitCommitVertical, MessageSquarePlus, Send, SquareTerminal } from "@lucide/svelte";
  import Diff from "./Diff.svelte";
  import { commentExtension, setInline, type InlineComment } from "./diffComments";
  import { fmtSpan } from "./fleet";
  import { reanchor, unsentComments, type Comment, type Commit, type Run, type Task } from "./forum";
  import { fail, sendFeedback } from "./forumActions";
  import { commitsOf } from "./forumGit";
  import { closeReview, openRunDock } from "./forumView.svelte";
  import { branchChanges } from "./gitBranch";
  import type { BranchChanges } from "./gitOps";
  import { parseStatus, type GitFile } from "./gitStatus";
  import { prompt } from "./QuickPick.svelte";
  import MergeBox from "./MergeBox.svelte";
  import ReviewChecks from "./ReviewChecks.svelte";

  // A branch's work, like a pull request's page: what it changed since it split off main, what's still uncommitted in its
  // worktree, and what the reviewer said about it. Read when its tip or uncommitted files change (the Forum looks), not on a
  // timer of its own.
  let { at, main, mainTip, branch, tip, worktree, dirty, task, runs, onchange }: { at: string; main: string | null; mainTip: string; branch: string; tip: string; worktree: string | null; dirty: number; task: Task | null; runs: Run[]; onchange: () => void } = $props();

  type Picked = { from: "branch"; path: string; orig?: string } | { from: "worktree"; file: GitFile };
  let changes = $state<BranchChanges | null | undefined>(undefined); // undefined: still reading
  let commits = $state<Commit[]>([]);
  let uncommitted = $state<GitFile[]>([]);
  let comments = $state<Comment[]>([]);
  let tab = $state<"conversation" | "commits" | "files" | "checks">("files");
  let picked = $state<Picked | null>(null);
  let draft = $state<{ path: string; line: number; text: string } | null>(null); // `text`: the line's
  let draftBody = ""; // what's typed so far: not state, so typing doesn't go through the diff
  let view = $state<EditorView | undefined>(undefined);

  const live = $derived(runs.find((r) => r.branch === branch && !r.endedAt) ?? null);
  const open = $derived(comments.filter((c) => !c.resolvedAt));
  const unsent = $derived(unsentComments(comments));
  const pickedPath = $derived(picked ? (picked.from === "branch" ? picked.path : picked.file.path) : "");

  $effect(() => {
    const [a, b, m] = [at, branch, main];
    void tip;
    let dead = false;
    branchChanges(a, b).then((c) => {
      if (dead) return;
      changes = c;
      // First look: open on its first file, as a pull request's page would
      if (!picked && c?.files[0]) picked = { from: "branch", path: c.files[0].path, orig: c.files[0].orig };
    });
    if (m) commitsOf(a, m, b).then((c) => !dead && (commits = c)).catch(() => !dead && (commits = []));
    return () => (dead = true);
  });
  $effect(() => {
    const w = worktree;
    void dirty, tip;
    if (!w) return void (uncommitted = []);
    let dead = false;
    invoke<string>("git", { cwd: w, args: ["status", "--porcelain=v2", "-z", "--untracked-files=all"] })
      .then((o) => !dead && (uncommitted = parseStatus(o).files))
      .catch(() => !dead && (uncommitted = []));
    return () => (dead = true);
  });

  const loadComments = () => invoke<Comment[]>("comment_list", { repo: at, branch }).then((c) => (comments = c)).catch(fail);
  $effect(() => {
    void at, branch;
    loadComments();
    const off = listen("tasks-changed", () => loadComments());
    return () => void off.then((f) => f?.());
  });

  async function saveComment(path: string, line: number | null, lineText: string | null, body: string) {
    await invoke("comment_add", { comment: { repo: at, branch, path, line, lineText, tipSha: changes?.tip ?? tip, body } }).catch(fail);
    draft = null;
    await loadComments();
  }
  async function resolve(c: Comment) {
    await invoke("comment_resolve", { repo: at, id: c.id }).catch(fail);
    await loadComments();
  }
  async function remove(c: Comment) {
    await invoke("comment_delete", { repo: at, id: c.id }).catch(fail);
    await loadComments();
  }
  async function commentOnFile() {
    const path = pickedPath;
    const body = path && (await prompt(`Comment on ${path}`));
    if (body) await saveComment(path, null, null, body);
  }
  async function send() {
    await sendFeedback({ repo: at, main, branch, task, live, comments: unsent, onchange });
    await loadComments();
  }

  /** What the agent left uncommitted, committed by hand. An agent still at work could be mid-edit, so that takes a yes. */
  async function commitRemaining() {
    if (live && !(await ask("An agent is still running on this branch, and may be partway through a change. Commit what's there anyway?"))) return;
    const m = await prompt(`Commit message for ${uncommitted.length} uncommitted file${uncommitted.length === 1 ? "" : "s"}`);
    if (!m) return;
    await invoke("commit_remaining", { repo: at, branch, message: m }).catch(fail);
    picked = null; // what it showed moved from Uncommitted to Committed
    onchange();
  }

  // ---- comments in the diff on screen: dispatched, so the diff isn't rebuilt ----
  function startDraft(line: number, text: string) {
    draftBody = "";
    draft = { path: pickedPath, line, text };
  }
  const extensions = [commentExtension(startDraft)];

  $effect(() => {
    const v = view;
    if (!v) return;
    const doc = v.state.doc.toString().split("\n");
    const here: InlineComment[] = [];
    for (const c of open) {
      if (c.path !== pickedPath) continue;
      const line = reanchor(doc, c);
      if (line) here.push({ key: `c${c.id}`, kind: "saved", line, body: c.body, sent: !!c.sentAt, onResolve: () => resolve(c), onDelete: () => remove(c) });
    }
    const d = draft;
    if (d?.path === pickedPath) here.push({ key: "draft", kind: "draft", line: d.line, text: () => draftBody, onInput: (t) => (draftBody = t), onSave: () => void (draftBody.trim() && saveComment(d.path, d.line, d.text, draftBody)), onCancel: () => (draft = null) });
    v.dispatch({ effects: setInline.of(here) });
  });

  /** Where a comment stands now, for the Conversation list. */
  const placeOf = (c: Comment) => (c.line === null ? c.path : `${c.path}:${c.line}`);

  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const dirOf = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf("/")));
  const isBranchPick = (path: string) => picked?.from === "branch" && picked.path === path;
  const isWorktreePick = (path: string) => picked?.from === "worktree" && picked.file.path === path;
  const letterOf = (f: GitFile) => (f.kind === "untracked" ? "U" : f.kind === "conflict" ? "C" : f.y !== "." ? f.y : f.x);
  const pickKey = $derived(picked ? `${picked.from}\0${pickedPath}\0${changes?.tip ?? ""}` : "");
</script>

<div class="review">
  <div class="title">
    <button type="button" class="icon-btn" onclick={closeReview} title="Back to the list" aria-label="Back to the list"><ArrowLeft size={15} strokeWidth={1.5} /></button>
    <h2><GitBranch size={14} strokeWidth={1.5} />{branch}</h2>
    {#if main}<span class="muted">into {main}</span>{/if}
    {#if worktree}<span class="muted at" title={worktree}><FolderGit2 size={12} strokeWidth={1.5} />{base(worktree)}</span>{/if}
    <span class="spacer"></span>
    {#if live}<button type="button" class="btn" onclick={() => openRunDock(live, task?.title ?? branch)}><SquareTerminal size={13} strokeWidth={1.5} />Terminal</button>{/if}
    {#if uncommitted.length}
      <button type="button" class="btn" onclick={commitRemaining}><GitCommitVertical size={13} strokeWidth={1.5} />Commit remaining</button>
    {/if}
    {#if unsent.length}
      <button type="button" class="btn primary" onclick={send}><Send size={13} strokeWidth={1.5} />{live ? "Send to agent" : "Start agent with comments"} ({unsent.length})</button>
    {/if}
  </div>
  <div class="tabs" role="tablist">
    <button type="button" role="tab" aria-selected={tab === "conversation"} class:on={tab === "conversation"} onclick={() => (tab = "conversation")}>Conversation{#if open.length}<span class="count">{open.length}</span>{/if}</button>
    <button type="button" role="tab" aria-selected={tab === "commits"} class:on={tab === "commits"} onclick={() => (tab = "commits")}>Commits{#if commits.length}<span class="count">{commits.length}</span>{/if}</button>
    <button type="button" role="tab" aria-selected={tab === "files"} class:on={tab === "files"} onclick={() => (tab = "files")}>Files changed{#if changes || uncommitted.length}<span class="count">{(changes?.files.length ?? 0) + uncommitted.length}</span>{/if}</button>
    <button type="button" role="tab" aria-selected={tab === "checks"} class:on={tab === "checks"} onclick={() => (tab = "checks")}>Checks</button>
  </div>
  {#if tab === "conversation"}
    <div class="conversation">
      {#if task}
        <section class="description">
          <b>L-{task.num} {task.title}</b>
          {#if task.body.trim()}<p>{task.body}</p>{/if}
        </section>
      {/if}
      {#if !open.length}
        <p class="empty">No comments. Add one from a line of a file, in Files changed.</p>
      {:else}
        <ul class="comments">
          {#each open as c (c.id)}
            <li>
              <span class="muted"><code>{placeOf(c)}</code> · {c.sentAt ? "sent to agent" : "not sent yet"}</span>
              <p>{c.body}</p>
              <span class="row-acts">
                <button type="button" class="btn" onclick={() => resolve(c)}>Resolve</button>
                <button type="button" class="btn" onclick={() => remove(c)}>Delete</button>
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {:else if tab === "checks"}
    <ReviewChecks {at} {branch} {tip} dirty={uncommitted.length} hasWorktree={!!worktree} {onchange} />
  {:else if tab === "commits"}
    {#if !commits.length}
      <p class="empty">No commits of its own yet.</p>
    {:else}
      <ul class="commits">
        {#each commits as c (c.sha)}
          <li><b>{c.subject}</b><span class="muted"><code>{c.sha}</code> {c.author} · {fmtSpan(Math.max(0, Date.now() - c.time * 1000))} ago</span></li>
        {/each}
      </ul>
    {/if}
  {:else if changes === undefined}
    <p class="empty">Loading…</p>
  {:else if !changes && !uncommitted.length}
    <p class="empty">Nothing of its own: no commits main doesn't have, and nothing uncommitted.</p>
  {:else}
    <div class="files">
      <nav aria-label="Changed files">
        {#if uncommitted.length}
          <div class="head">Uncommitted</div>
          {#each uncommitted as f (f.path)}
            <button type="button" class="file" class:on={isWorktreePick(f.path)} title={f.path} onclick={() => (picked = { from: "worktree", file: f })}>
              <span class="name">{base(f.path)}</span><span class="dir">{dirOf(f.path)}</span><span class="letter {letterOf(f)}">{letterOf(f)}</span>
            </button>
          {/each}
        {/if}
        {#if changes}
          <div class="head">Committed</div>
          {#each changes.files as f (f.path)}
            <button type="button" class="file" class:on={isBranchPick(f.path)} title={f.orig ? `${f.orig} → ${f.path}` : f.path} onclick={() => (picked = { from: "branch", path: f.path, orig: f.orig })}>
              <span class="name">{base(f.path)}</span><span class="dir">{dirOf(f.path)}</span><span class="letter {f.st}">{f.st}</span>
            </button>
          {/each}
        {/if}
        {#if pickedPath}
          <button type="button" class="btn file-comment" onclick={commentOnFile}><MessageSquarePlus size={13} strokeWidth={1.5} />Comment on this file</button>
        {/if}
      </nav>
      <div class="diff-host">
        {#key pickKey}
          {#if picked?.from === "branch" && changes}
            <Diff path="{at}/{picked.path}" staged={false} orig={picked.orig} ref={changes.tip} base={changes.mb} root={at} {extensions} onView={(v) => (view = v)} />
          {:else if picked?.from === "worktree" && worktree}
            <Diff path="{worktree}/{picked.file.path}" staged={picked.file.y === "." && picked.file.x !== "."} orig={picked.file.orig} {extensions} onView={(v) => (view = v)} />
          {:else}
            <p class="empty">Pick a file to see its changes.</p>
          {/if}
        {/key}
      </div>
    </div>
  {/if}
  {#if main && branch !== main}<MergeBox {at} {main} {mainTip} {branch} {tip} uncommitted={uncommitted.length} hasWork={changes !== null} {live} {task} {runs} {onchange} />{/if}
</div>

<style>
  .review {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 6px;
  }
  .spacer {
    flex: 1;
  }
  h2 {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-family: var(--font-mono);
    font-size: 14px;
    font-weight: 600;
  }
  .muted {
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .at {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .btn {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn:hover {
    background: var(--muted);
  }
  .btn.primary {
    border-color: var(--primary);
    background: var(--primary);
    color: var(--primary-foreground);
  }
  .tabs {
    display: flex;
    flex: none;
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
  .conversation {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .description {
    margin-top: 12px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 13px;
  }
  .description p {
    margin: 6px 0 0;
    white-space: pre-wrap;
  }
  .comments {
    margin: 12px 0 0;
    padding: 0;
    list-style: none;
  }
  .comments li {
    padding: 10px 4px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }
  .comments p {
    margin: 6px 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .row-acts {
    display: flex;
    gap: 6px;
  }
  .files {
    display: flex;
    flex: 1;
    min-height: 0;
    margin-top: 8px;
    gap: 8px;
  }
  nav {
    flex: none;
    width: 260px;
    overflow: auto;
  }
  .head {
    padding: 8px 6px 4px;
    color: var(--muted-foreground);
    font-size: 11px;
    font-weight: 600;
  }
  .file {
    display: flex;
    align-items: baseline;
    gap: 6px;
    width: 100%;
    padding: 3px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }
  .file:hover {
    background: var(--muted);
  }
  .file.on {
    background: var(--accent);
  }
  .file-comment {
    margin: 10px 6px 0;
  }
  .name {
    flex: none;
    max-width: 70%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 11.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .letter {
    flex: none;
    font-size: 11.5px;
    color: var(--muted-foreground);
  }
  .letter.M,
  .letter.R {
    color: var(--syn-number);
  }
  .letter.A,
  .letter.U {
    color: var(--diff-add-gutter);
  }
  .letter.D,
  .letter.C {
    color: var(--diff-del-gutter);
  }
  .diff-host {
    position: relative; /* Diff fills its parent */
    flex: 1;
    min-width: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .commits {
    margin: 8px 0 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }
  .commits li {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 4px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }
  .commits b {
    font-weight: 600;
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
