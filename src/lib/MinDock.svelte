<script lang="ts">
  // Panes not on screen (minimized ones, and in Focus the others too), as chips in the workspace bar. Click one to
  // bring it up, middle-click to close it, right-click for both.
  import { FileText, Globe, SquareTerminal } from "@lucide/svelte";
  import { popupMenu } from "./contextMenu";
  import { app, closeTab, onScreen, restoreTab } from "./state.svelte";
  import { activity, agentProvider } from "./agents.svelte";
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

  const parked = $derived.by(() => {
    const shown = new Set(onScreen().map((t) => t.id));
    return app.board.items.filter((t) => !shown.has(t.id));
  });
</script>

{#if parked.length}
  <div class="mindock glass">
    {#each parked as t (t.id)}
      <button title="{app.board.hidden.includes(t.id) ? 'Restore' : 'Show'} {tabLabel(t)}" onclick={() => restoreTab(t.id)} oncontextmenu={(e) => menu(e, t)} onauxclick={(e) => e.button === 1 && closeTab(t.id)}>
        {#if t.kind === "term" && t.agent && agentProvider[t.agent]}
          <span class="agent" class:working={activity[t.id] === "busy"}><ProviderIcon provider={agentProvider[t.agent]} size={12} /></span>
        {:else if t.kind === "term"}<SquareTerminal size={12} strokeWidth={1.5} />
        {:else if t.kind === "web"}<Globe size={12} strokeWidth={1.5} />
        {:else}<FileText size={12} strokeWidth={1.5} />{/if}
        <span class="name">{tabLabel(t)}</span>
        {#if activity[t.id] === "attention"}<span class="attention" title="Needs your attention"></span>{/if}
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
    gap: 5px;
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
</style>
