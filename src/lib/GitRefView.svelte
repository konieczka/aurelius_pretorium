<script lang="ts">
  import { Bot, ChevronRight, FolderGit2, GitBranch } from "@lucide/svelte";
  import { app, scopeDir, setScope } from "./state.svelte";
  import { branchChanges } from "./gitBranch";
  import { openBranchFile } from "./GitPanel.svelte";
  import { addWorktree, checkout } from "./gitActions";
  import { git } from "./GitPanel.svelte";
  import { startAgent } from "./CreateButton.svelte";
  import type { BranchChanges } from "./gitOps";

  // A branch that has no worktree, looked at from its commits: nothing is checked out, so nothing here can change it.
  // Its files are in the Files view (same scope); this lists what it did since it split off main.
  let changes = $state<BranchChanges | null | undefined>(undefined); // undefined: still reading
  let open = $state(true);
  const ref = $derived(app.scopeRef);
  const name = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const dir = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf("/")));

  $effect(() => {
    const at = scopeDir();
    const r = ref;
    void app.gitVersion;
    changes = undefined;
    let dead = false;
    branchChanges(at, r).then((c) => !dead && (changes = c));
    return () => (dead = true);
  });
</script>

<div class="panel">
  <div class="banner">
    <div class="btitle selectable"><GitBranch size={14} strokeWidth={1.5} />{ref}</div>
    <div class="bsub">Not checked out in any worktree, so it's shown read-only, from its commits.</div>
    <div class="bactions">
      <button class="ghost" onclick={() => addWorktree(ref)} title="Check it out in a new worktree beside the main one"><FolderGit2 size={13} strokeWidth={1.5} />Create worktree</button>
      <button class="ghost" onclick={async () => { const at = await addWorktree(ref, git.root, false); if (at) startAgent(at); }} title="Check it out in a new worktree and start an agent there"><Bot size={13} strokeWidth={1.5} />Start agent here</button>
      <button class="ghost" onclick={async () => { const root = git.root; setScope(root); await checkout(ref); }} title="Switch the main checkout to it">Check out</button>
    </div>
  </div>
  {#if changes === undefined}
    <div class="clean">Loading…</div>
  {:else if !changes}
    <div class="clean">Nothing of its own: it has no commits that main doesn't</div>
  {:else}
    {@const b = changes}
    <div class="section">
      <button class="shead" onclick={() => (open = !open)} title="{b.commits} commit{b.commits === 1 ? '' : 's'} since it split off {b.base}">
        <span class="chev" class:open><ChevronRight size={12} strokeWidth={1.5} /></span>
        <span class="stitle">Branch changes · vs {b.base}</span>
        <span class="count">{b.files.length}</span>
      </button>
      {#if open}
        {#each b.files as f (f.path)}
          <button class="row" title={f.orig ? `${f.orig} → ${f.path}` : f.path} onclick={() => openBranchFile(b, f, scopeDir())}>
            <span class="name">{name(f.path)}</span>
            <span class="dir">{dir(f.path)}</span>
            <span class="letter {f.st}">{f.st}</span>
          </button>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 2px 0 12px;
  }
  .banner {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border: 1px solid var(--border-strong);
    border-left: 2px solid var(--gold);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .btitle {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .btitle :global(svg) {
    flex: none;
  }
  .bsub {
    color: var(--muted-foreground);
    font-size: 12px;
    line-height: 1.4;
  }
  .bactions {
    display: flex;
    gap: 6px;
  }
  .ghost {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border: 1px solid var(--input);
    border-radius: var(--radius-md);
    background: var(--background);
    font-size: 12.5px;
    cursor: pointer;
  }
  .ghost:hover {
    background: var(--accent);
  }
  .clean {
    padding: 10px 6px;
    color: var(--muted-foreground);
    font-size: 12.5px;
  }
  .section {
    margin-top: 4px;
  }
  .shead,
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: 26px;
    padding: 0 6px 0 2px;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--sidebar-foreground);
    font-size: 13px;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
  }
  .shead:hover,
  .row:hover {
    background: color-mix(in oklch, var(--sidebar-accent) 60%, transparent);
  }
  .shead {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted-foreground);
  }
  .stitle {
    flex: 1;
  }
  .count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9999px;
    background: var(--muted);
    font-size: 11px;
    text-align: center;
    letter-spacing: 0;
  }
  .chev {
    display: grid;
    place-items: center;
    width: 12px;
    transition: transform var(--dur-base) var(--ease-out-quint);
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .row {
    padding-left: 20px;
  }
  .name {
    flex: none;
    max-width: 60%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted-foreground);
    font-size: 11.5px;
  }
  .letter {
    width: 12px;
    flex: none;
    font-size: 11.5px;
    font-weight: 600;
    text-align: center;
    color: var(--muted-foreground);
  }
  .letter.M,
  .letter.R {
    color: var(--syn-number);
  }
  .letter.A {
    color: var(--diff-add-gutter);
  }
  .letter.D {
    color: var(--diff-del-gutter);
  }
</style>
