<script module lang="ts">
  export type TileState = "busy" | "attention" | "idle" | "asleep" | "run" | "dirty" | null;
</script>

<script lang="ts">
  // A pane's tile, wherever a pane is shown (its header, the workspace bar, the + menu). Its shape says what it is, one
  // per family: a circle for an agent, a rounded square for a process (shell, server, build), a folded page for a
  // document, a dashed frame for a canvas, a window for a browser or database. Its colour only ever says its state,
  // never its kind: an agent's ring (an arc running round while it works, ember when it needs you, a hairline when ready,
  // dashed before it starts), and for the rest a badge (green while running, gold when unsaved, ember when it needs you).
  import type { Snippet } from "svelte";
  import type { Family } from "./layout";

  let { family, state = null, size = 20, title, children }: { family: Family; state?: TileState; size?: number; title?: string; children?: Snippet } = $props();
  const badge = $derived(family !== "agent" && (state === "run" || state === "dirty" || state === "attention"));
</script>

<span class="kt {family} {state ?? ''}" style:--s="{size}px" {title}>
  {@render children?.()}
  {#if badge}<i class="bd"></i>{/if}
</span>

<style>
  .kt {
    --ember: oklch(0.68 0.18 52);
    --run: oklch(0.6 0.14 150);
    --ink: color-mix(in oklch, var(--foreground) 9%, transparent);
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: var(--s);
    height: var(--s);
    box-sizing: border-box;
    color: var(--muted-foreground);
  }
  :global(.dark) .kt {
    --ember: oklch(0.78 0.16 58);
    --run: oklch(0.72 0.14 150);
  }
  .kt > :global(svg) {
    position: relative;
  }

  /* Agent: a round socket */
  .agent {
    border-radius: 9999px;
    border: 1px solid var(--border-strong);
    color: var(--foreground);
  }
  .agent.idle :global(svg) {
    opacity: 0.6;
    filter: saturate(0.4);
  }
  .agent.asleep {
    border-style: dashed;
  }
  .agent.asleep :global(svg) {
    opacity: 0.4;
    filter: grayscale(1);
  }
  .agent.attention {
    border: 1.5px solid var(--ember);
    background: color-mix(in oklch, var(--ember) 16%, transparent);
  }
  .agent.busy {
    border-color: color-mix(in oklch, var(--gold) 40%, transparent);
    background: color-mix(in oklch, var(--gold) 10%, transparent);
  }
  /* Working: a gold arc runs round the socket (a conic sweep, masked to a ring) */
  .agent.busy::after {
    content: "";
    position: absolute;
    inset: -1px;
    padding: 2px;
    border-radius: inherit;
    background: conic-gradient(from 0deg, transparent 0 35%, color-mix(in oklch, var(--gold) 45%, transparent) 65%, var(--gold) 100%);
    -webkit-mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0);
    mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0);
    -webkit-mask-composite: xor;
    mask-composite: exclude;
    animation: orbit 1.6s cubic-bezier(0.45, 0.15, 0.35, 0.85) infinite;
  }
  @keyframes orbit {
    to {
      transform: rotate(1turn);
    }
  }

  /* Process: a rounded square */
  .process {
    border-radius: calc(var(--s) * 0.26);
    border: 1px solid var(--border-strong);
    background: var(--hover);
  }
  /* Document: a page with its corner folded */
  .document {
    width: calc(var(--s) * 0.85);
    border-radius: 3px;
    background: linear-gradient(225deg, transparent calc(var(--s) * 0.25), var(--ink) calc(var(--s) * 0.25));
  }
  .document::before {
    content: "";
    position: absolute;
    top: 0;
    right: 0;
    width: calc(var(--s) * 0.35);
    height: calc(var(--s) * 0.35);
    border-radius: 0 0 0 2px;
    background: color-mix(in oklch, var(--foreground) 22%, transparent);
  }
  /* Canvas: a dashed frame */
  .canvas {
    border-radius: 3px;
    border: 1.3px dashed var(--border-strong);
  }
  /* Window: a frame with a title bar */
  .window {
    width: calc(var(--s) * 1.2);
    height: calc(var(--s) * 0.9);
    border-radius: 4px;
    border: 1px solid var(--border-strong);
    background: linear-gradient(var(--border-strong) 0 0) top / 100% calc(var(--s) * 0.2) no-repeat;
  }
  .window > :global(svg) {
    margin-top: calc(var(--s) * 0.15);
  }

  /* A state badge on the corner of the non-agent tiles */
  .bd {
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    box-shadow: 0 0 0 2px var(--slab-head);
  }
  .run .bd {
    background: var(--run);
    animation: beat 2.4s ease-in-out infinite;
  }
  .dirty .bd {
    background: var(--gold);
  }
  .attention .bd {
    background: var(--ember);
  }
  @keyframes beat {
    50% {
      transform: scale(1.3);
      opacity: 0.6;
    }
  }
  /* The global reduced-motion rule shortens animations to 1ms, which would make infinite ones strobe */
  @media (prefers-reduced-motion: reduce) {
    .agent.busy::after {
      animation: none;
      background: var(--gold);
    }
    .run .bd {
      animation: none;
    }
  }
</style>
