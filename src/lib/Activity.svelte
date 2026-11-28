<script lang="ts">
  // The Usage page's Activity section: how you and your agents worked, from what the backend recorded (see activity.rs).
  import { invoke } from "@tauri-apps/api/core";
  import { activity, setRecording } from "./activityView.svelte";
  import { bests, fmtDur, heatmap, summarize, today, type Stats } from "./activityStats";
  import { shells } from "./agents.svelte";
  import { rangeStart } from "./usageStats";

  let stats = $state<Stats | null>(null);
  let error = $state("");
  let days = $state<1 | 7 | 30>(1);
  let heatOf = $state<"you" | "agents">("you");
  let now = $state(Date.now());

  async function load() {
    now = Date.now();
    try {
      stats = await invoke<Stats>("activity_stats", { from: rangeStart(30, now) });
      error = "";
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void activity.on; // reload when it's turned on or off
    load();
    const t = setInterval(load, 60_000);
    return () => clearInterval(t);
  });

  const s = $derived(stats && summarize(stats, days, now));
  const tl = $derived(stats && today(stats, now));
  const heat = $derived(stats && heatmap(stats, heatOf, now));
  const heatMax = $derived(heat ? Math.max(1, ...heat.flat()) : 1);
  const b = $derived(stats && bests(stats, now));
  const any = $derived(!!stats && (stats.spans.length > 0 || stats.days.length > 0));
  const working = $derived(Object.values(shells.all).filter((x) => x.busy && x.agent).length);
  const record = $derived(Math.max(b?.record?.count ?? 0, activity.record));

  const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
  const when = (t: number) => new Date(t).toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  const onDay = (d: string) => new Date(`${d}T12:00`).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

  // Timeline drawing: a viewBox 1000 wide, labels on the left.
  const W = 1000, L = 170, R = 12, ROW = 16, GAP = 6, TOP = 22, CH = 56;
  const tlx = (t: number) => (tl ? L + ((t - tl.from) / Math.max(1, tl.to - tl.from)) * (W - L - R) : L);
  const rows = $derived(tl ? 1 + tl.lanes.length : 0);
  const chartTop = $derived(TOP + rows * (ROW + GAP) + 12);
  const H = $derived(chartTop + CH + 8);
  const concMax = $derived(tl ? Math.max(2, ...tl.conc.map((c) => c.peak)) : 2);
  const cy = (v: number) => chartTop + CH - (v / concMax) * CH;
  const hours = $derived.by(() => {
    if (!tl) return [];
    const span = (tl.to - tl.from) / 3600_000;
    const step = span > 10 ? 2 : 1;
    const out: number[] = [];
    for (let t = tl.from; t <= tl.to; t += step * 3600_000) if (t === tl.from || tl.to - t > 30 * 60_000) out.push(t); // clear of "now"
    return out;
  });
  const concPath = $derived.by(() => {
    if (!tl || !tl.conc.length) return "";
    let d = `M${tlx(tl.conc[0].minute)} ${cy(0)}`;
    let last = -1;
    for (const c of tl.conc) {
      // Minutes with nothing recorded had no agents working
      if (last >= 0 && c.minute - last > 60_000) d += ` H${tlx(last + 60_000)} V${cy(0)} H${tlx(c.minute)}`;
      d += ` V${cy(c.peak)} H${tlx(Math.min(c.minute + 60_000, tl.to))}`;
      last = c.minute;
    }
    return d + ` V${cy(0)}`;
  });
</script>

<section>
  <div class="section-head">
    <h2>Activity</h2>
    {#if any}
      <div class="seg" role="tablist" aria-label="Activity range">
        {#each [[1, "Today"], [7, "7D"], [30, "30D"]] as const as [d, label]}
          <button role="tab" aria-selected={days === d} class:on={days === d} onclick={() => (days = d)}>{label}</button>
        {/each}
      </div>
    {/if}
  </div>

  {#if error}
    <div class="card note-card"><span>{error}</span><button class="btn" onclick={load}>Retry</button></div>
  {:else if !stats}
    <p class="muted">Reading activity…</p>
  {:else if !any}
    <div class="card note-card">
      <span>
        {#if activity.on}
          Recording. Your activity shows here once there's something to show.
        {:else}
          See when you work, how many agents run at once and how long they wait on you. Recorded on this Mac only, as counts and times: what you type is never kept.
        {/if}
      </span>
      {#if !activity.on}<button class="btn" onclick={() => setRecording(true)}>Turn on</button>{/if}
    </div>
  {:else if s && b}
    {#if !activity.on}<p class="note top">Recording is off. This is what was recorded before. Turn it back on in Settings.</p>{/if}

    <div class="tiles">
      <div class="tile"><span class="k">You active</span><span class="v">{fmtDur(s.you)}</span></div>
      <div class="tile"><span class="k">Agents worked</span><span class="v">{fmtDur(s.agents)}</span><span class="h">{plural(s.sessions, "agent")}</span></div>
      <div class="tile" title="Agent working time per hour you were active">
        <span class="k">Leverage</span><span class="v">{s.leverage === null ? "—" : `${s.leverage.toFixed(1)}×`}</span><span class="h">agent time per hour of yours</span>
      </div>
      <div class="tile" class:warn={s.waited >= 60_000} title="Time agents sat on a question or approval while you were away">
        <span class="k">Waited on you</span><span class="v">{fmtDur(s.waited)}</span><span class="h">while you were away</span>
      </div>
    </div>

    <div class="record">
      <div class="laurel">{record}</div>
      <div class="rtext">
        <b>Fleet record: {plural(record, "agent")} at once</b>
        <span class="muted">
          {#if b.record}Set {when(b.record.at)} · {/if}{days === 1 ? "today's" : `${days}-day`} peak {s.peak}
        </span>
      </div>
      <span class="pulse" class:idle={!working}>{working ? `${plural(working, "agent")} working now` : "No agents working now"}</span>
    </div>

    {#if tl}
      <div class="section-head sub-head">
        <h3>Today</h3>
        <div class="legend">
          <span style:--c="var(--you)">You active</span><span style:--c="var(--fi-green)">Agent working</span><span style:--c="var(--fi-amber)">Waiting on you</span><span style:--c="var(--fi-blue)">Agents at once</span>
        </div>
      </div>
      <div class="scroll">
        <svg class="timeline" viewBox="0 0 {W} {H}" role="img" aria-label="Today: when you were active, each agent's working and waiting time, and how many agents worked at once">
          {#each hours as t (t)}
            <line x1={tlx(t)} x2={tlx(t)} y1={TOP - 6} y2={chartTop + CH} class="grid" />
            <text x={tlx(t)} y="11" text-anchor="middle">{new Date(t).getHours()}:00</text>
          {/each}
          <text x={W - R} y="11" text-anchor="end">now</text>
          <text x="0" y={TOP + 12}>You</text>
          <rect x={L} y={TOP} width={W - L - R} height={ROW} rx="4" class="well" />
          {#each tl.you as [a, z] (a)}
            <rect x={tlx(a)} y={TOP + 2} width={Math.max(1.5, tlx(z) - tlx(a))} height={ROW - 4} rx="3" fill="var(--you)"><title>You: {when(a)} – {new Date(z).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })}</title></rect>
          {/each}
          {#each tl.lanes as lane, i (lane.tab)}
            {@const y = TOP + (i + 1) * (ROW + GAP)}
            <text x="0" y={y + 12}>{lane.name.length > 26 ? lane.name.slice(0, 25) + "…" : lane.name}<title>{lane.name}</title></text>
            <rect x={L} y={y} width={W - L - R} height={ROW} rx="4" class="well" />
            {#each lane.spans as sp (sp.start + (sp.asking ? "a" : "w"))}
              <rect x={tlx(sp.start)} y={y + 2} width={Math.max(1.5, tlx(sp.end) - tlx(sp.start))} height={ROW - 4} rx="3" fill={sp.asking ? "var(--fi-amber)" : "var(--fi-green)"}>
                <title>{sp.asking ? "Waiting on you" : "Working"}: {fmtDur(sp.end - sp.start)}</title>
              </rect>
            {/each}
          {/each}
          <text x="0" y={chartTop + CH / 2 + 4}>Agents at once</text>
          {#each [0, concMax] as v (v)}
            <text x={L - 8} y={cy(v) + 4} text-anchor="end">{v}</text>
          {/each}
          {#if concPath}
            <path d={concPath + " Z"} class="area" />
            <path d={concPath} class="line" />
          {/if}
        </svg>
      </div>
    {/if}

    <div class="two">
      <div class="min0">
        <div class="section-head sub-head">
          <h3>When you work · last 4 weeks</h3>
          <div class="seg" role="tablist" aria-label="Heatmap shows">
            <button role="tab" aria-selected={heatOf === "you"} class:on={heatOf === "you"} onclick={() => (heatOf = "you")}>You</button>
            <button role="tab" aria-selected={heatOf === "agents"} class:on={heatOf === "agents"} onclick={() => (heatOf = "agents")}>Agents</button>
          </div>
        </div>
        <div class="scroll">
          <div class="heat" style:--c={heatOf === "you" ? "var(--you)" : "var(--fi-green)"}>
            <span></span>
            {#each { length: 24 } as _, h}<span class="hl">{h % 6 === 0 ? h : ""}</span>{/each}
            {#each heat ?? [] as row, d}
              <span class="rl">{DAYS[d]}</span>
              {#each row as v, h}
                <span class="c" style:--p="{v ? Math.round(15 + (v / heatMax) * 85) : 0}%" title="{DAYS[d]} {h}:00 · {Math.round(v)} min a week on average"></span>
              {/each}
            {/each}
          </div>
        </div>
      </div>
      <div class="min0">
        <div class="section-head sub-head"><h3>Where your focus went</h3></div>
        {#if s.focus.length}
          <div class="bars">
            {#each s.focus as f (f.name + f.path)}
              <div class="bar-row" title={f.path}>
                <span class="fname">{f.name}</span><span class="muted">{fmtDur(f.ms)}</span>
                <div class="track"><div class="fill" style:width="{(f.ms / s.focus[0].ms) * 100}%"></div></div>
              </div>
            {/each}
          </div>
        {:else}
          <p class="muted small">Nothing in front of you yet in this range.</p>
        {/if}
      </div>
    </div>

    <div class="section-head sub-head"><h3>Personal bests</h3></div>
    <div class="bests">
      <div class="best gold"><b>{plural(b.record?.count ?? 0, "agent")}</b><span class="muted">Most at once{b.record ? ` · ${new Date(b.record.at).toLocaleDateString(undefined, { month: "short", day: "numeric" })}` : ""}</span></div>
      <div class="best"><b>{plural(b.streak, "day")}</b><span class="muted">Current streak · best {b.bestStreak}</span></div>
      <div class="best"><b>{b.longest ? fmtDur(b.longest.ms) : "—"}</b><span class="muted">Longest active stretch{b.longest ? ` · ${when(b.longest.at)}` : ""}</span></div>
      <div class="best"><b>{b.mostAgent ? fmtDur(b.mostAgent.ms) : "—"}</b><span class="muted">Most agent time in a day{b.mostAgent ? ` · ${onDay(b.mostAgent.day)}` : ""}</span></div>
    </div>
  {/if}
</section>

<style>
  section {
    --you: color-mix(in oklch, var(--foreground) 55%, transparent);
    margin-top: 28px;
  }
  h2 {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted-foreground);
  }
  h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 500;
  }
  .section-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
  }
  .sub-head {
    margin: 28px 0 10px;
  }
  .muted {
    color: var(--muted-foreground);
  }
  .small {
    font-size: 12px;
  }
  .note.top {
    margin: 0 0 12px;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .min0 {
    min-width: 0;
  }
  .card {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--card);
  }
  .note-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 12px 16px;
    color: var(--muted-foreground);
    font-size: 12.5px;
  }
  .btn {
    flex: none;
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font-size: 12px;
    cursor: pointer;
  }
  .btn:hover {
    background: var(--accent);
  }
  .seg {
    display: inline-flex;
    padding: 2px;
    border-radius: var(--radius-md);
    background: var(--muted);
  }
  .seg button {
    height: 24px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--muted-foreground);
    font-size: 12px;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--background);
    color: var(--foreground);
    box-shadow: var(--shadow-raised);
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .tile .k,
  .tile .h {
    font-size: 12px;
    color: var(--muted-foreground);
  }
  .tile .h {
    color: var(--faint);
  }
  .tile .v {
    font-size: 22px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .tile.warn .v {
    color: var(--fi-amber);
  }
  .record {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 16px;
    margin-top: 10px;
    padding: 12px 16px;
    border: 1px solid color-mix(in oklch, var(--gold) 40%, transparent);
    border-radius: var(--radius);
    background: var(--gold-soft);
  }
  .laurel {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 9999px;
    background: var(--gold);
    color: var(--surface);
    font-size: 18px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .rtext {
    display: flex;
    flex-direction: column;
    font-size: 12.5px;
  }
  .rtext b {
    font-size: 13.5px;
    font-weight: 600;
  }
  .pulse {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }
  .pulse::before {
    content: "";
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: var(--fi-green);
  }
  .pulse.idle {
    color: var(--muted-foreground);
  }
  .pulse.idle::before {
    background: var(--faint);
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    font-size: 12px;
    color: var(--muted-foreground);
  }
  .legend span::before {
    content: "";
    display: inline-block;
    width: 9px;
    height: 9px;
    margin-right: 6px;
    border-radius: 3px;
    background: var(--c);
  }
  .scroll {
    overflow-x: auto;
  }
  .timeline {
    display: block;
    width: 100%;
    min-width: 640px;
    height: auto;
  }
  .timeline text {
    fill: var(--muted-foreground);
    font-size: 11px;
  }
  .timeline .grid {
    stroke: var(--border);
    stroke-dasharray: 2 3;
  }
  .timeline .well {
    fill: var(--muted);
  }
  .timeline .area {
    fill: color-mix(in oklch, var(--fi-blue) 16%, transparent);
  }
  .timeline .line {
    fill: none;
    stroke: var(--fi-blue);
    stroke-width: 1.5;
  }
  .two {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(0, 1fr);
    gap: 28px;
  }
  .heat {
    display: grid;
    grid-template-columns: 30px repeat(24, minmax(9px, 1fr));
    gap: 3px;
    min-width: 380px;
    font-size: 10.5px;
    color: var(--faint);
  }
  .heat .c {
    aspect-ratio: 1;
    border-radius: 3px;
    background: color-mix(in oklch, var(--c) var(--p), var(--muted));
  }
  .heat .rl {
    align-self: center;
  }
  .heat .hl {
    text-align: center;
  }
  .bars {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .bar-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 12px;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }
  .fname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .track {
    grid-column: 1 / -1;
    height: 6px;
    border-radius: 9999px;
    background: var(--muted);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    border-radius: 9999px;
    background: var(--you);
  }
  .bests {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
  }
  .best {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-top: 10px;
    border-top: 2px solid var(--border);
    font-size: 12px;
  }
  .best b {
    font-size: 16px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .best.gold {
    border-top-color: var(--gold);
  }
  @container (max-width: 760px) {
    .tiles,
    .bests {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .two {
      grid-template-columns: minmax(0, 1fr);
    }
    .record {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .pulse {
      grid-column: 1 / -1;
    }
  }
</style>
