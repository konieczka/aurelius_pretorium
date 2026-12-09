<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowLeft, ArrowRight, Check, MessageCircleQuestion, ShieldQuestion, TriangleAlert } from "@lucide/svelte";
  import { diffs, shells } from "./agents.svelte";
  import { dock } from "./forumView.svelte";
  import { fmtSpan } from "./fleet";
  import { backColumn, columnIndex, currentStage, nextColumn, type Card, type CardState, type Column } from "./strategy";
  import { app } from "./state.svelte";
  import { agentName, answer, openCard, resumeCard, fail } from "./strategyActions";

  // A worktree on the board: what its agent is up to, and the one move that makes sense now.
  let { card, look, cols, color, repoName, conflicted, ondrag, onsheet }: { card: Card; look: CardState; cols: Column[]; color: number; repoName: string; conflicted: boolean; ondrag: (e: DragEvent) => void; onsheet: (column: number) => void } = $props();

  const stage = $derived(currentStage(card));
  const shellId = $derived(stage?.shellId ?? "");
  const shell = $derived(shells.all[shellId]);
  const col = $derived(cols[columnIndex(cols, card.columnId)]);
  const next = $derived(nextColumn(cols, card.columnId));
  const back = $derived(backColumn(cols, card.columnId));
  const diff = $derived(diffs[card.worktree]);
  const since = $derived(shell && (look.id === "working" || look.id === "your-turn") ? shell.since : stage?.reportedAt && (look.id === "done" || look.id === "problem") ? Date.now() - stage.reportedAt : null);
  const selected = $derived(!!shellId && dock.shell?.id === shellId);

  // With no agent running, whether it left a session to go back to
  let resumable = $state(false);
  $effect(() => {
    const id = look.id === "no-agent" ? shellId : "";
    resumable = false;
    if (id) invoke<unknown>("agent_resume", { id }).then((r) => id === shellId && (resumable = !!r), () => {});
  });

  // The one plain button, when there's no step forward or back
  const plain = $derived.by((): { text: string; go: () => void; primary?: boolean } | null => {
    if (look.id === "approval" && shell?.answerable) return null; // Allow / Deny instead
    if (look.id === "question" || look.id === "approval" || look.id === "your-turn") return { text: "Answer", go: () => openCard(card), primary: true };
    if (look.id === "no-agent" && resumable) return { text: `Resume ${agentName(stage!.agent)}`, go: () => resumeCard(app.workspace, card).catch(fail), primary: true };
    if (look.id === "didnt-start" && col) return { text: "Start anyway", go: () => onsheet(col.id) };
    if ((look.id === "no-agent" || look.id === "placed") && col?.agent) return { text: `Start ${agentName(col.agent)}`, go: () => onsheet(col.id) };
    return null;
  });
  const fwd = $derived(look.id === "done" && next ? next : null);
  const rew = $derived(look.id === "problem" && back ? back : null);
  const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
  // A delivery whose agent says it's done, with the card still here: what git says is missing (it leaves once delivered)
  const missing = $derived(look.id !== "done" || !col?.delivers ? "" : card.ahead ? `Not delivered yet: main doesn't have ${card.ahead === 1 ? "its commit" : `${card.ahead} of its commits`}` : "Not delivered yet: the worktree is still here");
</script>

<article class="card {look.tone}" class:sel={selected} class:run={look.tone === "busy"} draggable="true" ondragstart={ondrag} aria-label={card.title}>
  <div class="head">
    <span class="where"><span class="repo" style:--rc="var(--repo-{color || 1})"><i class="sq"></i>{repoName}</span><span class="br" title={card.worktree}>{card.branch}</span></span>
    <button class="open" type="button" onclick={() => openCard(card)} title={shell ? "Show its terminal" : undefined}>{card.title}</button>
  </div>
  <div class="say">
    <span class="st" class:hot={look.tone === "hot"} class:ok={look.id === "done"}>
      {#if look.id === "approval"}<ShieldQuestion size={13} strokeWidth={2} />{:else if look.id === "question"}<MessageCircleQuestion size={13} strokeWidth={2} />{:else if look.id === "done"}<Check size={13} strokeWidth={2.2} />{:else}<span class="gl {look.tone === 'busy' ? 'busy' : look.tone === 'hot' ? 'hot' : look.id === 'queued' ? 'wait' : ''}"></span>{/if}
      {look.label}{#if since !== null}<time>{fmtSpan(since)}</time>{/if}
    </span>
    {#if look.line}<span class="line" class:code={look.id === "approval" || look.id === "working"}>{look.line}</span>{/if}
    {#if missing}<span class="line miss">{missing}</span>{/if}
    {#if look.id === "approval" && shell?.answerable}
      <div class="row"><button class="btn pri" type="button" onclick={() => answer(shellId, true)}>Allow</button><button class="btn" type="button" onclick={() => answer(shellId, false)}>Deny</button></div>
    {:else if plain}
      <div class="row"><button class="btn" class:pri={plain.primary} type="button" onclick={plain.go}>{plain.text}</button></div>
    {/if}
  </div>
  {#if fwd}<button class="btn step" type="button" onclick={() => onsheet(fwd.id)}>Move to {fwd.name}<span class="arr"><ArrowRight size={13} strokeWidth={1.75} /></span></button>{/if}
  {#if rew}<button class="btn step rew" type="button" onclick={() => onsheet(rew.id)}><span class="arr"><ArrowLeft size={13} strokeWidth={1.75} /></span>Send back to {rew.name}</button>{/if}
  <div class="foot">
    {#if diff?.files}<span class="size"><span class="add">+{diff.added}</span><span class="del">−{diff.removed}</span></span>{/if}
    <span>{card.ahead ? plural(card.ahead, "commit") : "No commits yet"}</span>
    {#if conflicted}<span class="clash"><TriangleAlert size={12} strokeWidth={1.75} />Conflicts with main</span>{/if}
  </div>
</article>

<style>
  .miss {
    color: var(--ember-tx);
  }
  .card {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 10px;
    padding: 13px 14px 12px;
    overflow: hidden;
    border-radius: 14px;
    background: var(--chip);
    box-shadow: var(--sh-card);
    cursor: grab;
    transition:
      box-shadow 0.24s var(--ease-out-quint),
      transform 0.24s var(--ease-out-quint),
      opacity 0.2s var(--ease-out-quint);
  }
  .card:hover {
    transform: translateY(-1px);
    box-shadow: var(--sh-up);
  }
  .card:active {
    cursor: grabbing;
  }
  .card.hot,
  .card.hot:hover {
    box-shadow: var(--sh-hot);
  }
  .card.rest {
    background: color-mix(in oklch, var(--chip) 55%, transparent);
    box-shadow: var(--sh-rest);
  }
  .card.sel,
  .card.sel:hover {
    background: var(--chip);
    box-shadow: var(--sh-up), 0 0 0 2px var(--gold);
  }
  /* Working: a light running along its foot */
  .card.run::before,
  .card.run::after {
    content: "";
    position: absolute;
    bottom: 0;
    left: 0;
    height: 2px;
  }
  .card.run::before {
    right: 0;
    background: var(--gold-soft);
  }
  .card.run::after {
    width: 45%;
    background: linear-gradient(90deg, transparent, var(--gold), transparent);
    animation: run 2.8s cubic-bezier(0.45, 0, 0.25, 1) infinite;
  }
  @keyframes run {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(225%);
    }
  }
  .head {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .where {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  /* The title opens the card's terminal; its hit area is the whole card, under the buttons */
  .open {
    padding: 0;
    border: 0;
    background: none;
    color: var(--foreground);
    font: inherit;
    font-size: 14.5px;
    font-weight: 600;
    line-height: 1.3;
    letter-spacing: -0.012em;
    text-align: left;
    text-wrap: balance;
    cursor: inherit;
  }
  .open::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: 14px;
  }
  .open:focus-visible {
    outline: 0;
  }
  .open:focus-visible::after {
    outline: 2px solid var(--gold);
    outline-offset: -2px;
  }
  .card .btn {
    position: relative;
    z-index: 1;
  }
  .say {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    line-height: 1.45;
  }
  .hot .say {
    gap: 8px;
    margin: 0 -7px;
    padding: 10px;
    border-radius: 9px;
    background: var(--ember-bg);
  }
  .line {
    text-wrap: pretty;
  }
  .line.code {
    overflow-wrap: anywhere;
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.5;
  }
  .row {
    display: flex;
    gap: 6px;
    margin-top: 2px;
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 3px 12px;
    color: var(--muted-foreground);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .size {
    display: flex;
    gap: 5px;
  }
  .add {
    color: var(--add);
  }
  .del,
  .clash {
    color: var(--del);
  }
  .clash {
    display: flex;
    align-items: center;
    gap: 5px;
    font-weight: 500;
  }
</style>
