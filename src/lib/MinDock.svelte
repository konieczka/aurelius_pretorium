<script lang="ts">
  // Panes not on screen (minimized ones, and in Focus the others too), as chips in the workspace bar. Click one to
  // bring it up, middle-click to close it, right-click for both.
  import { Database, FileText, GitCompare, Globe, NotebookPen, PenTool, SquareTerminal } from "@lucide/svelte";
  import KindTile, { type TileState } from "./KindTile.svelte";
  import { familyOf } from "./layout";
  import { statusOf } from "./fleet";
  import { popupMenu } from "./contextMenu";
  import { app, closeTab, onScreen, restoreTab } from "./state.svelte";
  import { activity, agentProvider, shells } from "./agents.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { tabLabel } from "./Pane.svelte";
  import type { Tab } from "./layout";

  async function menu(e: MouseEvent, t: Tab) {
    e.preventDefault();
    await popupMenu([
      { text: "Restore", action: () => restoreTab(t.id) },
      { text: "Close", action: () => closeTab(t.id) },
    ]);
  }

  // The same tiles as the panes' headers: a server parked here keeps its green badge, an agent its ring.
  function tileOf(t: Tab) {
    const s = t.kind === "term" ? shells.all[t.id] : undefined;
    const agent = s ? s.agent : t.kind === "term" ? t.agent : undefined;
    const family = familyOf(t, agent);
    const state: TileState = family === "agent" ? (s?.agent ? statusOf(s) : "asleep") : s?.job ? "run" : app.dirty[t.id] ? "dirty" : activity[t.id] === "attention" ? "attention" : null;
    return { family, state, agent };
  }

  const parked = $derived.by(() => {
    const shown = new Set(onScreen().map((t) => t.id));
    return app.board.items.filter((t) => !shown.has(t.id));
  });
</script>

{#if parked.length}
  <div class="mindock glass">
    {#each parked as t (t.id)}
      {@const k = tileOf(t)}
      <button title="{app.board.hidden.includes(t.id) ? 'Restore' : 'Show'} {tabLabel(t)}" onclick={() => restoreTab(t.id)} oncontextmenu={(e) => menu(e, t)} onauxclick={(e) => e.button === 1 && closeTab(t.id)}>
        <KindTile family={k.family} state={k.state} size={16}>
          {#if k.family === "agent" && k.agent && agentProvider[k.agent]}<ProviderIcon provider={agentProvider[k.agent]} size={10} />
          {:else if k.family === "process"}<SquareTerminal size={9} strokeWidth={1.75} />
          {:else if k.family === "canvas"}<PenTool size={8} strokeWidth={1.75} />
          {:else if t.kind === "web"}<Globe size={7} strokeWidth={2} />
          {:else if t.kind === "db"}<Database size={7} strokeWidth={2} />
          {:else if t.kind === "diff"}<GitCompare size={7} strokeWidth={2} />
          {:else if t.kind === "file" && (!t.path || /\.(md|markdown)$/i.test(t.path))}<NotebookPen size={7} strokeWidth={2} />
          {:else}<FileText size={7} strokeWidth={2} />{/if}
        </KindTile>
        <span class="name">{tabLabel(t)}</span>
      </button>
    {/each}
  </div>
{/if}

<style>
  .mindock {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 2px;
    min-width: 0;
    height: 34px;
    padding: 0 3px;
    box-sizing: border-box;
    overflow-x: auto;
    border-radius: 13px;
    scrollbar-width: none;
  }
  button {
    display: flex;
    flex: none;
    align-items: center;
    gap: 7px;
    max-width: 180px;
    height: 26px;
    padding: 0 9px;
    border: 0;
    border-radius: 10px;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    white-space: nowrap;
    cursor: pointer;
    transition: background-color var(--dur-quick) var(--ease-standard), color var(--dur-quick) var(--ease-standard);
  }
  button:hover {
    background: var(--hover);
    color: var(--foreground);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
