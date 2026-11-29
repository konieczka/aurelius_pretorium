<script lang="ts">
  // The workspace bar's layout button and its popover: each layout drawn with the panes there are now (the focused one
  // lit), so the result shows before it's picked. The button's icon is the current layout, drawn the same way.
  import * as L from "./layout";
  import { app, setPreset } from "./state.svelte";

  const ORDER: L.Preset[] = ["custom", ...L.PRESETS];
  const NAMES: Record<L.Preset, string> = { custom: "Custom", auto: "Auto", cols: "Side by side", main: "Main + stack", grid: "Grid", focus: "Focus" };
  const DETAIL: Record<L.Preset, string> = {
    custom: "As you placed them with the + on the borders",
    auto: "Two side by side, three as main + stack, more as a grid",
    cols: "Every pane a column",
    main: "The focused pane large on the left, the rest stacked beside it",
    grid: "Rows and columns, as square as it gets",
    focus: "Only the focused pane; the rest wait in the bar above",
  };
  const key = (p: L.Preset) => `⌥⌘${p === "custom" ? 0 : L.PRESETS.indexOf(p) + 1}`;

  const shown = $derived(app.board.items.filter((t) => !app.board.hidden.includes(t.id)).map((t) => t.id));
  const lit = $derived(shown.includes(app.focused) ? app.focused : shown[0]);
  /** Panes of `preset` as rects in a w×h box: the tree it is, or would be, laid out. */
  function draw(preset: L.Preset, w: number, h: number, gap: number) {
    const tree =
      preset === "custom" ? (app.board.tree ?? L.treeOf(app.board, shown)) : L.treeOf({ ...app.board, preset }, preset === "focus" ? (lit ? [lit] : []) : shown);
    const { rects } = L.layoutTree(tree, w, h, gap);
    return Object.entries(rects).map(([id, r]) => ({ id, ...r, lit: id === lit }));
  }
  const autoIs = $derived(L.place(shown.length, "auto").preset);

  let open = $state(false);
  let btn: HTMLButtonElement;
  let pop = $state<HTMLDivElement>();
  let pos = $state({ left: 0, top: 0 });
  $effect(() => () => void (open && (app.floating = false))); // unmounted while open
  function toggle() {
    open = !open;
    app.floating = open;
    if (!open) return;
    const r = btn.getBoundingClientRect();
    pos = { left: Math.max(8, Math.min(r.right - 640, window.innerWidth - 648)), top: r.bottom + 8 };
    setTimeout(() => pop?.querySelector<HTMLElement>("[aria-checked=true]")?.focus());
  }
  function close() {
    open = false;
    app.floating = false;
    btn.focus();
  }
  function choose(p: L.Preset) {
    setPreset(p);
    close();
  }
  // The bar's glass (backdrop-filter) would make it the box `position: fixed` is in, and clip it: lift it to the body.
  const toBody = (node: HTMLElement) => void document.body.append(node);
  function keys(e: KeyboardEvent) {
    if (e.key === "Escape") return void (e.preventDefault(), close());
    const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 3, ArrowUp: -3 }[e.key];
    if (step === undefined) return;
    e.preventDefault();
    const cards = [...pop!.querySelectorAll<HTMLElement>("[role=radio]")];
    const i = cards.indexOf(document.activeElement as HTMLElement);
    cards[(i + step + cards.length) % cards.length]?.focus();
  }
</script>

<svelte:window onpointerdown={(e) => open && !pop?.contains(e.target as Node) && !btn.contains(e.target as Node) && close()} />

<button class="icon-btn" bind:this={btn} onclick={toggle} title="Layout: {NAMES[app.board.preset]}" aria-label="Layout: {NAMES[app.board.preset]}" aria-haspopup="dialog" aria-expanded={open}>
  <span class="thumb" style:width="18px" style:height="12px">
    {#each draw(app.board.preset, 18, 12, 1.5) as r (r.id)}
      <span style:left="{r.x}px" style:top="{r.y}px" style:width="{r.w}px" style:height="{r.h}px"></span>
    {/each}
  </span>
</button>

{#if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="pop" use:toBody bind:this={pop} style:left="{pos.left}px" style:top="{pos.top}px" onkeydown={keys}>
    <div class="head"><b>Layout</b><span>{shown.length} {shown.length === 1 ? "pane" : "panes"} on screen</span></div>
    <div class="cards" role="radiogroup" aria-label="Layout">
      {#each ORDER as p (p)}
        {@const on = p === app.board.preset}
        <button class="card" class:on role="radio" aria-checked={on} tabindex={on ? 0 : -1} onclick={() => choose(p)}>
          <span class="thumb big">
            {#each draw(p, 166, 96, 4) as r (r.id)}
              <span class:lit={r.lit} style:left="{r.x + 4}px" style:top="{r.y + 4}px" style:width="{r.w}px" style:height="{r.h}px"></span>
            {/each}
            {#if p === "focus" && shown.length > 1}<em>+{shown.length - 1} in bar</em>{/if}
          </span>
          <span class="name"><b>{NAMES[p]}</b><kbd>{key(p)}</kbd></span>
          <small>{p === "auto" && shown.length > 1 ? `Picks by pane count, now ${NAMES[autoIs]}` : DETAIL[p]}</small>
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .thumb {
    position: relative;
    display: block;
  }
  /* The bar icon: outlines, like the icons beside it */
  .thumb > span {
    position: absolute;
    box-sizing: border-box;
    border: 1.25px solid currentColor;
    border-radius: 2px;
  }
  .pop {
    position: fixed;
    z-index: 50;
    width: 640px;
    box-sizing: border-box;
    padding: 12px;
    border-radius: var(--r-float);
    background: var(--float);
    backdrop-filter: var(--blur-float);
    -webkit-backdrop-filter: var(--blur-float);
    box-shadow: var(--sh-float);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 4px 8px 10px;
    color: var(--muted-foreground);
    font-size: 11px;
  }
  .head b {
    color: var(--faint);
    font-size: 10.5px;
    font-weight: 500;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }
  .card {
    display: grid;
    gap: 6px;
    padding: 8px;
    border: 1.5px solid transparent;
    border-radius: 14px;
    background: none;
    color: var(--foreground);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .card:hover,
  .card:focus-visible {
    background: var(--hover);
    outline: none;
  }
  .card:focus-visible {
    border-color: var(--border-strong);
  }
  .card.on {
    border-color: var(--gold);
    background: var(--gold-soft);
  }
  .thumb.big {
    width: 174px;
    height: 104px;
    border-radius: 8px;
    background: var(--surface);
    box-shadow: var(--sh-chip);
  }
  .thumb.big > span {
    border: 0;
    border-radius: 4px;
    background: var(--muted-foreground);
    opacity: 0.35;
  }
  .thumb.big > span.lit {
    opacity: 0.8;
  }
  .card.on .thumb.big > span {
    background: var(--gold);
    opacity: 0.4;
  }
  .card.on .thumb.big > span.lit {
    opacity: 1;
  }
  .thumb em {
    position: absolute;
    top: 10px;
    right: 10px;
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--float);
    color: var(--foreground);
    font-size: 10px;
    font-style: normal;
    font-weight: 500;
  }
  .name {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    padding: 0 2px;
    font-size: 13px;
  }
  .name b {
    font-weight: 500;
  }
  kbd {
    color: var(--muted-foreground);
    font: 500 11px/1.2 var(--font-sans);
    letter-spacing: 0.06em;
  }
  small {
    min-height: 2.6em;
    padding: 0 2px;
    color: var(--muted-foreground);
    font-size: 11px;
    line-height: 1.3;
  }
</style>
