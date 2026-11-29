<script lang="ts">
  // The workspace's panes, tiled by its layout preset (layout.ts `place`). The gaps between tracks are handles: dragging
  // one resizes the tracks on either side, remembered per preset and pane count (a new count starts even again).
  // Custom lays them out by its split tree instead (placed absolutely; the same keyed cells, so nothing remounts), its
  // sizes kept in the tree.
  import * as L from "./layout";
  import Pane from "./Pane.svelte";
  import CreateButton from "./CreateButton.svelte";
  import { app, onScreen } from "./state.svelte";

  const tabs = $derived(onScreen());
  const p = $derived(L.place(tabs.length, app.board.preset));
  const key = $derived(`${p.preset}:${tabs.length}`);
  const even = (n: number) => Array<number>(n).fill(1);
  const fit = (s: number[] | undefined, n: number) => (s?.length === n ? s : even(n));
  const cols = $derived(fit(app.board.sizes[key]?.cols, p.cols));
  const rows = $derived(fit(app.board.sizes[key]?.rows, p.rows));
  const template = (fr: number[]) => fr.map((f) => `minmax(0, ${f}fr)`).join(" ");
  const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);

  // Handle k sits in the gap after track k. A row gap only runs across the columns where panes meet at it
  // (in Main + stack, not across the main pane).
  const colHandles = $derived(Array.from({ length: p.cols - 1 }, (_, k) => k + 1));
  const rowHandles = $derived(
    Array.from({ length: p.rows - 1 }, (_, k) => {
      const meeting = p.at.filter((a) => a.row[1] === k + 2);
      return { k: k + 1, from: Math.min(...meeting.map((a) => a.col[0])), to: Math.max(...meeting.map((a) => a.col[1])) };
    }).filter((h) => Number.isFinite(h.from)),
  );
  // Offset of line `k` (after k tracks) along an axis of `fr` tracks: its share of the space left by the gaps, plus gaps.
  const at = (fr: number[], k: number) => `calc((100% - ${fr.length - 1} * var(--gap)) * ${sum(fr.slice(0, k)) / sum(fr)} + ${k - 1} * var(--gap))`;

  let box: HTMLDivElement;
  let w = $state(0), h = $state(0);
  const gapPx = () => parseFloat(getComputedStyle(box).columnGap) || 8;
  const custom = $derived(app.board.preset === "custom");
  const tree = $derived(custom && w && h ? L.layoutTree(app.board.tree, w, h, gapPx()) : null);

  function dragSplit(e: PointerEvent, d: { split: L.Split; k: number; dir: L.Split["dir"]; px: number }) {
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const row = d.dir === "row";
    const start = row ? e.clientX : e.clientY;
    const fr = d.split.fr;
    const total = fr.reduce((x, y) => x + y, 0);
    const [a, b] = [fr[d.k - 1], fr[d.k]];
    const move = (ev: PointerEvent) => {
      const delta = ((row ? ev.clientX : ev.clientY) - start) / d.px;
      const min = 0.08 * total;
      fr[d.k - 1] = Math.min(Math.max(a + delta, min), a + b - min);
      fr[d.k] = a + b - fr[d.k - 1];
    };
    const up = () => (handle.removeEventListener("pointermove", move), handle.removeEventListener("pointerup", up));
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  }

  function drag(e: PointerEvent, axis: "cols" | "rows", k: number) {
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const start = axis === "cols" ? e.clientX : e.clientY;
    const fr = [...(axis === "cols" ? cols : rows)];
    const total = sum(fr);
    const px = ((axis === "cols" ? box.clientWidth : box.clientHeight) - (fr.length - 1) * 8) / total; // px per fr
    const [a, b] = [fr[k - 1], fr[k]];
    const move = (ev: PointerEvent) => {
      const d = ((axis === "cols" ? ev.clientX : ev.clientY) - start) / px;
      const min = 0.08 * total;
      fr[k - 1] = Math.min(Math.max(a + d, min), a + b - min);
      fr[k] = a + b - fr[k - 1];
      app.board.sizes[key] = { cols: axis === "cols" ? [...fr] : [...cols], rows: axis === "rows" ? [...fr] : [...rows] };
    };
    const up = () => (handle.removeEventListener("pointermove", move), handle.removeEventListener("pointerup", up));
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  }
</script>

<div class="board" class:custom bind:this={box} bind:clientWidth={w} bind:clientHeight={h} style:grid-template-columns={custom ? null : template(cols)} style:grid-template-rows={custom ? null : template(rows)}>
  {#each tabs as tab, i (tab.id)}
    {#if custom}
      {@const r = tree?.rects[tab.id]}
      <div class="cell" data-pane={tab.id} style:left="{r?.x ?? 0}px" style:top="{r?.y ?? 0}px" style:width="{r?.w ?? 0}px" style:height="{r?.h ?? 0}px" style:visibility={r ? null : "hidden"}><Pane {tab} /></div>
    {:else}
      {@const a = p.at[i]}
      <div class="cell" data-pane={tab.id} style:grid-column="{a.col[0]} / {a.col[1]}" style:grid-row="{a.row[0]} / {a.row[1]}"><Pane {tab} /></div>
    {/if}
  {/each}
  {#each tree?.dividers ?? [] as d, i (i)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="handle {d.dir === 'row' ? 'col' : 'row'}" style:left="{d.x}px" style:top="{d.y}px" style:width={d.dir === "row" ? null : `${d.len}px`} style:height={d.dir === "row" ? `${d.len}px` : null} style:bottom={d.dir === "row" ? "auto" : null} ondblclick={() => (d.split.fr = d.split.fr.map(() => 1))} onpointerdown={(e) => dragSplit(e, d)} title="Drag to resize, double-click to even out"></div>
  {/each}
  {#each custom ? [] : colHandles as k (k)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="handle col" style:left={at(cols, k)} ondblclick={() => delete app.board.sizes[key]} onpointerdown={(e) => drag(e, "cols", k)} title="Drag to resize, double-click to even out"></div>
  {/each}
  {#each custom ? [] : rowHandles as h (h.k)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="handle row" style:top={at(rows, h.k)} style:left={h.from === 1 ? "0" : `calc(${at(cols, h.from - 1)} + var(--gap))`} style:right={h.to === p.cols + 1 ? "0" : `calc(100% - ${at(cols, h.to - 1)})`} ondblclick={() => delete app.board.sizes[key]} onpointerdown={(e) => drag(e, "rows", h.k)} title="Drag to resize, double-click to even out"></div>
  {/each}
  {#if !tabs.length}
    <div class="empty">
      <b>Nothing open here</b>
      <span>Start an agent, a terminal, a note or a browser from the <kbd>+</kbd>, <kbd>⌘A</kbd> for an agent or <kbd>⌘T</kbd> for a terminal.</span>
    </div>
  {/if}
  <CreateButton empty={!tabs.length} />
</div>

<style>
  .board {
    position: relative;
    display: grid;
    gap: var(--gap);
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
  }
  .board.custom {
    display: block;
  }
  /* No overflow clip here: the slab's shadow and focus halo spill into the gutter */
  .cell {
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  .custom > .cell {
    position: absolute;
  }
  /* The gutter between slabs is the handle; a pill shows on hover */
  .handle {
    position: absolute;
    z-index: 5;
  }
  .handle.col {
    top: 0;
    bottom: 0;
    width: var(--gap);
    cursor: col-resize;
  }
  .handle.row {
    height: var(--gap);
    cursor: row-resize;
  }
  .handle::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    border-radius: 9999px;
    background: var(--gold);
    opacity: 0;
    transform: translate(-50%, -50%);
    transition: opacity var(--dur-quick) var(--ease-standard);
  }
  .handle.col::after {
    width: 3px;
    height: 40px;
  }
  .handle.row::after {
    width: 40px;
    height: 3px;
  }
  .handle:hover::after,
  .handle:active::after {
    opacity: 1;
  }
  .empty {
    grid-column: 1 / -1;
    grid-row: 1 / -1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    border-radius: var(--r-pane);
    background: var(--surface);
    box-shadow: var(--sh-slab);
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
  .empty b {
    color: var(--foreground);
    font-size: 14px;
    font-weight: 500;
  }
  kbd {
    padding: 1px 6px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--muted);
    font-family: inherit;
    font-size: 11px;
  }
</style>
