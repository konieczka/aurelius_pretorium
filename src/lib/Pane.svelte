<script module lang="ts">
  import { app } from "./state.svelte";
  import { agentProvider, shells } from "./agents.svelte";
  import { cleanTitle } from "./fleet";
  import { providerName } from "./usageStats";
  import type { Tab } from "./layout";
  import { hostOf } from "./web";

  let lifted = $state(""); // the pane being dragged onto another (shared by all panes)

  export const tabLabel = (t: Tab) =>
    t.kind === "file" ? t.path.split("/").pop() || "Untitled" :
    t.kind === "web" ? t.title || t.artifact?.split("/").pop() || (t.url ? hostOf(t.url) : "New Tab") :
    t.kind === "db" ? t.name :
    t.kind === "diff" ? `${t.path.split("/").pop()} (${t.base && t.base === t.ref ? t.ref.slice(0, 12) : t.base && t.ref ? `${t.base.slice(0, 7)}..${t.ref.slice(0, 7)}` : t.ref ? t.ref.slice(0, 7) : t.staged ? "Index" : "Working Tree"})` :
    t.name || agentTask(t) || (t.agent && agentProvider[t.agent] ? providerName[agentProvider[t.agent]] : app.titles[t.id] || "Terminal");
  // What an agent's tab is on: the title it keeps (Claude Code names the conversation), without its spinner or folder.
  function agentTask(t: Tab & { kind: "term" }) {
    const s = shells.all[t.id];
    return s?.agent ? cleanTitle(s.title, s.cwd, s.agent) : "";
  }
</script>

<script lang="ts">
  import { popupMenu, sep } from "./contextMenu";
  import { Bot, Check, Database, Eye, FileText, Folder, GitBranch, GitCompare, GitFork, Globe, GripVertical, MessageCircleQuestion, Minus, NotebookPen, Pencil, PenTool, ShieldQuestion, Square, SquareTerminal, TextWrap, X } from "@lucide/svelte";
  import * as L from "./layout";
  import { activate, arrowOf, closeTab, foreignOwner, minimizeTab, openBrowserBeside, refreshRepo, repoKey, reviewFolder, tabOwner } from "./state.svelte";
  import KindTile, { type TileState } from "./KindTile.svelte";
  import { boardsOf, moveTabTo, moveTabToBoard, ws } from "./workspaces.svelte";
  import Terminal from "./Terminal.svelte";
  import Editor from "./Editor.svelte";
  import Diff from "./Diff.svelte";
  import Media from "./Media.svelte";
  import Browser from "./Browser.svelte";
  import DbView from "./db/DbView.svelte";
  import { describe } from "./db/db";
  import { hasPreview, mediaKind } from "./media";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { activity, diffs } from "./agents.svelte";
  import { infra } from "./Infra.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { fmtSpan, nowLine, statusOf } from "./fleet";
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
    const boards = boardsOf(ws.active).filter((b) => b.id !== ws.board[ws.active]);
    await popupMenu([
      ...(tab.kind === "term" ? [{ text: "Rename…", action: () => (renaming = true) }] : []),
      {
        text: "Move to Board",
        items: [
          ...boards.map((b) => ({ text: b.name, action: () => moveTabToBoard(tab.id, b.id) })),
          ...(boards.length ? [sep] : []),
          { text: "New Board", action: () => moveTabToBoard(tab.id, "") },
        ],
      },
      ...(tab.kind === "term"
        ? [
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
  // Its state and for how long: Working · 4m, Needs you (a prompt is up) or Your turn (it finished out of sight), Ready.
  const since = $derived(shell ? fmtSpan(shell.since) : "");
  const statusText = $derived(
    status === "busy" ? `Working · ${since}` : status === "attention" ? `${shell?.asking ? "Needs you" : "Your turn"} · ${since}` : status === "idle" ? `Ready · ${since}` : "",
  );
  // What it's doing right now: its latest step, as a verb and what it's on.
  const now = $derived(shell?.doing ? nowLine(shell.doing) : null);
  const agentCwd = $derived(shell?.cwd || (tab.kind === "term" ? tab.cwd : ""));
  const diff = $derived(agent ? diffs[agentCwd] : undefined);
  /** Allow / Deny the approval that's up. The backend checks it's still the one shown, with a key sure to mean that. */
  const answer = (allow: boolean) => invoke("pty_answer", { id: tab.id, allow, about: shell?.about ?? null }).catch(() => {});

  // A terminal running something (a dev server, a build): its command, and the ports it listens on.
  const job = $derived(!agent ? (shell?.job ?? null) : null);
  const ports = $derived(job ? [...new Set((infra.scan?.listeners ?? []).filter((l) => l.tab === tab.id).flatMap((l) => l.ports))] : []);
  const stop = () => invoke("pty_write", { id: tab.id, data: "\x03" }).catch(() => {});

  // Its tile: the shape says what it is, the colour its state.
  const family = $derived(L.familyOf(tab, agent));
  const tileState = $derived.by((): TileState => {
    if (family === "agent") return status ?? "asleep";
    if (job) return "run";
    if (app.dirty[tab.id]) return "dirty";
    return activity[tab.id] === "attention" ? "attention" : null;
  });
  const label = $derived(job && tab.kind === "term" && !tab.name ? job : tabLabel(tab));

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
{#snippet tile()}
  <KindTile {family} state={tileState} title={agent && agentProvider[agent] ? providerName[agentProvider[agent]] : undefined}>
    {#if family === "agent"}
      {#if agent && agentProvider[agent]}<ProviderIcon provider={agentProvider[agent]} size={12} />{:else}<Bot size={11} strokeWidth={1.75} />{/if}
    {:else if family === "process"}<SquareTerminal size={11} strokeWidth={1.75} />
    {:else if family === "canvas"}<PenTool size={10} strokeWidth={1.75} />
    {:else if tab.kind === "web"}<Globe size={9} strokeWidth={1.75} />
    {:else if tab.kind === "db"}<Database size={9} strokeWidth={1.75} />
    {:else if tab.kind === "diff"}<GitCompare size={9} strokeWidth={1.75} />
    {:else if tab.kind === "file" && (!tab.path || /\.(md|markdown)$/i.test(tab.path))}<NotebookPen size={9} strokeWidth={1.75} />
    {:else}<FileText size={9} strokeWidth={1.75} />{/if}
  </KindTile>
{/snippet}
{#snippet lead()}
  {@render grip()}
  {@render tile()}
{/snippet}
{#snippet actions()}
  <span class="acts">
    <button class="icon-btn" onclick={() => minimizeTab(tab.id)} title="Minimize (it waits in the bar above)" aria-label="Minimize"><Minus size={13} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={() => closeTab(tab.id)} title="Close (⌘W)" aria-label="Close"><X size={13} strokeWidth={1.5} /></button>
  </span>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section class="pane slab" class:focused={app.focused === tab.id} class:needs={status === "attention"} style:--rc={color ? `var(--repo-${color})` : "var(--faint)"} onfocusin={() => (app.focused = tab.id)} onpointerdown={() => (app.focused = tab.id)}>
  {#if tab.kind !== "web"}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header oncontextmenu={menu} title={(tab.kind === "term" ? tab.cwd : tab.kind === "db" ? describe(tab.target) : tab.path) + (where?.foreign ? "\nNot in this workspace's folder" : "")}>
      <div class="top">
        {@render lead()}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <span class="title" class:task={!!agent} ondblclick={() => tab.kind === "term" && (renaming = true)}>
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
            <span class="name">{label}</span>
          {/if}
        </span>
        {#if where && !agent}
          <span class="seg project">{#if where.git}<span class="repo-dot"></span>{:else}<Folder size={12} strokeWidth={1.5} />{/if}{where.project}</span>
          {#if where.wt}<span class="chip" title="Worktree: {repo?.root}"><GitFork size={11} strokeWidth={1.5} />{where.wt}</span>{/if}
          {#if where.branch}<span class="chip br" title="Branch"><GitBranch size={11} strokeWidth={1.5} />{where.branch}</span>{/if}
          {#if where.rel}<span class="rel">{where.rel}</span>{/if}
        {/if}
        <span class="spacer"></span>
        {#if status}<span class="pill {status}"><i></i><span class="ptext">{statusText}</span><span class="pshort">{since}</span></span>
        {:else if job}<span class="pill run" title={job}><i></i>running</span>
          {#each ports as p (p)}<button class="port" onclick={() => openBrowserBeside(`http://localhost:${p}`, tab.id)} title="Open localhost:{p} beside it">:{p}</button>{/each}
          <button class="icon-btn" onclick={stop} title="Stop it (⌃C)" aria-label="Stop"><Square size={11} strokeWidth={2} /></button>
        {/if}
        {#if tab.kind === "file" && tab.path && !mediaKind(tab.path)}
          {#if !tab.preview}
            <button class="icon-btn wrap" class:on={tab.wrap !== false} onclick={() => (tab.wrap = tab.wrap === false)} title={tab.wrap !== false ? "Don't wrap lines" : "Wrap lines"} aria-pressed={tab.wrap !== false}><TextWrap size={13} strokeWidth={1.5} /></button>
          {/if}
          {#if hasPreview(tab.path)}
            <button class="icon-btn" onclick={() => (tab.preview = !tab.preview)} title={tab.preview ? "Edit (⇧⌘V)" : "Preview (⇧⌘V)"}>
              {#if tab.preview}<Pencil size={13} strokeWidth={1.5} />{:else}<Eye size={13} strokeWidth={1.5} />{/if}
            </button>
          {/if}
        {/if}
        {@render actions()}
      </div>
      {#if agent && shell}
        <!-- What it's doing now, or what it needs from you; then where it works and how big its change is -->
        <div class="now" class:dim={status === "idle"}>
          {#if shell.asking === "approval"}
            <span class="need" title={shell.about ?? shell.doing ?? ""}><ShieldQuestion size={12} strokeWidth={2} /><span class="verb">Allow</span><span class="what mono">{shell.about ?? (now ? now.what : "what it asks")}</span></span>
            {#if shell.answerable}
              <button class="ab ok" onclick={() => answer(true)} title="Answer “Yes” once (the terminal shows the full prompt)">Allow</button>
              <button class="ab" onclick={() => answer(false)} title="Answer “No” (Esc): it asks what to do instead">Deny</button>
            {/if}
          {:else if shell.asking === "question"}<span class="need"><MessageCircleQuestion size={12} strokeWidth={2} /><span class="verb">Asks you a question</span></span>
          {:else if status === "attention"}<span class="done"><Check size={12} strokeWidth={2.2} />Finished</span>
          {:else if status === "busy" && now}
            {#if now.verb}<span class="verb">{now.verb}</span>{/if}<span class="what" class:mono={!!now.verb} title={shell.doing}>{now.what}</span>
          {:else}<span class="quiet">{status === "busy" ? "Thinking…" : "Waiting for your next message"}</span>{/if}
          <span class="meta">
            {#if where}
              <span class="seg project">{#if where.git}<span class="repo-dot"></span>{:else}<Folder size={12} strokeWidth={1.5} />{/if}{where.project}</span>
              {#if where.wt}<span class="chip" title="Worktree {repo?.root} · branch {where.branch}"><GitFork size={11} strokeWidth={1.5} />{where.wt === "worktree" ? where.branch : where.wt}</span>
              {:else if where.branch}<span class="chip br" title="Branch"><GitBranch size={11} strokeWidth={1.5} />{where.branch}</span>{/if}
            {/if}
            {#if diff?.files}<button class="diffb" onclick={() => reviewFolder(agentCwd)} title="Changed since it split off the main branch, committed or not. Review the changes">{diff.files} <span class="a">+{diff.added}</span> <span class="d">−{diff.removed}</span></button>{/if}
          </span>
        </div>
      {/if}
    </header>
  {/if}
  {#if app.hints[tab.id]}<span class="hint"><kbd>⇧⌘{arrowOf(app.hints[tab.id])}</kbd><span>{label}</span></span>{/if}
  <div class="body">
    {#key tab.id}
      {#if tab.kind === "term"}
        <Terminal tabId={tab.id} cwd={tab.cwd} />
      {:else if tab.kind === "web"}
        <Browser {tab} {lead} trail={actions} />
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
    --ember: oklch(0.68 0.18 52);
    --ember-ink: oklch(0.52 0.16 48);
    --ember-edge: oklch(0.7 0.17 50 / 45%);
    --run: oklch(0.6 0.14 150);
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
  :global(.dark) .pane {
    --ember: oklch(0.78 0.16 58);
    --ember-ink: oklch(0.82 0.13 60);
    --ember-edge: oklch(0.75 0.16 55 / 45%);
    --run: oklch(0.72 0.14 150);
  }
  /* Gold = focus: a solid ring and halo, and a lit header. An agent that needs you is ember: outlined (outside the
     focus ring when it's focused too) with a warm header, so it's found on a full board without reading. */
  .pane.focused {
    box-shadow: var(--sh-slab), var(--ring-focus);
  }
  .pane.needs {
    box-shadow: var(--sh-slab), 0 0 0 1.5px var(--ember-edge), 0 10px 30px -14px color-mix(in oklch, var(--ember) 45%, transparent);
  }
  .pane.needs.focused {
    box-shadow: var(--sh-slab), 0 0 0 2px var(--gold), 0 0 0 4px var(--surface), 0 0 0 5.5px var(--ember), 0 10px 30px -14px color-mix(in oklch, var(--ember) 45%, transparent);
  }
  header {
    display: grid;
    gap: 4px;
    flex: none;
    padding: 6px 6px 6px 4px;
    background: var(--slab-head);
    border-bottom: 1px solid color-mix(in oklch, var(--border) 60%, transparent);
    transition: background-color var(--dur-base) var(--ease-standard);
  }
  .focused header {
    background: color-mix(in oklch, var(--slab-head), var(--gold) 10%);
  }
  .needs header {
    background: color-mix(in oklch, var(--slab-head), var(--ember) 9%);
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
    margin-right: -4px;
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
    color: var(--muted-foreground);
    font-size: 12.5px;
    font-weight: 500;
    transition: color var(--dur-quick) var(--ease-standard);
  }
  .focused .title {
    color: var(--foreground);
  }
  /* An agent's title is its task: it takes the row */
  .title.task {
    flex: 1;
    max-width: none;
    font-size: 13px;
    font-weight: 600;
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
  .title.task + .spacer {
    display: none;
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
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .pill i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  .pshort {
    display: none;
  }
  .pill.busy {
    background: var(--gold-soft);
    color: color-mix(in oklch, var(--gold), var(--foreground) 25%);
  }
  .pill.attention {
    background: color-mix(in oklch, var(--ember) 18%, transparent);
    color: var(--ember-ink);
  }
  .pill.run {
    background: color-mix(in oklch, var(--run) 14%, transparent);
    color: var(--run);
  }
  .pill.busy i,
  .pill.run i {
    animation: pulse 2.4s ease-in-out infinite;
  }
  /* A server's ports: each opens its page beside it */
  .port {
    flex: none;
    height: 18px;
    padding: 0 6px;
    border: 1px solid color-mix(in oklch, var(--run) 40%, transparent);
    border-radius: 5px;
    background: none;
    color: var(--run);
    font: 10.5px var(--font-mono);
    cursor: pointer;
  }
  .port:hover {
    background: color-mix(in oklch, var(--run) 12%, transparent);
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

  /* An agent's second row: what it does now (or needs), then where and how much it changed */
  .now {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    height: 22px;
    padding: 0 4px 0 34px;
    color: var(--foreground);
    font-size: 12px;
    white-space: nowrap;
  }
  .now > :global(svg),
  .need > :global(svg),
  .done > :global(svg) {
    flex: none;
  }
  .verb {
    flex: none;
    font-weight: 500;
  }
  .pane:has(.pill.busy) .now > .verb {
    color: color-mix(in oklch, var(--gold), var(--foreground) 35%);
  }
  .what {
    min-width: 0;
    overflow: hidden;
    color: var(--muted-foreground);
    text-overflow: ellipsis;
  }
  .mono {
    font: 11.5px var(--font-mono);
  }
  .quiet {
    min-width: 0;
    overflow: hidden;
    color: var(--faint);
    text-overflow: ellipsis;
  }
  .need {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    height: 20px;
    padding: 0 9px 0 7px;
    border-radius: 7px;
    background: color-mix(in oklch, var(--ember) 15%, transparent);
    color: var(--ember-ink);
  }
  .need .what {
    color: var(--ember-ink);
    opacity: 0.85;
  }
  .done {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--ember-ink);
    font-weight: 500;
  }
  .ab {
    flex: none;
    height: 20px;
    padding: 0 9px;
    border: 1px solid var(--ember-edge);
    border-radius: 6px;
    background: none;
    color: var(--ember-ink);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .ab:hover {
    background: color-mix(in oklch, var(--ember) 12%, transparent);
  }
  .ab.ok {
    border-color: var(--ember);
    background: var(--ember);
    color: var(--surface);
  }
  .ab.ok:hover {
    background: color-mix(in oklch, var(--ember), var(--foreground) 12%);
  }
  .meta {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 6px;
    min-width: 0;
    margin-left: auto;
    overflow: hidden;
  }
  .diffb {
    flex: none;
    height: 18px;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: none;
    color: var(--muted-foreground);
    font: 10.5px var(--font-mono);
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .diffb:hover {
    background: var(--hover);
    color: var(--foreground);
  }
  .diffb .a {
    color: var(--diff-add-gutter);
  }
  .diffb .d {
    color: var(--diff-del-gutter);
  }
  /* Narrow panes drop the least useful details first: the task, what it does now and the change size stay */
  @container (max-width: 480px) {
    .rel,
    .chip.br,
    .meta .seg {
      display: none;
    }
  }
  @container (max-width: 360px) {
    .seg,
    .chip {
      display: none;
    }
    .ptext {
      display: none;
    }
    .pshort {
      display: inline;
    }
  }
  .body {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  /* The panes without the keyboard step back a little, until pointed at */
  .body::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 5;
    background: var(--surface);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur-base) var(--ease-standard);
  }
  .pane:not(.focused) .body::after {
    opacity: 0.12;
  }
  .pane:not(.focused):hover .body::after {
    opacity: 0;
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
  /* ⇧⌘ held: which arrow reaches this pane */
  .hint {
    position: absolute;
    top: 50%;
    left: 50%;
    z-index: 20;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    max-width: 80%;
    padding: 6px 10px 6px 6px;
    transform: translate(-50%, -50%);
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--popover);
    box-shadow: var(--shadow-raised);
    font-size: 12px;
    white-space: nowrap;
    pointer-events: none;
  }
  .hint span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hint kbd {
    padding: 4px 6px;
    border: 1px solid color-mix(in oklch, var(--gold) 40%, transparent);
    border-radius: 6px;
    background: var(--gold-soft);
    color: var(--foreground);
    font: 600 11.5px/1 var(--font-sans);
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
  @media (prefers-reduced-motion: reduce) {
    .pill i {
      animation: none !important;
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
</style>
