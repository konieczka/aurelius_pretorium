<script lang="ts">
  import { Brain, ChevronsLeftRight, Gauge, Plug, Settings as SettingsIcon, SlidersHorizontal } from "@lucide/svelte";
  import Usage from "./Usage.svelte";
  import Skills from "./Skills.svelte";
  import Mcp from "./Mcp.svelte";
  import AgentSettings from "./AgentSettings.svelte";
  import Settings from "./Settings.svelte";
  import { usage, toggleUsage } from "./usageView.svelte";
  import { skills, toggleSkills } from "./skillsView.svelte";
  import { mcp, toggleMcp } from "./mcpView.svelte";
  import { agents, toggleAgents } from "./agentsView.svelte";
  import { settings, toggleSettings } from "./settingsView.svelte";
  import { drawer, inDrawer, toggleDrawerWide } from "./drawerView.svelte";
  import { app } from "./state.svelte";

  // Same order and icons as the top bar
  const tabs = [
    { label: "Skills (⇧⌘K)", icon: Brain, s: skills, toggle: toggleSkills },
    { label: "MCP servers (⇧⌘M)", icon: Plug, s: mcp, toggle: toggleMcp },
    { label: "Agents (⇧⌘A)", icon: SlidersHorizontal, s: agents, toggle: toggleAgents },
    { label: "Usage (⇧⌘U)", icon: Gauge, s: usage, toggle: toggleUsage },
    { label: "Settings (⌘,)", icon: SettingsIcon, s: settings, toggle: toggleSettings },
  ];

  // Opening a view, or switching to one by its shortcut, puts the keyboard in the drawer so its ⌘W / ⌘S / Esc work at once
  let el: HTMLElement;
  const current = $derived(tabs.find((t) => t.s.open)?.label);
  $effect(() => {
    current;
    if (!inDrawer()) el.focus({ preventScroll: true });
  });
</script>

<!-- tabindex: focusable, so a click on its bare background also takes the keyboard -->
<aside class="drawer slab" aria-label="Drawer" tabindex="-1" bind:this={el} onpointerdown={() => (app.treeFocused = false)}>
  <div class="head">
    <div class="tabs" role="tablist">
      {#each tabs as t (t.label)}
        <button class="icon-btn tab" class:on={t.s.open} role="tab" aria-selected={t.s.open} aria-label={t.label} title={t.label} onclick={() => !t.s.open && t.toggle()}>
          <t.icon size={14} strokeWidth={1.5} />
        </button>
      {/each}
    </div>
    <span class="spacer"></span>
    <button class="icon-btn" class:on={drawer.wide} aria-pressed={drawer.wide} onclick={toggleDrawerWide} title={drawer.wide ? "Narrow the drawer" : "Widen the drawer"} aria-label="Widen the drawer">
      <ChevronsLeftRight size={14} strokeWidth={1.5} />
    </button>
  </div>
  <div class="body">
    {#if usage.open}<Usage />{:else if skills.open}<Skills />{:else if mcp.open}<Mcp />{:else if agents.open}<AgentSettings />{:else if settings.open}<Settings />{/if}
  </div>
</aside>

<style>
  .drawer {
    grid-column: 5;
    grid-row: 2;
    display: flex;
    flex-direction: column;
    /* Fixed inside the animating column, like the sidebar, so the view doesn't reflow while it slides */
    width: var(--drawer-target);
    min-height: 0;
    outline: none;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
    padding: 10px 10px 0;
  }
  .spacer {
    flex: 1;
  }
  /* The sidebar's segmented control: a recessed track, the open view a raised chip with a gold tick */
  .tabs {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--r-control);
    background: oklch(var(--shadow-tint) / 0.07);
    box-shadow: inset 0 1px 2px oklch(var(--shadow-tint) / 0.1);
  }
  :global(.dark) .tabs {
    background: oklch(var(--shadow-tint) / 0.3);
    box-shadow: inset 0 1px 2px oklch(var(--shadow-tint) / 0.4);
  }
  .tab {
    position: relative;
    width: 34px;
  }
  .icon-btn.on {
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
  }
  .tab.on::after {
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
  .body {
    flex: 1;
    min-height: 0;
    container-type: inline-size;
  }
  /* The views were full pages; in the drawer they keep a slimmer margin */
  .body :global(.page) {
    padding-left: 20px;
    padding-right: 20px;
    padding-top: 14px;
  }
  /* Narrow drawer: the list sits over the selected item instead of beside it */
  @container (max-width: 600px) {
    .body :global(:is(.skills, .mcp, .agents) .body) {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(140px, 38%) minmax(0, 1fr);
      gap: 12px;
    }
  }
</style>
