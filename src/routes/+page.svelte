<script lang="ts">
  import "../app.css";
  import { ArrowDown, ArrowUp, ChevronsDownUp, Crosshair, Eye, EyeOff, FilePlus, Files, GitBranch, FolderOpen, FolderPlus, FolderRoot, RefreshCw, Rows2, Server, Columns2, UnfoldHorizontal } from "@lucide/svelte";
  import { zoom } from "$lib/zoom";
  import Board from "$lib/Board.svelte";
  import { made, quickAgent } from "$lib/CreateButton.svelte";
  import QuickPick, { pick } from "$lib/QuickPick.svelte";
  import BoardsOverview, { toggleOverview } from "$lib/BoardsOverview.svelte";
  import Toast from "$lib/Toast.svelte";
  import Notices from "$lib/Notices.svelte";
  import SkillNotice from "$lib/SkillNotice.svelte";
  import RecordNotice from "$lib/RecordNotice.svelte";
  import { trackActivity } from "$lib/activityView.svelte";
  import FileTree, { treeDragOver, treeDrop, treeMenu } from "$lib/FileTree.svelte";
  import { hasPreview } from "$lib/media";
  import WorkspaceBar from "$lib/WorkspaceBar.svelte";
  import RepoList from "$lib/RepoList.svelte";
  import { refreshRepos, repos, summary, watchRepos } from "$lib/repos.svelte";
  import { createBoard, initWorkspaces, moveFocusedToBoard, openFolder, pickFolder, save, stepBoard, ws } from "$lib/workspaces.svelte";
  import { initUpdates } from "$lib/updates";
  import { shells, watchAgents } from "$lib/agents.svelte";
  import { watchQueue } from "$lib/strategyActions";
  import { changeCount, git, pull, push, refreshGit, watchGit } from "$lib/GitPanel.svelte";
  import { saveEditor } from "$lib/Editor.svelte";
  import { browserGo, focusAddress } from "$lib/Browser.svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import * as L from "$lib/layout";
  import { toggleUsage, warmUsage } from "$lib/usageView.svelte";
  import { toggleMcp } from "$lib/mcpView.svelte";
  import { saveSkill, skills, toggleSkillMode, toggleSkills } from "$lib/skillsView.svelte";
  import { agents, saveAgentFile, toggleAgents } from "$lib/agentsView.svelte";
  import Fleet from "$lib/Fleet.svelte";
  import Infra, { infra, refreshInfra, serverCount, watchInfra } from "$lib/Infra.svelte";
  import NewAgent from "$lib/NewAgent.svelte";
  import GalleyIcon from "$lib/GalleyIcon.svelte";
  import Drawer from "$lib/Drawer.svelte";
  import { DRAWER_W, DRAWER_WIDE_W, drawer, drawerOpen, inDrawer, closeDrawerView } from "$lib/drawerView.svelte";
  import { closeDock, closeForum, dock, forum, pageOpen, strategy, toggleStrategy } from "$lib/forumView.svelte";
  import Forum from "$lib/Forum.svelte";
  import Strategy from "$lib/Strategy.svelte";
  import SideTerminal from "$lib/SideTerminal.svelte";
  import { toggleSettings } from "$lib/settingsView.svelte";
  import {
    app, activeTab, closeTab, deleteSelected, forgetFolder, clipFile, paste, undoTree, newTerminal, newNote, newCanvas, moveFocus, noteFocus, showHints, openBrowser, refreshRepo, repoKey, scopeDir, setFollow, setPreset, setScope, startCreate, toggleFleet, toggleSidebar,
    isShown, showMode, sidebarModes, toggleSidebarRows, toggleUnfold, type SidebarMode,
  } from "$lib/state.svelte";

  initWorkspaces();
  // A shortcut pressed while a browser tab's page had the keyboard comes through the app menu (see lib.rs): it acts
  // as if pressed here, on that tab's pane.
  getCurrentWebviewWindow().listen<{ key: string; shift: boolean; browser: string | null }>("shortcut", ({ payload: p }) => {
    if (p.browser && L.findTab(app.board, p.browser)) app.focused = p.browser;
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: p.key, metaKey: true, shiftKey: p.shift, bubbles: true }));
  });
  initUpdates();
  warmUsage();
  $effect(save);
  $effect(() => noteFocus(app.focused));
  $effect(watchAgents);
  $effect(watchQueue);
  $effect(trackActivity);
  $effect(watchInfra);
  // Source Control is on the scope: a checkout (or a branch) of one of the workspace's repos.
  $effect(() => {
    void app.scopeRef;
    if (scopeDir()) return watchGit();
  });
  $effect(watchRepos);
  // With Follow focus on, the scope follows the focused pane: the checkout the terminal or file in front is in.
  $effect(() => {
    if (!app.followFocus) return;
    const t = activeTab();
    const key = t && repoKey(t);
    if (!key) return;
    const root = app.repos[key]?.root;
    if (root) root !== scopeDir() && setScope(root);
    else refreshRepo(key);
  });

  // Agents that need you: asking something, or done (or rang) out of sight. Every shell, wherever its tab is.
  const modeNames: Record<SidebarMode, string> = { fleet: "Fleet", files: "Files", git: "Source Control", infra: "Servers" };
  // Unfolded side by side, the sidebar grows a column per view (up to most of the window; past that its views scroll)
  const columns = $derived(app.unfolded && !app.sidebarRows ? sidebarModes().length : 1);
  const width = $derived(columns === 1 ? "264px" : `min(${264 * columns + columns - 1}px, 70vw)`);

  // The file tree shows the workspace folder; a branch with no worktree is shown from its commits, in its repo.
  const treeRoot = $derived(app.scopeRef ? scopeDir() : app.workspace);
  // Every repo's changes, not just the one Source Control is on.
  const changes = $derived(repos.list.length ? repos.list.reduce((n, r) => n + summary(r).changes, 0) : changeCount());

  const waiting = $derived(Object.values(shells.all).filter((s) => s.agent && (s.asking || s.attention)).length);

  /** Open a recent folder as a workspace (or go to the one already on it). Folders can be removed from the list here. */
  async function openRecent() {
    const v = await pick("Open a folder as a workspace", [
      { label: "Open folder…", hint: "⌘O", value: "\0open" },
      ...app.recent.map((r) => ({ label: r.slice(r.lastIndexOf("/") + 1), detail: r, value: r, removable: true })),
    ], forgetFolder);
    if (v === "\0open") pickFolder();
    else if (v) openFolder(v);
  }

  // ⇧⌘ held for a moment: the panes next to the focused one show which arrow reaches them.
  let hintTimer: ReturnType<typeof setTimeout> | undefined;
  function hideHints() {
    clearTimeout(hintTimer);
    if (Object.keys(app.hints).length) showHints(false);
  }
  const onKeyUp = (e: KeyboardEvent) => !(e.metaKey && e.shiftKey) && hideHints();

  function onKey(e: KeyboardEvent) {
    const k = e.key.toLowerCase();
    if ((k === "meta" || k === "shift") && e.metaKey && e.shiftKey && !e.altKey && !e.ctrlKey) {
      clearTimeout(hintTimer);
      hintTimer = setTimeout(() => showHints(true), 500);
    } else if (!k.startsWith("arrow")) hideHints();
    // Typing into a pane hands ⌘Z back to it. Programmatic focus (a tab mounting) deliberately doesn't.
    if (!e.metaKey && !e.ctrlKey && (e.target as Element).closest?.(".stage")) app.treeFocused = false;
    // Tree undo/delete/cut/copy/paste only when the sidebar has focus; otherwise ⌘Z belongs to the editor/terminal.
    if (app.treeFocused && isShown("files") && !(e.target as Element).closest?.("input, textarea") && (e.metaKey || e.ctrlKey) && !e.shiftKey && ["z", "x", "c", "v", "backspace"].includes(k)) {
      const p = app.selectedPath;
      const act =
        k === "z" ? undoTree :
        k === "backspace" ? deleteSelected :
        k === "v" ? () => paste(app.selectedDir || app.workspace) :
        p ? () => clipFile(p, k === "x") : null;
      if (!act) return;
      e.preventDefault();
      e.stopPropagation();
      return act();
    }
    if (!e.metaKey || (made.menu && ["a", "t", "n"].includes(k))) return;
    const t = activeTab();
    const act =
      // ⌘= / ⌘- / ⌘0 are View menu shortcuts; ⌘+ (⇧=) doesn't match the menu's key equivalent.
      k === "+" ? () => zoom(0.1) :
      k === "," ? toggleSettings :
      // In the drawer ⌘W closes its view and ⌘S / ⌘E are the view's (or nothing); elsewhere they go to the panes
      k === "w" && inDrawer() ? closeDrawerView :
      k === "s" && inDrawer() ? (skills.open ? saveSkill : agents.open ? saveAgentFile : null) :
      k === "e" && !e.shiftKey && inDrawer() ? (skills.open ? toggleSkillMode : null) :
      k === "o" ? pickFolder :
      k === "p" ? openRecent :
      // Boards (also before a folder is open): ⌘1…9 the active workspace's nth, ⌃⌘←/→ the one before or after,
      // ⌃⇧⌘←/→ the focused pane there, ⌥⌘N a new one, ⇧⌘B all of them
      !e.altKey && !e.ctrlKey && !e.shiftKey && /^Digit[1-9]$/.test(e.code) ? () => stepBoard(0, +e.code.slice(5)) :
      e.ctrlKey && !e.altKey && (k === "arrowleft" || k === "arrowright") ? () => (e.shiftKey ? moveFocusedToBoard : stepBoard)(k === "arrowleft" ? -1 : 1) :
      e.altKey && !e.shiftKey && e.code === "KeyN" ? () => createBoard(ws.active) :
      k === "b" && e.shiftKey ? toggleOverview :
      !app.workspace ? null :
      k === "e" && e.shiftKey ? () => showMode("files", false, true) :
      k === "g" && e.shiftKey ? () => showMode("git", false, true) :
      k === "b" && !e.shiftKey ? toggleSidebar :
      k === "u" && e.shiftKey ? toggleUsage :
      k === "k" && e.shiftKey ? toggleSkills :
      k === "m" && e.shiftKey ? toggleMcp :
      k === "a" && e.shiftKey ? toggleAgents :
      k === "j" && e.shiftKey ? toggleFleet :
      k === "y" && e.shiftKey ? toggleStrategy :
      k === "w" && dock.shell && (pageOpen() || document.activeElement?.closest(".side-term")) ? closeDock :
      k === "w" && pageOpen() ? closeForum :
      // ⌥⌘0…5: Custom, then the layout presets (by key position: ⌥ turns the digits into other characters)
      e.altKey && /^Digit[0-5]$/.test(e.code) ? () => setPreset(L.PRESETS[+e.code.slice(5) - 1] ?? "custom") :
      // ⇧⌘ + arrows: focus the pane that way, from any pane (terminals pass ⌘ keys on; editors' select-to-edge loses out)
      k.startsWith("arrow") && e.shiftKey && !e.altKey && !e.ctrlKey ? () => {
        moveFocus(k.slice(5) as L.Dir);
        if (Object.keys(app.hints).length) setTimeout(() => showHints(true), 60);
      } :
      k === "t" && e.shiftKey ? () => openBrowser() :
      k === "t" ? newTerminal :
      // Elsewhere ⌘L, ⌘[ and ⌘] are the editor's (select line, indent)
      k === "l" && t?.kind === "web" ? () => focusAddress(t.id) :
      k === "[" && t?.kind === "web" ? () => browserGo(t.id, -1) :
      k === "]" && t?.kind === "web" ? () => browserGo(t.id, 1) :
      k === "n" ? () => newNote() :
      k === "e" && !e.shiftKey ? () => newCanvas() :
      // ⌘A stays select-all in fields and editors; elsewhere (terminals ignore ⌘ keys) it starts an agent.
      k === "a" && !e.shiftKey && !(e.target as Element).closest?.("input, textarea:not(.xterm-helper-textarea), [contenteditable]") ? quickAgent :
      k === "w" ? () => t && closeTab(t.id) :
      k === "s" ? () => t?.kind === "file" && saveEditor(t.id) :
      k === "v" && e.shiftKey && t?.kind === "file" && hasPreview(t.path) ? () => (t.preview = !t.preview) :
      null;
    if (!act) return;
    e.preventDefault();
    e.stopPropagation();
    act();
  }
</script>

<svelte:window onkeydowncapture={onKey} onkeyup={onKeyUp} onblur={hideHints} />

{#snippet actions(m: SidebarMode)}
  {#if m === "files"}
    {#if !app.scopeRef}
      <button class="icon-btn" onclick={() => startCreate("file")} title="New file"><FilePlus size={14} strokeWidth={1.5} /></button>
      <button class="icon-btn" onclick={() => startCreate("dir")} title="New folder"><FolderPlus size={14} strokeWidth={1.5} /></button>
    {/if}
    <button class="icon-btn" onclick={() => app.treeVersion++} title="Refresh"><RefreshCw size={14} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={() => (app.expanded = {})} title="Collapse all folders"><ChevronsDownUp size={14} strokeWidth={1.5} /></button>
  {:else if m === "fleet"}
    <NewAgent review />
  {:else if m === "git"}
    <button class="icon-btn" class:on={app.followFocus} aria-pressed={app.followFocus} onclick={() => setFollow(!app.followFocus)} title={app.followFocus ? "Following the focused pane's checkout (click to stay where you are)" : "Follow the focused pane's checkout"}><Crosshair size={14} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={() => (refreshGit(), refreshRepos())} title="Refresh"><RefreshCw size={14} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={pull} disabled={!git.root || !!git.busy} title="Pull"><ArrowDown size={14} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={push} disabled={!git.root || !!git.busy} title="Push"><ArrowUp size={14} strokeWidth={1.5} /></button>
  {:else if m === "infra"}
    <button class="icon-btn" class:on={infra.all} aria-pressed={infra.all} onclick={() => (infra.all = !infra.all)} title={infra.all ? "Hide the system's and apps' ports" : "Show the system's and apps' ports too"}>
      {#if infra.all}<EyeOff size={14} strokeWidth={1.5} />{:else}<Eye size={14} strokeWidth={1.5} />{/if}
    </button>
    <button class="icon-btn" onclick={() => refreshInfra()} title="Refresh"><RefreshCw size={14} strokeWidth={1.5} /></button>
  {/if}
{/snippet}

{#snippet body(m: SidebarMode)}
  {#if m === "files"}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="tree"
      class:drop={app.dropDir === treeRoot}
      onclick={(e) => e.target === e.currentTarget && (app.selectedDir = treeRoot)}
      oncontextmenu={(e) => treeMenu(e, treeRoot, true)}
      onkeydown={() => {}}
      ondragover={(e) => !app.scopeRef && treeDragOver(e, treeRoot)}
      ondragleave={(e) => !e.currentTarget.contains(e.relatedTarget as Element | null) && (app.dropDir = "")}
      ondrop={(e) => !app.scopeRef && treeDrop(e, treeRoot)}
    >
      {#key `${treeRoot}\0${app.scopeRef}`}<FileTree path={treeRoot} />{/key}
    </div>
  {:else if m === "git"}
    <div class="tree"><RepoList /></div>
  {:else if m === "infra"}
    <div class="tree"><Infra /></div>
  {:else}
    <div class="tree"><Fleet /></div>
  {/if}
{/snippet}

{#if app.workspace}
  <div class="app" class:collapsed={!app.sidebarOpen} class:drawer-open={drawerOpen()} style:--sidebar-width={width} style:--drawer-target="min({drawer.wide ? DRAWER_WIDE_W : DRAWER_W}px, 55vw)">
    <WorkspaceBar />
    <aside class="glass" inert={!app.sidebarOpen} onpointerdown={() => (app.treeFocused = true)}>
      <header>
        <!-- The workspace's folder: fixed for the workspace's life, so a label, not a control -->
        <div class="ws" title={app.workspace}>
          <FolderRoot size={14} strokeWidth={1.5} />
          <span class="names"><span class="name">{app.workspace.split("/").pop()}</span><span class="path">{app.workspace.replace(/^\/Users\/[^/]+/, "~")}</span></span>
        </div>
        {#if app.unfolded && sidebarModes().length > 1}
          <button class="icon-btn" onclick={toggleSidebarRows} title={app.sidebarRows ? "Lay the views side by side" : "Stack the views"}>
            {#if app.sidebarRows}<Columns2 size={14} strokeWidth={1.5} />{:else}<Rows2 size={14} strokeWidth={1.5} />{/if}
          </button>
        {/if}
        <button class="icon-btn" class:on={app.unfolded} aria-pressed={app.unfolded} onclick={toggleUnfold} title={app.unfolded ? "Show one view at a time" : "Unfold: show several views at once (or ⌘-click a view)"}>
          <UnfoldHorizontal size={14} strokeWidth={1.5} />
        </button>
      </header>
      <div class="toolbar">
        <div class="modes" role="tablist">
          <button class="icon-btn mode" class:on={isShown("fleet")} role="tab" aria-selected={isShown("fleet")} onclick={(e) => showMode("fleet", e.metaKey)} title="Fleet: every agent, in every workspace (⇧⌘J; ⌘-click to show it beside the others)">
            <GalleyIcon size={15} />
            {#if waiting}<span class="badge hot" title="{waiting} need{waiting === 1 ? 's' : ''} you">{waiting}</span>{/if}
          </button>
          <button class="icon-btn mode" class:on={isShown("files")} role="tab" aria-selected={isShown("files")} onclick={(e) => showMode("files", e.metaKey)} title="Files (⇧⌘E)"><Files size={15} strokeWidth={1.5} /></button>
          <button class="icon-btn mode" class:on={isShown("git")} role="tab" aria-selected={isShown("git")} onclick={(e) => showMode("git", e.metaKey)} title="Source Control (⇧⌘G)">
            <GitBranch size={15} strokeWidth={1.5} />
            {#if changes && !app.scopeRef}<span class="badge">{changes}</span>{/if}
          </button>
          <button class="icon-btn mode" class:on={isShown("infra")} role="tab" aria-selected={isShown("infra")} onclick={(e) => showMode("infra", e.metaKey)} title="Servers: dev servers, databases and containers on this Mac">
            <Server size={15} strokeWidth={1.5} />
            {#if serverCount()}<span class="badge" title="{serverCount()} running for this workspace">{serverCount()}</span>{/if}
          </button>
        </div>
        <span class="spacer"></span>
        {#if !app.unfolded}{@render actions(app.sidebar)}{/if}
      </div>
      <div class="sections" class:rows={app.sidebarRows}>
        {#each sidebarModes() as m (m)}
          <section>
            {#if app.unfolded}
              <div class="section-head"><span class="label">{modeNames[m]}</span><span class="spacer"></span>{@render actions(m)}</div>
            {/if}
            {@render body(m)}
          </section>
        {/each}
      </div>
    </aside>
    <!-- The Forum stands in for the panes; they stay mounted (terminals keep running). The other views open in the drawer beside them. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="stage" onpointerdown={() => (app.treeFocused = false)}>
      <main class:away={pageOpen()}><Board /></main>
      {#if forum.open}<Forum />{:else if strategy.open}<Strategy />{/if}
      <!-- Not an #if: its prop would turn null under it as it closes -->
      {#each dock.shell ? [dock.shell] : [] as shell}<SideTerminal {shell} />{/each}
    </div>
    {#if drawerOpen()}<Drawer />{/if}
    </div>
  <QuickPick />
  <BoardsOverview />
  <Toast />
  <Notices />
  <SkillNotice />
  <RecordNotice />
{:else}
  <div class="welcome">
    <span class="mark big"></span>
    <h1>Pretorium</h1>
    <p>An Aurelius workspace</p>
    <button class="open" onclick={pickFolder}><FolderOpen size={16} strokeWidth={1.5} /> Open Folder <kbd>⌘O</kbd></button>
  </div>
{/if}

<style>
  /* Planes: the bar sits on the field; the sidebar island and the work slabs float on it, a gutter apart */
  .app {
    --sidebar-width: 264px;
    display: grid;
    /* sidebar, gutter, board, gutter, drawer: the gutters are tracks so each closes with its own column */
    --drawer-target: 460px;
    --gap-l: var(--gap);
    --gap-r: 0px;
    --drawer-width: 0px;
    grid-template-columns: var(--sidebar-width) var(--gap-l) minmax(0, 1fr) var(--gap-r) var(--drawer-width);
    grid-template-rows: auto minmax(0, 1fr);
    box-sizing: border-box;
    height: 100vh;
    padding: 0 var(--gap) var(--gap);
    transition: grid-template-columns var(--dur-base) var(--ease-standard);
  }
  /* The column animates to 0; the sidebar keeps its width inside so its contents don't reflow while sliding */
  .app.collapsed {
    grid-template-columns: 0 0 minmax(0, 1fr) var(--gap-r) var(--drawer-width);
  }
  .app.drawer-open {
    --gap-r: var(--gap);
    --drawer-width: var(--drawer-target);
  }
  aside {
    grid-column: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    border-radius: var(--r-island);
    transition: opacity var(--dur-base) var(--ease-standard), visibility var(--dur-base);
  }
  aside > * {
    box-sizing: border-box;
    width: var(--sidebar-width);
    flex-shrink: 0;
  }
  .app.collapsed aside {
    opacity: 0;
    visibility: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
    padding: 10px 10px 6px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
    padding: 0 10px 6px;
  }
  .spacer {
    flex: 1;
  }
  /* Segmented control: a recessed track, the active tool a raised chip with a gold tick */
  .modes {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--r-control);
    background: oklch(var(--shadow-tint) / 0.07);
    box-shadow: inset 0 1px 2px oklch(var(--shadow-tint) / 0.1);
  }
  :global(.dark) .modes {
    background: oklch(var(--shadow-tint) / 0.3);
    box-shadow: inset 0 1px 2px oklch(var(--shadow-tint) / 0.4);
  }
  .mode {
    position: relative;
    width: 34px;
  }
  .mode.on {
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
  }
  .mode.on::after {
    content: "";
    position: absolute;
    left: 50%;
    bottom: 3px;
    width: 10px;
    height: 2px;
    margin-left: -5px;
    border-radius: 9999px;
    background: var(--gold);
  }
  .badge {
    position: absolute;
    top: -3px;
    right: -5px;
    min-width: 14px;
    height: 14px;
    padding: 0 3px;
    border-radius: 9999px;
    background: var(--primary);
    color: var(--primary-foreground);
    font-size: 9.5px;
    font-weight: 600;
    line-height: 14px;
    text-align: center;
    box-sizing: border-box;
  }
  /* Agents waiting on you: the same ember as their dots */
  .badge.hot {
    background: oklch(0.7 0.17 50);
    color: white;
  }
  header > .icon-btn.on {
    background: var(--hover);
    color: var(--foreground);
  }
  .ws {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 1;
    min-width: 0;
    height: 34px;
    padding: 0 10px;
    border: 0;
    font-size: 13px;
    font-weight: 500;
  }
  .ws > :global(svg) {
    flex: none;
    color: var(--muted-foreground);
  }
  .ws .names {
    display: grid;
    min-width: 0;
    line-height: 1.25;
  }
  .ws .name,
  .ws .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ws .path {
    font: 10.5px var(--font-mono);
    color: var(--faint);
  }
  /* Unfolded: a column per view (or a row each), a hairline apart */
  .sections {
    display: flex;
    flex: 1;
    min-height: 0;
    overflow-x: auto;
  }
  .sections.rows {
    flex-direction: column;
  }
  /* Columns share what the window can spare, down to a narrow minimum; past that the views scroll */
  section {
    display: flex;
    flex-direction: column;
    flex: 1 1 264px;
    min-width: 200px;
    min-height: 0;
  }
  .sections.rows section {
    flex: 1;
    min-width: 0;
  }
  section + section {
    border-left: 1px solid var(--border);
  }
  .sections.rows section + section {
    border-left: 0;
    border-top: 1px solid var(--border);
  }
  .section-head {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
    min-height: 26px;
    padding: 4px 10px 2px 16px;
  }
  .section-head .label {
    color: var(--muted-foreground);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .tree {
    flex: 1;
    overflow: auto;
    padding: 2px 8px 12px;
  }
  .tree.drop {
    background: var(--gold-soft);
    box-shadow: inset 0 0 0 1px var(--gold-ring);
  }
  .stage {
    grid-column: 3;
    grid-row: 2;
    display: flex;
    gap: var(--gap);
    min-width: 0;
    min-height: 0;
  }
  main {
    flex: 1;
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  main.away {
    display: none;
  }
  .welcome {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100vh;
  }
  .mark.big {
    width: 88px;
    height: 88px;
    filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.35));
  }
  h1 {
    margin: 20px 0 0;
    font-family: var(--font-cinzel);
    font-size: 2rem;
    font-weight: 600;
    letter-spacing: 0.02em;
    background: var(--wordmark-gradient);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  p {
    margin: 6px 0 28px;
    color: var(--muted-foreground);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.16em;
    text-transform: uppercase;
  }
  /* Aurelius Button variant="outline" */
  .open {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 16px;
    border: 1px solid var(--input);
    border-radius: 12px;
    background: var(--chrome);
    -webkit-backdrop-filter: var(--blur-chrome);
    backdrop-filter: var(--blur-chrome);
    box-shadow: var(--sh-chrome);
    font-size: 14px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color var(--dur-quick) var(--ease-standard), transform var(--dur-quick) var(--ease-standard);
  }
  .open:hover {
    background: var(--accent);
  }
  .open:active {
    transform: scale(0.98);
  }
  kbd {
    margin-left: 4px;
    color: var(--muted-foreground);
    font-family: inherit;
    font-size: 12px;
  }
</style>
