<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowLeft, FolderGit2, GitBranch } from "@lucide/svelte";
  import Diff from "./Diff.svelte";
  import { fmtSpan } from "./fleet";
  import type { Commit } from "./forum";
  import { commitsOf } from "./forumGit";
  import { closeReview } from "./forumView.svelte";
  import { branchChanges } from "./gitBranch";
  import type { BranchChanges } from "./gitOps";
  import { parseStatus, type GitFile } from "./gitStatus";

  // A branch's work, like a pull request's page: what it changed since it split off main, and what's still uncommitted
  // in its worktree. Read when its tip or uncommitted files change (the Forum looks), not on a timer of its own.
  let { at, main, branch, tip, worktree, dirty }: { at: string; main: string | null; branch: string; tip: string; worktree: string | null; dirty: number } = $props();

  type Pick = { from: "branch"; path: string; orig?: string } | { from: "worktree"; file: GitFile };
  let changes = $state<BranchChanges | null | undefined>(undefined); // undefined: still reading
  let commits = $state<Commit[]>([]);
  let uncommitted = $state<GitFile[]>([]);
  let tab = $state<"files" | "commits">("files");
  let picked = $state<Pick | null>(null);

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

  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const dirOf = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf("/")));
  const isBranchPick = (path: string) => picked?.from === "branch" && picked.path === path;
  const isWorktreePick = (path: string) => picked?.from === "worktree" && picked.file.path === path;
  const letterOf = (f: GitFile) => (f.kind === "untracked" ? "U" : f.kind === "conflict" ? "C" : f.y !== "." ? f.y : f.x);
  const pickKey = $derived(picked ? `${picked.from}\0${picked.from === "branch" ? picked.path : picked.file.path}\0${changes?.tip ?? ""}` : "");
</script>

<div class="review">
  <div class="title">
    <button type="button" class="icon-btn" onclick={closeReview} title="Back to the list" aria-label="Back to the list"><ArrowLeft size={15} strokeWidth={1.5} /></button>
    <h2><GitBranch size={14} strokeWidth={1.5} />{branch}</h2>
    {#if main}<span class="muted">into {main}</span>{/if}
    {#if worktree}<span class="muted at" title={worktree}><FolderGit2 size={12} strokeWidth={1.5} />{base(worktree)}</span>{/if}
  </div>
  <div class="tabs" role="tablist">
    <button type="button" role="tab" aria-selected={tab === "files"} class:on={tab === "files"} onclick={() => (tab = "files")}>Files changed{#if changes || uncommitted.length}<span class="count">{(changes?.files.length ?? 0) + uncommitted.length}</span>{/if}</button>
    <button type="button" role="tab" aria-selected={tab === "commits"} class:on={tab === "commits"} onclick={() => (tab = "commits")}>Commits{#if commits.length}<span class="count">{commits.length}</span>{/if}</button>
  </div>
  {#if tab === "commits"}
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
      </nav>
      <div class="diff-host">
        {#key pickKey}
          {#if picked?.from === "branch" && changes}
            <Diff path="{at}/{picked.path}" staged={false} orig={picked.orig} ref={changes.tip} base={changes.mb} root={at} />
          {:else if picked?.from === "worktree" && worktree}
            <Diff path="{worktree}/{picked.file.path}" staged={picked.file.y === "." && picked.file.x !== "."} orig={picked.file.orig} />
          {:else}
            <p class="empty">Pick a file to see its changes.</p>
          {/if}
        {/key}
      </div>
    </div>
  {/if}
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
  h2 {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-family: var(--font-mono, monospace);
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
    background: var(--accent, var(--muted));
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
