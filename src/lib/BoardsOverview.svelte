<script lang="ts" module>
  // Every board of every workspace at once (⇧⌘B), over the panes like the quick pick: each drawn as laid out, with the
  // window it's in. Click one to show it here (one in another window: that window comes up; ⌥-click pulls it here),
  // drag a pane onto another board of its workspace to move it there, + for a new board.
  import { app } from "./state.svelte";

  export const overview = $state({ open: false });
  export function toggleOverview() {
    overview.open = !overview.open;
    app.floating = overview.open; // the browser panes (native views, drawn above) step aside
  }
  export const closeOverview = () => overview.open && toggleOverview();
</script>

<script lang="ts">
  import { Plus } from "@lucide/svelte";
  import * as L from "./layout";
  import { activity, shells } from "./agents.svelte";
  import { tabLabel } from "./Pane.svelte";
  import { boardPlace, createBoard, folderOf, layoutOf, moveTabBetween, openBoard, ws } from "./workspaces.svelte";

  const W = 200, H = 116, GAP = 3;
  let version = $state(0); // bumped after a move: layouts read from storage aren't reactive

  // This window's workspaces first, in tab order, then the rest
  const order = $derived([...ws.open.map((id) => ws.all.find((m) => m.id === id)!).filter(Boolean), ...ws.all.filter((m) => !ws.open.includes(m.id))]);

  /** Board `id`'s panes as rects, as it's laid out (the on-screen ones), with their tabs. */
  function draw(id: string) {
    void version, void shells.polled, void app.board.items.length;
    const held = layoutOf(id);
    const tabs = held?.board.items ?? [];
    if (!held || !tabs.length) return { rects: [], hidden: 0 };
    const on = L.visible(held.board, held.focused).map((t) => t.id);
    const tree = held.board.preset === "custom" ? (held.board.tree ?? L.treeOf(held.board, on)) : L.treeOf(held.board, on);
    const { rects } = L.layoutTree(tree, W, H, GAP);
    return {
      rects: Object.entries(rects).flatMap(([tid, r]) => {
        const t = tabs.find((t) => t.id === tid);
        return t ? [{ ...r, tab: t, act: activity[t.id] ?? "" }] : [];
      }),
      hidden: tabs.length - on.length,
    };
  }

  function pick(e: MouseEvent, id: string) {
    openBoard(id, e.altKey);
    closeOverview();
  }

  let dragging = $state<{ tab: string; from: string; ws: string } | null>(null);
  /** Whether the pane being dragged can be dropped on board `id` of workspace `wsId`: another board of its workspace,
   * not in another window. */
  const droppable = (wsId: string, id: string) => !!dragging && dragging.ws === wsId && dragging.from !== id && !boardPlace(id).owner;
  let over = $state("");
  function drop(e: DragEvent, to: string) {
    e.preventDefault();
    if (dragging && dragging.from !== to) moveTabBetween(dragging.tab, dragging.from, to); // checks the workspace too
    dragging = null;
    over = "";
    version++;
  }

  let box = $state<HTMLDivElement>();
  $effect(() => void (overview.open && setTimeout(() => box?.querySelector<HTMLElement>(".thumb.shown")?.focus())));
</script>

<svelte:window onkeydown={(e) => overview.open && e.key === "Escape" && (e.preventDefault(), closeOverview())} />

{#if overview.open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={(e) => e.target === e.currentTarget && closeOverview()}>
    <div class="sheet" bind:this={box} role="dialog" aria-label="Boards">
      <div class="head"><b>Boards</b><span>Click to show · ⌥-click to bring one here from another window · drag a pane onto another board of its workspace to move it</span></div>
      {#each order as m (m.id)}
        <section>
          <h3>{m.name}<span>{folderOf(m.id).replace(/^\/Users\/[^/]+/, "~")}</span></h3>
          <div class="row">
            {#each m.boards as b (b.id)}
              {@const d = draw(b.id)}
              {@const w = boardPlace(b.id)}
              <button
                class="thumb"
                class:shown={b.id === ws.board[ws.active]}
                class:away={!!w.owner}
                class:over={over === b.id && droppable(m.id, b.id)}
                onclick={(e) => pick(e, b.id)}
                ondragover={(e) => droppable(m.id, b.id) && (e.preventDefault(), (over = b.id))}
                ondragleave={() => over === b.id && (over = "")}
                ondrop={(e) => drop(e, b.id)}
                title={w.owner ? `${b.name}: in ${w.text}. Click to go there, ⌥-click to bring it here` : b.name}
              >
                <span class="mini" style:width="{W}px" style:height="{H}px">
                  {#each d.rects as r (r.tab.id)}
                    <span
                      class="pane {r.act}"
                      draggable={!w.owner}
                      ondragstart={(e) => ((dragging = { tab: r.tab.id, from: b.id, ws: m.id }), e.dataTransfer?.setData("text/plain", r.tab.id))}
                      ondragend={() => ((dragging = null), (over = ""))}
                      style:left="{r.x}px" style:top="{r.y}px" style:width="{r.w}px" style:height="{r.h}px"
                      title={tabLabel(r.tab)}
                    ><span class="lbl">{tabLabel(r.tab)}</span></span>
                  {/each}
                  {#if !d.rects.length}<span class="empty">No panes</span>{/if}
                </span>
                <span class="cap">
                  <span class="name">{b.name}</span>
                  <span class="where" class:here={w.here}>{w.text}{d.hidden ? ` · ${d.hidden} minimized` : ""}</span>
                </span>
              </button>
            {/each}
            <button class="thumb add" onclick={() => (createBoard(m.id), closeOverview())} title="New board in {m.name}" aria-label="New board in {m.name}">
              <Plus size={18} strokeWidth={1.5} />
            </button>
          </div>
        </section>
      {/each}
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: start center;
    padding: 72px 24px 24px;
    background: var(--scrim);
    backdrop-filter: blur(6px);
  }
  .sheet {
    width: min(1100px, 100%);
    max-height: calc(100vh - 110px);
    overflow: auto;
    padding: 16px 18px 20px;
    border: 1px solid var(--border);
    border-radius: var(--r-float);
    background: var(--popover);
    backdrop-filter: var(--blur-float);
    box-shadow: var(--sh-float, 0 24px 60px -20px oklch(0 0 0 / 35%));
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin-bottom: 8px;
    font-size: 13px;
  }
  .head span {
    color: var(--muted-foreground);
    font-size: 12px;
  }
  section {
    padding: 10px 0 4px;
  }
  h3 {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 0 0 8px;
    font-size: 12.5px;
    font-weight: 600;
  }
  h3 span {
    color: var(--faint);
    font-weight: 400;
    font-family: var(--font-mono);
    font-size: 11px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }
  .thumb {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--card);
    color: var(--foreground);
    font: inherit;
    text-align: left;
    cursor: default;
  }
  .thumb:hover {
    border-color: var(--border-strong);
  }
  .thumb:focus-visible,
  .thumb.shown {
    border-color: var(--gold);
    box-shadow: 0 0 0 1px var(--gold);
    outline: none;
  }
  .thumb.away {
    border-style: dashed;
  }
  .thumb.over {
    border-color: var(--gold);
    background: var(--gold-soft);
  }
  .mini {
    position: relative;
    display: block;
    border-radius: 7px;
    background: var(--hover);
  }
  .pane {
    position: absolute;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--surface);
  }
  .pane[draggable="true"] {
    cursor: grab;
  }
  .pane.busy::after,
  .pane.attention::after {
    content: "";
    position: absolute;
    top: 4px;
    right: 4px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--gold);
  }
  .pane.attention::after {
    background: oklch(0.7 0.17 50);
  }
  .lbl {
    display: block;
    padding: 3px 5px;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 9.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--faint);
    font-size: 11px;
  }
  .cap {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 0 2px;
    font-size: 12px;
  }
  .name {
    overflow: hidden;
    font-weight: 500;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .where {
    flex: none;
    color: var(--faint);
    font-family: var(--font-mono);
    font-size: 10.5px;
  }
  .where.here {
    color: var(--gold);
  }
  .add {
    display: grid;
    place-items: center;
    width: 56px;
    border-style: dashed;
    background: none;
    color: var(--faint);
  }
</style>
