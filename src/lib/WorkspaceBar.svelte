<script lang="ts">
  import MinDock from "./MinDock.svelte";
  import { GitPullRequest, Bell, BellOff, Brain, Flame, Gauge, Monitor, Moon, Plug, Sun, PanelLeft, PanelLeftClose, Plus, ChevronDown, Settings, SlidersHorizontal, Swords, X } from "@lucide/svelte";
  import { PALETTES, setMode, theme, type Mode, type Palette } from "./theme.svelte";
  import { paletteName } from "./palette";
  import { settings, toggleSettings } from "./settingsView.svelte";
  import { awake, toggleStayAwake } from "./stayAwake.svelte";
  import { cues, toggleSoundCues } from "./soundCues.svelte";
  import { toggleUsage, usage } from "./usageView.svelte";
  import { skills, toggleSkills } from "./skillsView.svelte";
  import { mcp, toggleMcp } from "./mcpView.svelte";
  import { agents, toggleAgents } from "./agentsView.svelte";
  import { toggleWar, war } from "./warView.svelte";
  import { forum, toggleForum } from "./forumView.svelte";
  import { activity, shells } from "./agents.svelte";
  import { app, toggleSidebar } from "./state.svelte";
  import LayoutPicker from "./LayoutPicker.svelte";
  import { pick } from "./QuickPick.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { cursorPosition, getCurrentWindow } from "@tauri-apps/api/window";
  import { zoomLevel } from "./zoom";
  import {
    activate, closeWorkspace, deleteWorkspace, folderOf, openFolder, pickFolder, moveWorkspace, tearOut, nameOf, openHere, openInNewWindow, windowsOf, paletteOf, renameWorkspace, setWorkspacePalette, tabsIn, ws,
    boardName, boardsOf, canDetach, windowNumber as winNumber, createBoard, deleteBoard, moveBoard, openBoard, ownerWindow, renameBoard, tabsOn,
  } from "./workspaces.svelte";

  let editing = $state(""); // workspace id being renamed
  let editingBoard = $state(""); // board id being renamed

  // Background workspaces' agents: a dot on their tab while one needs you, or works. Re-read every poll: tabs move
  // between workspaces without telling us.
  const wsActivity = $derived.by(() => {
    void shells.polled;
    return Object.fromEntries(
      ws.open.map((id) => {
        const a = tabsIn(id).map((t) => activity[t.id]);
        return [id, a.includes("attention") ? "attention" : a.includes("busy") ? "busy" : ""];
      }),
    );
  });

  // The active workspace's boards: a dot on each one not shown while an agent there needs you, or works; and the
  // window that has it, if another one does (numbered by label, "main" being 1).
  const boards = $derived(ws.active ? boardsOf(ws.active) : []);
  const boardInfo = $derived.by(() => {
    void shells.polled;
    void ws.board[ws.active];
    return Object.fromEntries(
      boards.map((b) => {
        const a = tabsOn(b.id).map((t) => activity[t.id]);
        return [b.id, { act: a.includes("attention") ? "attention" : a.includes("busy") ? "busy" : "", owner: ownerWindow(b.id) }];
      }),
    );
  });
  const MANY = 5; // more boards than this: only the one shown, the rest in a menu

  async function addBoard() {
    const v = await pick("New board", [
      { label: "Empty", detail: "One terminal in the workspace folder", value: "empty" },
      { label: "Same layout", detail: "The panes of this board again, with fresh terminals", value: "same" },
    ]);
    if (v === "empty" || v === "same") createBoard(ws.active, v);
  }

  async function boardMenu(board: string) {
    const v = await pick(boardName(board), [
      { label: "Rename", value: "rename" },
      ...(canDetach(ws.active, board) ? [{ label: "Open in New Window", value: "window" }] : []),
      ...(boards.length > 1 ? [{ label: "Delete…", value: "delete" }] : []),
    ]);
    if (v === "rename") editingBoard = board;
    else if (v === "window") openInNewWindow(ws.active, board);
    else if (v === "delete") removeBoard(board);
  }

  /** Delete a board: its panes go to another board, or are closed. */
  async function removeBoard(board: string) {
    if (!tabsOn(board).length) return deleteBoard(board);
    const n = tabsOn(board).length;
    const v = await pick(`Delete “${boardName(board)}”: its ${n === 1 ? "pane" : `${n} panes`}`, [
      ...boards.filter((b) => b.id !== board).map((b) => ({ label: `Move to ${b.name}`, value: b.id })),
      { label: n === 1 ? "Close it" : "Close them", detail: "Their terminals stop", value: "\0close" },
    ]);
    if (v) deleteBoard(board, v === "\0close" ? undefined : v);
  }

  async function allBoards() {
    const v = await pick(nameOf(ws.active), boards.map((b) => ({ label: b.name, value: b.id, hint: b.id === ws.board[ws.active] ? "Shown" : boardInfo[b.id]?.owner ? `Window ${winNumber(boardInfo[b.id].owner)}` : undefined })));
    if (v) openBoard(v);
  }

  function finishBoardRename(board: string, value: string) {
    if (editingBoard !== board) return;
    editingBoard = "";
    renameBoard(board, value);
  }

  // Light, dark, or following macOS: one click to the next (Settings has all three side by side).
  const modes: Record<Mode, { label: string; icon: typeof Sun }> = { light: { label: "Light", icon: Sun }, dark: { label: "Dark", icon: Moon }, system: { label: "System", icon: Monitor } };
  const nextMode: Record<Mode, Mode> = { light: "dark", dark: "system", system: "light" };
  const cycleTheme = () => setMode(nextMode[theme.mode]);
  const ThemeIcon = $derived(modes[theme.mode].icon);

  async function paletteMenu(id: string) {
    const own = paletteOf(id);
    const v = await pick(`Palette for “${nameOf(id)}”`, [
      { label: "Use global palette", detail: paletteName(theme.globalPalette), value: "__global", hint: own === undefined ? "Current" : undefined },
      ...PALETTES.map((p) => ({ label: p.name, detail: p.blurb, value: p.id, hint: own === p.id ? "Current" : undefined })),
    ]);
    if (v === null) return;
    setWorkspacePalette(id, v === "__global" ? null : (v as Palette));
  }

  async function menu(id: string) {
    const own = paletteOf(id);
    const v = await pick(nameOf(id), [
      { label: "Rename", value: "rename" },
      { label: "Palette…", detail: own ? paletteName(own) : `Global · ${paletteName(theme.globalPalette)}`, value: "palette" },
      ...(canDetach(id) ? [{ label: "Open in New Window", value: "window" }] : []),
      ...(ws.open.length > 1 ? [{ label: "Close", value: "close" }] : []),
      { label: "Delete…", value: "delete" },
    ]);
    if (v === "rename") editing = id;
    else if (v === "palette") paletteMenu(id);
    else if (v === "window") openInNewWindow(id);
    else if (v === "close") closeWorkspace(id);
    else if (v === "delete") deleteWorkspace(id);
  }

  // Closed workspaces can be deleted from here (open ones from their tab's menu).
  async function add() {
    const v = await pick("Open a folder as a workspace, or reopen one", [
      { label: "+ Open folder…", hint: "⌘O", value: "\0new" },
      ...app.recent.filter((r) => !ws.all.some((m) => folderOf(m.id) === r)).map((r) => ({ label: r.slice(r.lastIndexOf("/") + 1), detail: r, value: "\0dir" + r })),
      ...ws.all
        .filter((m) => !ws.open.includes(m.id))
        .map((m) => {
          const elsewhere = windowsOf(m.id).length > 0;
          return { label: m.name, detail: elsewhere ? "Also open in another window: opens a board it doesn't show" : undefined, value: m.id, removable: !elsewhere && "Delete workspace" };
        }),
    ], deleteWorkspace);
    if (v === "\0new") pickFolder();
    else if (v?.startsWith("\0dir")) openFolder(v.slice(4));
    else if (v) openHere(v);
  }

  function finishRename(id: string, value: string) {
    if (editing !== id) return;
    editing = "";
    renameWorkspace(id, value);
  }

  // Tab drag without HTML5 drag-and-drop (it reports nothing until the drop): along the bar, pointer moves reorder.
  // Leaving the bar is detected from the OS cursor, since the webview gets no events past its edge (e.g. over the
  // title bar); then the tab tears off into its own window, which follows the cursor (Chrome-style).
  const win = getCurrentWindow();
  let bar: HTMLDivElement;
  let press: { id: string; board?: string; grabX: number; x: number; at: number; moved: boolean } | null = null;
  // Thresholds that keep a slightly sloppy click a click: a drag only reorders after REORDER px, and tears off only
  // once the cursor is TEAR px past the bar (above it that's past the title bar) and the tab was held HOLD ms.
  const REORDER = 6, TEAR = 48, HOLD = 150;

  function down(e: PointerEvent, id: string) {
    if (e.button !== 0 || editing === id || (e.target as Element).closest("button")) return;
    activate(id);
    const grabX = e.clientX - (e.currentTarget as HTMLElement).getBoundingClientRect().left;
    const p = (press = { id, grabX, x: e.clientX, at: performance.now(), moved: false });
    bar.setPointerCapture(e.pointerId);
    watch(p);
  }

  /** A board's pill: shown here on press (⌥: pulled over from the window that has it), then dragged like a tab. */
  // A second press soon after on the same pill renames it: the pointer capture below sends dblclick to the bar instead.
  let lastPress = { board: "", at: 0 };
  function downBoard(e: PointerEvent, board: string) {
    if (e.button !== 0 || editingBoard === board) return;
    e.stopPropagation();
    const away = !!boardInfo[board]?.owner;
    const again = lastPress.board === board && performance.now() - lastPress.at < 400;
    lastPress = { board, at: performance.now() };
    if (again && !away) return void setTimeout(() => (editingBoard = board)); // after the press, which focuses the tab
    openBoard(board, e.altKey);
    if (away) return; // in another window: not ours to drag
    const grabX = e.clientX - (e.currentTarget as HTMLElement).getBoundingClientRect().left;
    const p = (press = { id: ws.active, board, grabX, x: e.clientX, at: performance.now(), moved: false });
    bar.setPointerCapture(e.pointerId);
    watch(p);
  }

  function move(e: PointerEvent) {
    if (!press || !(press.moved ||= Math.abs(e.clientX - press.x) > REORDER)) return;
    const b = bar.getBoundingClientRect();
    const at = document.elementFromPoint(e.clientX, b.top + b.height / 2);
    if (press.board) {
      const over = at?.closest<HTMLElement>("[data-board]")?.dataset.board;
      if (over) moveBoard(press.id, press.board, over);
      return;
    }
    const over = at?.closest<HTMLElement>("[data-ws]")?.dataset.ws;
    if (over) moveWorkspace(press.id, over);
  }

  async function watch(p: NonNullable<typeof press>) {
    const [scale, inner, size] = await Promise.all([win.scaleFactor(), win.innerPosition(), win.innerSize()]);
    const zoom = zoomLevel();
    const px = zoom * scale; // CSS px -> physical px
    const b = bar.getBoundingClientRect();
    while (press === p) {
      const [c, held] = await Promise.all([cursorPosition(), invoke<boolean>("mouse_down")]);
      if (press !== p) return;
      if (!held) return void (press = null); // released (maybe outside the window, where we'd get no pointerup)
      const [x, y] = [(c.x - inner.x) / px, (c.y - inner.y) / px]; // cursor in this page's CSS px
      const off = y < b.top - TEAR || y > b.bottom + TEAR || x < -TEAR || x > size.width / px + TEAR;
      if (off && performance.now() - p.at > HOLD) {
        press = null;
        // Only workspace: the window keeps its place under the cursor. Else the cursor holds the new window's (first) tab.
        const solo = !canDetach(p.id, p.board ?? ws.board[p.id]);
        tearOut(p.id, solo ? { x: x * zoom, y: y * zoom } : { x: (6 + p.grabX) * zoom, y: (b.height / 2) * zoom }, p.board);
        return;
      }
      await new Promise(requestAnimationFrame);
    }
  }

  const up = () => (press = null);

  // The bar is the title bar (overlay style): it leaves room for the traffic lights, except in full screen where
  // macOS hides them.
  let fullscreen = $state(false);
  $effect(() => {
    const check = () => win.isFullscreen().then((f) => (fullscreen = f), () => {});
    check();
    const off = win.onResized(check);
    return () => void off.then((f) => f());
  });

  const focus = (el: HTMLInputElement) => (el.focus(), el.select());
  /** A click on the bare bar (not a tab or tool) lets go of the focused pane. */
  function unfocus(e: PointerEvent) {
    if (!(e.target as HTMLElement).hasAttribute("data-tauri-drag-region")) return;
    app.focused = "";
    (document.activeElement as HTMLElement | null)?.blur();
  }
</script>

<!-- Plane 0: drawn straight on the field. Bare field (data-tauri-drag-region, which doesn't reach children) drags the
     window; the workspace tabs and the tools sit in glass capsules. -->
<div class="bar" class:merging={ws.incoming} class:fullscreen data-tauri-drag-region role="tablist" tabindex="-1" bind:this={bar} onpointerdown={unfocus} onpointermove={move} onpointerup={up} onlostpointercapture={up}>
  <!-- Always here, before the logo, so toggling the sidebar doesn't shift the tabs -->
  <button
    class="icon-btn"
    onclick={toggleSidebar}
    title="{app.sidebarOpen ? 'Hide' : 'Show'} sidebar (⌘B)"
    aria-label="{app.sidebarOpen ? 'Hide' : 'Show'} sidebar"
  >
    {#if app.sidebarOpen}<PanelLeftClose size={14} strokeWidth={1.5} />{:else}<PanelLeft size={14} strokeWidth={1.5} />{/if}
  </button>
  <span class="mark" data-tauri-drag-region></span>
  <span class="wordmark" data-tauri-drag-region>Pretorium</span>
  <div class="wss glass">
  {#each ws.open as id (id)}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      class="ws"
      class:active={id === ws.active}
      role="tab"
      tabindex="0"
      aria-selected={id === ws.active}
      data-ws={id}
      title="{nameOf(id)}: double-click to rename, right-click for more, drag out for a new window"
      onpointerdown={(e) => down(e, id)}
      ondblclick={() => (editing = id)}
      oncontextmenu={(e) => (e.preventDefault(), menu(id))}
      onauxclick={(e) => e.button === 1 && closeWorkspace(id)}
    >
      {#if editing === id}
        <input
          value={nameOf(id)}
          use:focus
          onblur={(e) => finishRename(id, e.currentTarget.value)}
          onkeydown={(e) => {
            if (e.key === "Enter") finishRename(id, e.currentTarget.value);
            else if (e.key === "Escape") editing = "";
          }}
        />
      {:else}
        {#if id !== ws.active && paletteOf(id)}<span class="ws-dot" data-palette={paletteOf(id)} title="Palette: {paletteName(paletteOf(id)!)}" aria-hidden="true"></span>{/if}
        <span class="name">{nameOf(id)}</span>
        {#if id !== ws.active && boardsOf(id).length > 1}<span class="sub">{boardName(ws.board[id])}</span>{/if}
      {/if}
      {#if id === ws.active && editing !== id}
        <span class="boards" class:single={boards.length < 2}>
          {#if boards.length > 1}
            {#each boards.length > MANY ? boards.filter((b) => b.id === ws.board[id]) : boards as b (b.id)}
              {@const info = boardInfo[b.id]}
              {#if editingBoard === b.id}
                <input
                  value={b.name}
                  use:focus
                  onblur={(e) => finishBoardRename(b.id, e.currentTarget.value)}
                  onkeydown={(e) => {
                    if (e.key === "Enter") finishBoardRename(b.id, e.currentTarget.value);
                    else if (e.key === "Escape") editingBoard = "";
                  }}
                />
              {:else}
                <button
                  class="bd"
                  class:on={b.id === ws.board[id]}
                  class:away={!!info?.owner}
                  data-board={b.id}
                  title={info?.owner ? `${b.name}: open in Window ${winNumber(info.owner)}. Click to go there, ⌥-click to bring it here` : `${b.name}: double-click to rename, right-click for more, drag out for a new window`}
                  onpointerdown={(e) => downBoard(e, b.id)}
                  oncontextmenu={(e) => (e.preventDefault(), e.stopPropagation(), boardMenu(b.id))}
                >
                  {#if b.id !== ws.board[id] && info?.act === "attention"}<span class="attention" title="An agent here needs your attention"></span>
                  {:else if b.id !== ws.board[id] && info?.act === "busy"}<span class="working" title="Agents working"></span>{/if}
                  <span class="name">{b.name}</span>
                  {#if info?.owner}<span class="wn">{winNumber(info.owner)}</span>{/if}
                </button>
              {/if}
            {/each}
            {#if boards.length > MANY}
              <button class="icon-btn bd-more" onclick={(e) => (e.stopPropagation(), allBoards())} title="All {boards.length} boards" aria-label="All boards"><ChevronDown size={12} strokeWidth={1.5} /></button>
            {/if}
          {/if}
          <button class="icon-btn bd-add" onclick={(e) => (e.stopPropagation(), addBoard())} title="New board (⌥⌘N)" aria-label="New board"><Plus size={12} strokeWidth={1.5} /></button>
        </span>
      {/if}
      {#if id !== ws.active && wsActivity[id] === "attention"}<span class="attention" title="An agent here needs your attention"></span>
      {:else if id !== ws.active && wsActivity[id] === "busy"}<span class="working" title="Agents working"></span>{/if}
      {#if ws.open.length > 1}
        <button class="icon-btn x" onclick={(e) => (e.stopPropagation(), closeWorkspace(id))} aria-label="Close workspace"><X size={12} strokeWidth={1.5} /></button>
      {/if}
    </div>
  {/each}
  {#if ws.incoming}<div class="ws ghost"><span class="name">{nameOf(ws.incoming)}</span></div>{/if}
  <button class="icon-btn" onclick={add} title="New workspace, or open one"><Plus size={14} strokeWidth={1.5} /></button>
  </div>
  <span class="drag" data-tauri-drag-region></span>
  <MinDock />
  <div class="dock glass">
  <LayoutPicker />
  <button class="icon-btn" onclick={cycleTheme} title="Theme: {modes[theme.mode].label} (next: {modes[nextMode[theme.mode]].label})" aria-label="Theme: {modes[theme.mode].label}">
    <ThemeIcon size={14} strokeWidth={1.5} />
  </button>
  <button
    class="icon-btn view"
    class:on={war.open}
    onclick={toggleWar}
    title="War Table: every project's agents and servers on one canvas (⇧⌘Y)"
    aria-label="War Table"
    aria-pressed={war.open}
  >
    <Swords size={14} strokeWidth={1.5} />
  </button>
  <button class="icon-btn view" class:on={forum.open} onclick={toggleForum} title="Forum: this project's tasks and reviews" aria-label="Forum" aria-pressed={forum.open}>
    <GitPullRequest size={14} strokeWidth={1.5} />
  </button>
  <span class="sep"></span>
  <button
    class="icon-btn view"
    class:on={skills.open}
    onclick={toggleSkills}
    title="Skills (⇧⌘K)"
    aria-label="Skills"
    aria-pressed={skills.open}
  >
    <Brain size={14} strokeWidth={1.5} />
  </button>
  <button
    class="icon-btn view"
    class:on={mcp.open}
    onclick={toggleMcp}
    title="MCP servers (⇧⌘M)"
    aria-label="MCP servers"
    aria-pressed={mcp.open}
  >
    <Plug size={14} strokeWidth={1.5} />
  </button>
  <button
    class="icon-btn view"
    class:on={agents.open}
    onclick={toggleAgents}
    title="Agents (⇧⌘A)"
    aria-label="Agents"
    aria-pressed={agents.open}
  >
    <SlidersHorizontal size={14} strokeWidth={1.5} />
  </button>
  <button
    class="icon-btn view"
    class:on={usage.open}
    onclick={toggleUsage}
    title="Usage (⇧⌘U)"
    aria-label="Usage"
    aria-pressed={usage.open}
  >
    <Gauge size={14} strokeWidth={1.5} />
  </button>
  <span class="sep"></span>
  <button
    class="icon-btn awake"
    class:on={awake.on}
    onclick={toggleStayAwake}
    title="Stay Awake: {awake.on ? 'on' : 'off'}"
    aria-label="Stay Awake"
    aria-pressed={awake.on}
  >
    <Flame size={14} strokeWidth={1.5} />
  </button>
  <button
    class="icon-btn cues"
    class:on={cues.on}
    onclick={toggleSoundCues}
    title="Sound Cues: {cues.on ? 'on' : 'off'} (a sound when an agent off screen asks something or finishes)"
    aria-label="Sound Cues"
    aria-pressed={cues.on}
  >
    {#if cues.on}<Bell size={14} strokeWidth={1.5} />{:else}<BellOff size={14} strokeWidth={1.5} />{/if}
  </button>
  <button
    class="icon-btn view"
    class:on={settings.open}
    onclick={toggleSettings}
    title="Settings (⌘,)"
    aria-label="Settings"
    aria-pressed={settings.open}
  >
    <Settings size={14} strokeWidth={1.5} />
  </button>
  </div>
</div>

<style>
  .bar {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 44px;
    /* Room for the traffic lights (trafficLightPosition in tauri.conf.json / newWindow) */
    padding: 0 0 0 78px;
    margin: 0 calc(-1 * var(--gap));
    padding-right: var(--gap);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .bar.fullscreen {
    padding-left: var(--gap);
  }
  /* Another window's workspace is dragged over this bar: release merges it in, where the ghost tab is */
  .bar.merging .wss {
    background: var(--gold-soft);
    box-shadow: var(--sh-chrome), inset 0 0 0 1px var(--gold-ring);
  }
  .ghost {
    border: 1px dashed var(--gold-ring);
    color: var(--foreground);
    animation: ghost-in var(--dur-quick, 120ms) var(--ease-standard, ease-out);
  }
  @keyframes ghost-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  .bar > .mark {
    width: 19px;
    height: 19px;
    margin-left: 4px;
  }
  .wordmark {
    margin: 0 8px 0 2px;
    font-family: var(--font-cinzel);
    font-size: 12.5px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted-foreground);
    white-space: nowrap;
  }
  /* Glass capsules: workspace tabs on the left, tools on the right */
  .wss,
  .dock {
    display: flex;
    align-items: center;
    flex: none;
    gap: 2px;
    height: 34px;
    padding: 0 3px;
    box-sizing: border-box;
    border-radius: 13px;
  }
  .wss .icon-btn,
  .dock .icon-btn {
    width: 28px;
    height: 28px;
  }
  .drag {
    flex: 1;
    align-self: stretch;
    min-width: 24px;
  }
  .sep {
    flex: none;
    width: 1px;
    height: 16px;
    margin: 0 3px;
    background: var(--chrome-edge);
  }
  :global(:root:not(.dark)) .sep {
    background: oklch(var(--shadow-tint) / 0.12);
  }
  .view.on {
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
  }
  /* Lit while keeping the Mac awake: an amber flame with a slow, soft pulse */
  .awake {
    --ember: oklch(0.68 0.18 52);
    --ember-glow: oklch(0.72 0.19 50 / 40%);
  }
  :global(.dark) .awake {
    --ember: oklch(0.8 0.16 62);
    --ember-glow: oklch(0.78 0.18 55 / 45%);
  }
  .awake.on {
    color: var(--ember);
  }
  .awake.on :global(svg) {
    fill: color-mix(in oklch, var(--ember) 35%, transparent);
    filter: drop-shadow(0 0 3px var(--ember-glow));
    animation: glow 3s ease-in-out infinite;
  }
  /* Only brightness breathes; the shape stays put. Opacity alone: the compositor runs it, while an animated fill or
     filter has the page repaint every frame for as long as Stay Awake is on */
  @keyframes glow {
    0%,
    100% {
      opacity: 0.7;
    }
    50% {
      opacity: 1;
    }
  }
  /* The global reduced-motion rule shortens animations to 1ms, which would make an infinite one strobe */
  @media (prefers-reduced-motion: reduce) {
    .awake.on :global(svg) {
      animation: none;
      filter: drop-shadow(0 0 3px var(--ember-glow));
    }
  }
  /* Lit while sounds play: a gold bell (off shows the struck-through one, dimmed like any idle tool) */
  .cues.on {
    color: var(--gold);
  }
  .ws {
    position: relative;
    display: flex;
    align-items: center;
    gap: 7px;
    max-width: 220px;
    height: 28px;
    box-sizing: border-box;
    padding: 0 4px 0 12px;
    border-radius: var(--r-control);
    color: var(--muted-foreground);
    font-size: 12.5px;
    cursor: default;
    transition: color var(--dur-quick) var(--ease-standard), background-color var(--dur-quick) var(--ease-standard);
  }
  .ws:hover {
    background: var(--hover);
    color: var(--foreground);
  }
  /* The active workspace is a raised chip with a gold lamp */
  .ws.active {
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
  }
  .ws.active::before {
    content: "";
    flex: none;
    width: 5px;
    height: 5px;
    margin-left: -2px;
    border-radius: 9999px;
    background: var(--gold);
    box-shadow: 0 0 8px var(--gold);
  }
  /* Only workspace: no close button, so keep the right padding even */
  .ws:not(:has(.x)) {
    padding-right: 12px;
  }
  /* A workspace with its own palette: a dot in that palette's accent colour */
  .ws-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: var(--gold);
    box-shadow: 0 0 6px color-mix(in oklch, var(--gold) 60%, transparent);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  input {
    width: 140px;
    padding: 1px 4px;
    border: 1px solid var(--gold-ring);
    border-radius: 6px;
    background: var(--background);
    color: var(--foreground);
    font: inherit;
  }
  /* Same marks as the pane tabs: an ember dot when an agent needs you; a gold one breathing while they work */
  .attention,
  .working {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 9999px;
  }
  .attention {
    background: oklch(0.7 0.17 50);
    box-shadow: 0 0 0 2px oklch(0.7 0.17 50 / 25%);
  }
  .working {
    background: var(--gold);
    animation: pulse 2.4s ease-in-out infinite;
  }
  @keyframes pulse {
    0%,
    100% {
      opacity: 0.35;
      transform: scale(0.8);
    }
    50% {
      opacity: 1;
      transform: scale(1.1);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .working {
      animation: none;
    }
  }
  /* An inactive workspace's board, after its name */
  .sub {
    color: var(--faint);
    white-space: nowrap;
  }
  /* The active workspace's boards: a segment inside its chip */
  .ws.active:has(.boards:not(.single)) {
    max-width: none;
  }
  .boards {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
  }
  .boards:not(.single) {
    margin-left: 2px;
    padding-left: 6px;
    border-left: 1px solid var(--border);
  }
  .bd {
    display: flex;
    align-items: center;
    gap: 5px;
    max-width: 140px;
    height: 20px;
    padding: 0 7px;
    border: 1px solid transparent;
    border-radius: var(--r-chip);
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    cursor: default;
  }
  .bd:hover {
    background: var(--hover);
    color: var(--foreground);
  }
  /* The board shown: gold, as the selection is everywhere */
  .bd.on {
    background: var(--gold-soft);
    border-color: color-mix(in oklch, var(--gold) 45%, transparent);
    color: var(--foreground);
  }
  /* In another window: dashed, with that window's number */
  .bd.away {
    border-style: dashed;
    border-color: var(--border-strong);
    color: var(--faint);
  }
  .wn {
    padding: 1px 3px;
    border-radius: 3px;
    background: var(--foreground);
    color: var(--surface);
    font: 500 9.5px/1 var(--font-mono);
  }
  .bd-add,
  .bd-more {
    width: 20px !important;
    height: 20px !important;
    border-radius: 6px;
  }
  /* One board: the + only shows on hover, so a workspace that never uses boards looks as before */
  .boards.single .bd-add {
    opacity: 0;
  }
  .ws:hover .boards.single .bd-add,
  .bd-add:focus-visible {
    opacity: 1;
  }
  .boards input {
    width: 100px;
  }
  .x {
    width: 20px !important;
    height: 20px !important;
    border-radius: 6px;
    opacity: 0;
  }
  .ws:hover .x,
  .ws.active .x {
    opacity: 1;
  }
</style>
