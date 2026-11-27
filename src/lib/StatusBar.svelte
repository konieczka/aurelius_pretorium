<script lang="ts">
  import { ArrowDown, ArrowUp, CloudUpload, FileText, FolderGit2, GitBranch, Globe, LoaderCircle, RefreshCw, SquareTerminal } from "@lucide/svelte";
  import { popupMenu } from "./contextMenu";
  import { branchName, git, noHead, publish, sync } from "./GitPanel.svelte";
  import { currentMenu, switchBranch, switchWorktree } from "./gitActions";
  import { app, closeTab, onScreen, restoreTab } from "./state.svelte";
  import { activity, agentProvider } from "./agents.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { colorOf } from "./repos.svelte";
  import { tabLabel } from "./Pane.svelte";
  import type { Tab } from "./layout";

  async function minMenu(e: MouseEvent, t: Tab) {
    e.preventDefault();
    await popupMenu([
      { text: "Restore", action: () => restoreTab(t.id) },
      { text: "Close", action: () => closeTab(t.id) },
    ]);
  }

  const s = $derived(git.status);
  const parked = $derived.by(() => {
    const shown = new Set(onScreen().map((t) => t.id));
    return app.board.items.filter((t) => !shown.has(t.id));
  });
  const folder = $derived(git.root.slice(git.root.lastIndexOf("/") + 1));
  // The focused pane's repo (Source Control follows the focus), in its color
  const color = $derived(colorOf(app.repos[git.root] ?? { root: git.root, branch: "", main: "" }));
</script>

<footer>
  {#if app.scopeRef}
    <button onclick={switchWorktree} title="Looking at {app.scopeRef}, a branch with no worktree (click to look at another)">
      <GitBranch size={13} strokeWidth={1.5} />{app.scopeRef}<span class="op">read-only</span>
    </button>
  {:else if git.root && s}
    <button onclick={switchWorktree} title="The focused pane's repo: {git.root} (click for its other worktrees, or create one)">
      {#if color}<span class="repo-dot" style:background="var(--repo-{color})"></span>{:else}<FolderGit2 size={13} strokeWidth={1.5} />{/if}{folder}
    </button>
    <button class="glass" onclick={switchBranch} oncontextmenu={(e) => (e.preventDefault(), currentMenu())} title="Branch{s.upstream ? ` (tracking ${s.upstream})` : ''} (click to switch or create, right-click for merge, rebase, stash…)">
      <GitBranch size={13} strokeWidth={1.5} />{branchName()}{#if s.files.length}*{/if}{#if git.op}<span class="op">{git.op} in progress</span>{/if}
    </button>
    {#if git.busy}
      <span class="item"><LoaderCircle class="spin" size={13} strokeWidth={1.5} />{git.busy}</span>
    {:else if git.op}
      <!-- no sync while a merge/rebase is stopped -->
    {:else if s.upstream}
      <button onclick={sync} title="Sync with {s.upstream} (pull, then push)">
        <RefreshCw size={13} strokeWidth={1.5} />
        {#if s.behind || s.ahead}
          <span class="ab">{s.behind}<ArrowDown size={11} strokeWidth={1.75} /> {s.ahead}<ArrowUp size={11} strokeWidth={1.75} /></span>
        {/if}
      </button>
    {:else if !noHead() && s.head !== "(detached)"}
      <button onclick={publish} title="Publish branch (git push -u origin HEAD)"><CloudUpload size={13} strokeWidth={1.5} />Publish</button>
    {/if}
  {/if}
  <!-- Panes not on screen: minimized ones, and in Focus the others too. Click to bring one up. -->
  <span class="spacer"></span>
  {#each parked as t (t.id)}
    <button class="min glass" title="{app.board.hidden.includes(t.id) ? 'Restore' : 'Show'} {tabLabel(t)}" onclick={() => restoreTab(t.id)} oncontextmenu={(e) => minMenu(e, t)} onauxclick={(e) => e.button === 1 && closeTab(t.id)}>
      {#if t.kind === "term" && t.agent && agentProvider[t.agent]}
        <span class="agent" class:working={activity[t.id] === "busy"}><ProviderIcon provider={agentProvider[t.agent]} size={12} /></span>
      {:else if t.kind === "term"}<SquareTerminal size={12} strokeWidth={1.5} />
      {:else if t.kind === "web"}<Globe size={12} strokeWidth={1.5} />
      {:else}<FileText size={12} strokeWidth={1.5} />{/if}
      <span class="name">{tabLabel(t)}</span>
      {#if activity[t.id] === "attention"}<span class="attention" title="Needs your attention"></span>{/if}
    </button>
  {/each}
</footer>

<style>
  .repo-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
  }
  /* Plane 0: pills on the field, no bar. The branch and minimized terminals are glass chips. */
  footer {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 3px;
    height: 32px;
    padding: 0 2px;
    font-size: 12px;
    color: var(--muted-foreground);
  }
  button,
  .item {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 9px;
    border: 0;
    border-radius: 9999px;
    background: none;
    color: inherit;
    font-size: 12px;
    white-space: nowrap;
  }
  button {
    cursor: pointer;
    transition: background-color var(--dur-quick) var(--ease-standard), color var(--dur-quick) var(--ease-standard);
  }
  button:hover {
    background: var(--hover);
    color: var(--foreground);
  }
  button.glass {
    background: var(--chrome);
    color: var(--foreground);
  }
  .spacer {
    flex: 1;
  }
  .min {
    max-width: 180px;
  }
  .min .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .agent {
    display: flex;
  }
  .agent.working :global(svg) {
    animation: breathe 2.4s ease-in-out infinite;
  }
  @keyframes breathe {
    0%,
    100% {
      opacity: 0.55;
    }
    50% {
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .agent.working :global(svg) {
      animation: none;
    }
  }
  .attention {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 9999px;
    background: oklch(0.7 0.17 50);
    box-shadow: 0 0 0 2px oklch(0.7 0.17 50 / 25%);
  }
  .op {
    margin-left: 4px;
    color: var(--gold-ring);
  }
  .ab {
    display: inline-flex;
    align-items: center;
    font-variant-numeric: tabular-nums;
  }
  :global(.spin) {
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
