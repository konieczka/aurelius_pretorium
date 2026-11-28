<script lang="ts">
  // "New fleet record": shown for a moment in the window you're in when more agents work at once than ever before.
  import { activity } from "./activityView.svelte";

  let shown = $state(0);
  let seen = 0;
  $effect(() => {
    const n = activity.record;
    if (n <= seen) return;
    seen = n;
    shown = n;
    const t = setTimeout(() => (shown = 0), 4000);
    return () => clearTimeout(t);
  });
</script>

{#if shown}
  <div class="record glass-float" role="status">
    <span class="laurel">{shown}</span>
    <span class="text"><b>New fleet record</b><span>{shown} agents working at once</span></span>
  </div>
{/if}

<style>
  /* Top centre: the bottom corner is the agents' notices */
  .record {
    position: fixed;
    top: 52px;
    left: 50%;
    z-index: 105;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px 8px 8px;
    border-radius: 14px;
    transform: translateX(-50%);
    animation: drop var(--dur-base) var(--ease-out-quint);
  }
  .laurel {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    background: var(--gold);
    color: var(--surface);
    font-size: 14px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .text {
    display: flex;
    flex-direction: column;
    font-size: 11.5px;
    color: var(--muted-foreground);
  }
  .text b {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--foreground);
  }
  @keyframes drop {
    from {
      opacity: 0;
      transform: translate(-50%, -8px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .record {
      animation: none;
    }
  }
</style>
