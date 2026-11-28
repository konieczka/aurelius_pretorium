<script module lang="ts">
  import { app } from "./state.svelte";
  import { agentProvider } from "./agents.svelte";
  import { providerName } from "./usageStats";
  import type { Tab } from "./layout";
  import { hostOf } from "./web";

  let lifted = $state(""); // the pane being dragged onto another (shared by all panes)

  export const tabLabel = (t: Tab) =>
    t.kind === "file" ? t.path.split("/").pop() || "Untitled" :
    t.kind === "web" ? t.title || (t.url ? hostOf(t.url) : "New Tab") :
    t.kind === "db" ? t.name :
    t.kind === "diff" ? `${t.path.split("/").pop()} (${t.base && t.base === t.ref ? t.ref.slice(0, 12) : t.base && t.ref ? `${t.base.slice(0, 7)}..${t.ref.slice(0, 7)}` : t.ref ? t.ref.slice(0, 7) : t.staged ? "Index" : "Working Tree"})` :
    t.name || (t.agent && agentProvider[t.agent] ? providerName[agentProvider[t.agent]] : app.titles[t.id] || "Terminal");
</script>

<script lang="ts">
  import { popupMenu, sep } from "./contextMenu";
  import { Database, Eye, Folder, GitBranch, GitCompare, GitFork, GripVertical, Minus, NotebookPen, Pencil, Square, SquareTerminal, TextWrap, X } from "@lucide/svelte";
  import * as L from "./layout";
  import { activate, closeTab, foreignOwner, minimizeTab, refreshRepo, repoKey, tabOwner } from "./state.svelte";
  import { moveTabTo, ws } from "./workspaces.svelte";
  import Terminal from "./Terminal.svelte";
  import Editor from "./Editor.svelte";
  import Diff from "./Diff.svelte";
  import Media from "./Media.svelte";
  import Browser from "./Browser.svelte";
  import DbView from "./db/DbView.svelte";
  import { describe } from "./db/db";
  import { hasPreview, mediaKind } from "./media";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { activity, diffs, shells } from "./agents.svelte";
  import { infra } from "./Infra.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { cleanTitle, fmtSpan, statusOf } from "./fleet";
  import { colorOf } from "./repos.svelte";

  let { tab }: { tab: Tab } = $props();

  let renaming = $state(false);
  function finishRename(value: string) {
    if (!renaming) return; // Enter, then the blur from unmounting
    renaming = false;
    if (tab.kind === "term") tab.name = value.trim() || undefined; // empty = back to the automatic name
  }
  const focusInput = (el: HTMLInputElement) => (el.focus(), el.select());

  /** Right-click on the header. */
  async function menu(e: MouseEvent) {
    e.preventDefault();
    const others = ws.all.filter((m) => m.id !== ws.active);
    await popupMenu([
      ...(tab.kind === "term"
        ? [
            { text: "Rename…", action: () => (renaming = true) },
            {
              text: "Move to Workspace",
              items: [
                ...others.map((m) => ({ text: m.name, action: () => moveTabTo(tab.id, m.id) })),
                ...(others.length ? [sep] : []),
                { text: "New Workspace", action: () => moveTabTo(tab.id, "") },
              ],
            },
          ]
        : []),
      { text: "Minimize", action: () => minimizeTab(tab.id) },
      sep,
      { text: "Close", action: () => closeTab(tab.id) },
    ]);
  }

  // Where the pane's content is: which repo / worktree / branch, and where in it.
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  const owner = $derived(tabOwner(tab));
  const key = $derived(repoKey(tab));
  const repo = $derived(app.repos[key]);
  const color = $derived(colorOf(repo));
  $effect(() => {
    if (key) refreshRepo(key); // moved: not the branch from the last look here, nor wait for the next git poll
  });
  const where = $derived.by(() => {
    if (!owner || tab.kind === "web") return null; // a page has its own address bar
    const root = repo?.root || owner;
    const project = base(repo?.main || root);
    // Worktrees made here are named <main>-<branch>; the prefix just repeats the project
    const wt = !repo?.main ? "" : base(root).startsWith(project + "-") ? base(root).slice(project.length + 1) : base(root);
    const full = tab.kind === "term" ? tab.cwd : tab.kind === "db" ? tab.target.root : tab.path;
    const rel = full.startsWith(root + "/") ? full.slice(root.length + 1) : full === root ? "" : full;
    const branch = repo?.branch ?? "";
    return { project, wt: wt && wt === branch ? "worktree" : wt, branch, git: !!repo?.root, rel: tab.kind === "term" ? rel : rel.slice(0, rel.lastIndexOf("/") + 1), foreign: !!foreignOwner(tab) };
  });

  // An agent's pane: what it's doing, from its shell (polled every second).
  const shell = $derived(tab.kind === "term" ? shells.all[tab.id] : undefined);
  const agent = $derived(tab.kind === "term" ? (shell ? shell.agent : tab.agent) : undefined);
  const status = $derived(shell?.agent ? statusOf(shell) : null);
  // What it's at: its task (the title Claude Code keeps), then its latest step on screen.
  const summary = $derived.by(() => {
    if (!agent || !shell) return { task: "", step: "" };
    if (shell.asking) return { task: shell.asking === "approval" ? "Waiting for your approval" : "Asking you a question", step: "" };
    const task = cleanTitle(shell.title, shell.cwd, agent);
    const step = shell.doing ?? "";
    return task || step ? { task, step } : { task: shell.busy ? "Working…" : "Waiting for your next message", step: "" };
  });
  const diff = $derived(agent ? diffs[shell?.cwd || (tab.kind === "term" ? tab.cwd : "")] : undefined);
  // A terminal running something (a dev server, a build): its command, and the ports it listens on.
  const job = $derived(!agent ? (shell?.job ?? null) : null);
  const ports = $derived(job ? [...new Set((infra.scan?.listeners ?? []).filter((l) => l.tab === tab.id).flatMap((l) => l.ports))] : []);
  const stop = () => invoke("pty_write", { id: tab.id, data: "\x03" }).catch(() => {});

  // Move a pane by dragging its grip onto another: the two trade places.
  function lift(e: DragEvent) {
    e.dataTransfer?.setData("text/x-pane", tab.id);
    e.dataTransfer!.effectAllowed = "move";
    lifted = tab.id;
    app.dragging = true; // pages (native views over their pane) step aside so the drop targets show
  }
  const land = () => ((lifted = ""), (app.dragging = false));
  let over = $state(false);
  function drop(e: DragEvent) {
    const id = e.dataTransfer?.getData("text/x-pane");
    over = false;
    if (!id || id === tab.id) return;
    e.preventDefault();
    L.swap(app.board, id, tab.id);
    activate(id);
    land();
  }
</script>

{#snippet grip()}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="grip" draggable="true" ondragstart={lift} ondragend={land} title="Drag onto another pane to swap them"><GripVertical size={13} strokeWidth={1.5} /></span>
{/snippet}
{#snippet actions()}
  <span class="acts">
    <button class="icon-btn" onclick={() => minimizeTab(tab.id)} title="Minimize (it waits in the bar above)" aria-label="Minimize"><Minus size={13} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={() => closeTab(tab.id)} title="Close (⌘W)" aria-label="Close"><X size={13} strokeWidth={1.5} /></button>
  </span>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section class="pane slab" class:focused={app.focused === tab.id} style:--rc={color ? `var(--repo-${color})` : "var(--faint)"} onfocusin={() => (app.focused = tab.id)} onpointerdown={() => (app.focused = tab.id)}>
  {#if tab.kind !== "web"}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header oncontextmenu={menu} title={(tab.kind === "term" ? tab.cwd : tab.kind === "db" ? describe(tab.target) : tab.path) + (where?.foreign ? "\nNot in this workspace's folder" : "")}>
      <div class="top">
        {@render grip()}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <span class="title" ondblclick={() => tab.kind === "term" && (renaming = true)}>
          {#if agent && agentProvider[agent]}<span class="agent" class:working={activity[tab.id] === "busy"}><ProviderIcon provider={agentProvider[agent]} size={13} /></span>
          {:else if tab.kind === "term"}<SquareTerminal size={13} strokeWidth={1.5} />
          {:else if tab.kind === "diff"}<GitCompare size={13} strokeWidth={1.5} />
          {:else if tab.kind === "db"}<Database size={13} strokeWidth={1.5} />
          {:else if !tab.path}<NotebookPen size={13} strokeWidth={1.5} />{/if}
          {#if renaming}
            <input class="rename" value={tab.kind === "term" ? (tab.name ?? "") : ""} placeholder={tabLabel({ ...tab, name: undefined } as Tab)} use:focusInput
              onkeydown={(ev) => {
                ev.stopPropagation();
                if (ev.key === "Enter") finishRename(ev.currentTarget.value);
                if (ev.key === "Escape") renaming = false;
              }}
              onblur={(ev) => finishRename(ev.currentTarget.value)}
            />
          {:else}
            <span class="name">{job && tab.kind === "term" && !tab.name ? job : tabLabel(tab)}</span>
          {/if}
          {#if app.dirty[tab.id]}<span class="dot" title="Unsaved"></span>{/if}
        </span>
        {#if where}
          <span class="seg project">{#if where.git}<span class="repo-dot"></span>{:else}<Folder size={12} strokeWidth={1.5} />{/if}{where.project}</span>
          {#if where.wt}<span class="chip" title="Worktree: {repo?.root}"><GitFork size={11} strokeWidth={1.5} />{where.wt}</span>{/if}
          {#if where.branch}<span class="chip br" title="Branch"><GitBranch size={11} strokeWidth={1.5} />{where.branch}</span>{/if}
          {#if where.rel && !agent}<span class="rel">{where.rel}</span>{/if}
        {/if}
        <span class="spacer"></span>
        {#if status === "busy"}<span class="pill working"><i></i>Working · {fmtSpan(shell?.since ?? 0)}</span>
        {:else if status === "attention"}<span class="pill needs"><i></i>Needs you</span>
        {:else if status === "idle"}<span class="pill"><i></i>Ready</span>
        {:else if job}<span class="pill run" title={ports.length ? `Listening on ${ports.map((p) => `:${p}`).join(", ")}` : job}><i></i>running{#if ports.length} · :{ports.join(", :")}{/if}</span>
          <button class="icon-btn" onclick={stop} title="Stop it (⌃C)" aria-label="Stop"><Square size={11} strokeWidth={2} /></button>
        {:else if tab.kind === "term"}<span class="pill">idle</span>
        {:else if activity[tab.id] === "attention"}<span class="attention" title="Needs your attention"></span>{/if}
        {#if tab.kind === "file" && tab.path && !mediaKind(tab.path)}
          {#if !tab.preview}
            <button class="icon-btn wrap" class:on={tab.wrap !== false} onclick={() => (tab.wrap = tab.wrap === false)} title={tab.wrap !== false ? "Don't wrap lines" : "Wrap lines"} aria-pressed={tab.wrap !== false}><TextWrap size={13} strokeWidth={1.5} /></button>
          {/if}
          {#if hasPreview(tab.path)}
            <button class="icon-btn" onclick={() => (tab.preview = !tab.preview)} title={tab.preview ? "Edit (⌘E)" : "Preview (⌘E)"}>
              {#if tab.preview}<Pencil size={13} strokeWidth={1.5} />{:else}<Eye size={13} strokeWidth={1.5} />{/if}
            </button>
          {/if}
        {/if}
        {@render actions()}
      </div>
      {#if agent && summary.task + summary.step}
        <div class="sum" class:dim={status === "idle"}>
          <span class="lead">{status === "attention" ? "?" : status === "busy" ? "↳" : "✓"}</span>
          <span class="text">{summary.task}{#if summary.task && summary.step}<span class="step"> · {summary.step}</span>{:else if summary.step}{summary.step}{/if}</span>
          {#if diff?.files}<span class="diffst" title="Changed since it split off the main branch, committed or not">{diff.files} file{diff.files === 1 ? "" : "s"} <span class="a">+{diff.added}</span> <span class="d">−{diff.removed}</span></span>{/if}
        </div>
      {/if}
    </header>
  {/if}
  <div class="body">
    {#key tab.id}
      {#if tab.kind === "term"}
        <Terminal tabId={tab.id} cwd={tab.cwd} />
      {:else if tab.kind === "web"}
        <Browser {tab} lead={grip} trail={actions} />
      {:else if tab.kind === "db"}
        <DbView {tab} />
      {:else if tab.kind === "diff"}
        <Diff path={tab.path} staged={tab.staged} orig={tab.orig} ref={tab.ref} base={tab.base} root={tab.root} />
      {:else if mediaKind(tab.path)}
        <Media path={tab.path} />
      {:else}
        <Editor tabId={tab.id} path={tab.path} preview={!!tab.preview} wrap={tab.wrap !== false} />
      {/if}
    {/key}
    {#if app.dragging && lifted && lifted !== tab.id}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="drop" class:over ondragover={(e) => (e.preventDefault(), (over = true))} ondragleave={() => (over = false)} ondrop={drop}>{#if over}<span>Swap places</span>{/if}</div>
    {/if}
  </div>
</section>

<style>
  .pane {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    container-type: inline-size;
    transition: box-shadow var(--dur-base) var(--ease-standard);
  }
  /* Gold = focus: the focused slab gets a gold hairline and halo */
  .pane.focused {
    box-shadow: var(--sh-slab), var(--ring-focus);
  }
  header {
    display: grid;
    gap: 4px;
    flex: none;
    padding: 6px 6px 6px 4px;
    background: var(--slab-head);
    border-bottom: 1px solid color-mix(in oklch, var(--border) 60%, transparent);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 26px;
    white-space: nowrap;
  }
  .grip {
    display: grid;
    place-items: center;
    width: 16px;
    height: 24px;
    flex: none;
    border-radius: 5px;
    color: var(--faint);
    cursor: grab;
    opacity: 0.4;
    transition: opacity var(--dur-quick) var(--ease-standard);
  }
  .pane:hover .grip {
    opacity: 1;
  }
  .grip:hover {
    background: var(--hover);
  }
  .title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 45%;
    flex: none;
    color: var(--foreground);
    font-size: 12.5px;
    font-weight: 500;
  }
  .title > :global(svg) {
    flex: none;
    color: var(--muted-foreground);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .seg {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 32px;
    flex: 0 1 auto;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 11.5px;
    text-overflow: ellipsis;
  }
  .repo-dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--rc);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 28px;
    max-width: 160px;
    flex: 0 1 auto;
    overflow: hidden;
    height: 18px;
    padding: 0 6px;
    border-radius: 5px;
    background: var(--hover);
    color: var(--muted-foreground);
    font: 10.5px var(--font-mono);
    text-overflow: ellipsis;
  }
  .chip.br {
    background: color-mix(in oklch, var(--rc) 12%, transparent);
  }
  .rel {
    min-width: 0;
    overflow: hidden;
    color: var(--faint);
    font: 11px var(--font-mono);
    text-overflow: ellipsis;
  }
  .spacer {
    flex: 1;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    height: 20px;
    padding: 0 8px;
    border-radius: 10px;
    background: var(--hover);
    color: var(--muted-foreground);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .pill i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  .pill.working {
    background: var(--gold-soft);
    color: var(--gold);
  }
  .pill.needs {
    background: oklch(0.7 0.17 50 / 16%);
    color: oklch(0.7 0.17 50);
  }
  .pill.run {
    background: oklch(0.6 0.14 150 / 14%);
    color: oklch(0.6 0.14 150);
  }
  .pill.working i,
  .pill.run i {
    animation: pulse 2.4s ease-in-out infinite;
  }
  .sum .step {
    color: var(--muted-foreground);
  }
  .diffst {
    flex: none;
    margin-left: auto;
    color: var(--muted-foreground);
    font: 10.5px var(--font-mono);
  }
  .diffst .a {
    color: var(--diff-add-gutter);
  }
  .diffst .d {
    color: var(--diff-del-gutter);
  }
  .acts {
    display: flex;
    flex: none;
  }
  .acts > .icon-btn,
  .top > .icon-btn {
    width: 24px;
    height: 24px;
  }
  .wrap.on {
    color: var(--gold);
  }
  .sum {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 0 6px 0 26px;
    color: var(--foreground);
    font-size: 12px;
  }
  .sum.dim {
    color: var(--muted-foreground);
  }
  .sum .lead {
    flex: none;
    color: var(--faint);
  }
  .sum .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Narrow panes drop the least useful details first */
  @container (max-width: 480px) {
    .rel,
    .chip.br {
      display: none;
    }
  }
  @container (max-width: 360px) {
    .seg,
    .chip {
      display: none;
    }
  }
  .body {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .drop {
    position: absolute;
    inset: 0;
    z-index: 10;
    display: grid;
    place-items: center;
  }
  .drop.over {
    margin: 8px;
    background: var(--gold-soft);
    border: 1px dashed var(--gold-ring);
    border-radius: var(--r-control);
    color: var(--foreground);
    font-size: 13px;
    font-weight: 500;
  }
  .agent {
    position: relative;
    display: flex;
  }
  .agent.working :global(svg) {
    filter: drop-shadow(0 0 3px color-mix(in oklch, var(--gold) 70%, transparent));
    animation: breathe 2.4s ease-in-out infinite;
  }
  .agent.working::after {
    content: "";
    position: absolute;
    left: 50%;
    bottom: -5px;
    width: 3px;
    height: 3px;
    margin-left: -1.5px;
    border-radius: 9999px;
    background: var(--gold);
    animation: pulse 2.4s ease-in-out infinite;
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
  @keyframes pulse {
    0%,
    100% {
      opacity: 0.35;
      transform: scale(0.8);
    }
    50% {
      opacity: 1;
      transform: scale(1.3);
    }
  }
  .attention {
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: oklch(0.7 0.17 50);
    box-shadow: 0 0 0 2px oklch(0.7 0.17 50 / 25%);
  }
  @media (prefers-reduced-motion: reduce) {
    .agent.working :global(svg),
    .agent.working::after {
      animation: none;
    }
    .agent.working :global(svg) {
      filter: drop-shadow(0 0 2px color-mix(in oklch, var(--gold) 70%, transparent));
    }
  }
  .rename {
    width: 140px;
    padding: 1px 4px;
    border: 1px solid var(--gold-ring);
    border-radius: 4px;
    background: var(--background);
    color: var(--foreground);
    font: inherit;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 9999px;
    background: var(--gold);
  }
</style>
