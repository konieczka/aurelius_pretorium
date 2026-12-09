<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Check as Tick, ChevronRight, TriangleAlert, X } from "@lucide/svelte";
  import { checkRows, type Check, type RepoSettings } from "./forum";
  import { shells } from "./agents.svelte";
  import { mainBranch } from "./gitBranch";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { branchFor, columnIndex, currentStage, fillPrompt, handoff, promptText, type Board, type Card, type Column, type DeliveryCheck } from "./strategy";
  import { agentName, fail, startStage } from "./strategyActions";
  import { agentProvider } from "./agents.svelte";

  // Moving a card to a column, or making a new worktree for one: what its agent will be told, and Start or only move.
  type RepoPick = { root: string; name: string; color: number };
  let { board, at, card, column, repos, colorOf, onclose }: { board: Board; at: string; card: Card | null; column: number; repos: RepoPick[]; colorOf: (repo: string) => number; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let picked = $state(column);
  // svelte-ignore state_referenced_locally
  let repo = $state(card?.repo ?? repos[0]?.root ?? "");
  let title = $state("");
  let input = $state("");
  let busy = $state(false);
  let main = $state("main");

  const col = $derived(board.columns.find((k) => k.id === picked) ?? board.columns[0]);
  const from = $derived(card ? board.columns[columnIndex(board.columns, card.columnId)] : undefined);
  const stage = $derived(card && currentStage(card));
  const branch = $derived(card?.branch ?? branchFor(title));
  const segs = $derived(col ? fillPrompt(col.prompt, { input, handoff: card ? handoff(card) : "", branch, main }) : []);
  const files = $derived(card ? [...new Set([...(card.brief ? ["brief.md"] : []), ...card.stages.filter((s) => s.note && s.noteFile).map((s) => s.noteFile)])] : []);
  const live = $derived(stage?.shellId ? shells.all[stage.shellId] : undefined);
  const working = $derived(live && (live.busy || live.asking) ? agentName(stage!.agent) : "");
  let wait = $state(true); // with an agent still working: start this one when it's done, rather than stop it now
  const queue = $derived(!!working && wait);
  // A delivery: what must hold first (checked again on Start), and what its agent will see to
  let chk = $state<DeliveryCheck | null>(null);
  let unpassed = $state<string[]>([]);
  $effect(() => {
    const k = col?.delivers ? card : null;
    chk = null;
    unpassed = [];
    if (!k) return;
    invoke<DeliveryCheck>("strategy_delivery_check", { board: at, card: k.id }).then(async (c) => {
      if (col?.id !== picked) return;
      chk = c;
      const [settings, checks] = await Promise.all([invoke<RepoSettings>("repo_settings_get", { repo: k.repo }).catch(() => null), invoke<Check[]>("check_latest", { repo: k.repo }).catch(() => [] as Check[])]);
      const rows = checkRows(settings?.checks ?? [], checks.filter((x) => x.branch === k.branch), c.tip, 0);
      unpassed = rows.filter((r) => r.state !== "passed").map((r) => r.name);
    }, fail);
  });
  const blocked = $derived(!!col?.delivers && !queue && (!chk || chk.rows.some((r) => !r.ok)));
  const canStart = $derived(!!col?.agent && (col.delivers ? !!card && !blocked : !!card || !!title.trim()));
  const back = $derived(!!from && !!col && columnIndex(board.columns, col.id) < columnIndex(board.columns, from.id));
  const verb = $derived(card ? (from?.id === col?.id ? `Start ${col?.name} again` : `${back ? "Send back" : "Move"} to ${col?.name}`) : "New worktree");

  $effect(() => {
    const r = repo;
    if (r) mainBranch(r).then((b) => b && r === repo && (main = b), () => {});
  });

  async function start() {
    if (!canStart || busy) return;
    busy = true;
    try {
      const req = { board: at, card: card?.id ?? null, new: card ? null : { repo, name: title.trim() }, column: col.id, agent: col.agent, input: input.trim(), prompt: promptText(segs), queue };
      if (await startStage(req, card, col.delivers)) onclose();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function only() {
    if (busy || (!card && !title.trim())) return;
    busy = true;
    try {
      if (card) await invoke("strategy_place", { req: { board: at, repo: card.repo, worktree: card.worktree, title: card.title, column: col.id } });
      else await invoke("strategy_create", { board: at, new: { repo, name: title.trim() }, column: col.id });
      onclose();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  function key(e: KeyboardEvent) {
    if (e.key === "Enter" && e.metaKey) (e.preventDefault(), canStart ? start() : only());
  }
  const autofocus = (el: HTMLElement) => void el.focus();
</script>

{#snippet who(k: Column | undefined)}
  {#if k}
    <span class="who">
      <span class="rnd" style:color={agentProvider[k.agent] ? `var(--usage-${agentProvider[k.agent]})` : undefined}>{#if agentProvider[k.agent]}<ProviderIcon provider={agentProvider[k.agent]} size={16} />{/if}</span>
      <span class="names"><span class="lab">{k.agent ? agentName(k.agent) : "No agent"}</span><span class="mut">{k.name}</span></span>
    </span>
  {/if}
{/snippet}

<svelte:window onkeydown={key} />

<div class="pop" role="dialog" aria-label={verb} tabindex="-1">
  <div class="top">
    <h2>{verb}</h2>
    <button class="icon-btn" type="button" aria-label="Cancel" onclick={onclose}><X size={15} strokeWidth={1.5} /></button>
  </div>
  <div class="seg" role="group" aria-label="Column">
    {#each board.columns as k (k.id)}<button type="button" class:on={k.id === col?.id} aria-pressed={k.id === col?.id} onclick={() => (picked = k.id)}>{k.name}</button>{/each}
  </div>
  {#if card}
    <div class="well">
      <div class="name">
        <span class="where"><span class="repo" style:--rc="var(--repo-{colorOf(card.repo) || 1})"><i class="sq"></i>{card.repo.slice(card.repo.lastIndexOf("/") + 1)}</span><span class="br">{card.branch}</span></span>
        <span class="title">{card.title}</span>
      </div>
      {#if from && from.id !== col?.id}
        <div class="path">{@render who(from)}<span class="arrow"><span></span><ChevronRight size={14} strokeWidth={1.5} /></span>{@render who(col)}</div>
      {/if}
      {#if files.length}
        <div class="files"><span class="mut">Hands over</span>{#each files as f (f)}<span class="file">{f}</span>{/each}</div>
      {/if}
    </div>
  {:else}
    <div class="field-row">
      <span class="lab">Repo</span>
      <div class="picks" role="group" aria-label="Repo">
        {#each repos as r (r.root)}<button type="button" class="pick" class:on={r.root === repo} style:--rc="var(--repo-{r.color || 1})" aria-pressed={r.root === repo} onclick={() => (repo = r.root)}><i class="sq"></i>{r.name}</button>{/each}
      </div>
    </div>
    <div class="field-row">
      <label class="lab" for="sheet-title">Name</label>
      <input id="sheet-title" class="field" bind:value={title} placeholder="What is this worktree for?" use:autofocus />
      <span class="br">{branch} from {main}</span>
    </div>
  {/if}
  {#if working && canStart}
    <div class="field-row">
      <span class="lab">{working} is still working here</span>
      <div class="choice" role="radiogroup" aria-label="When to start">
        <label><input type="radio" name="when" value={true} bind:group={wait} />Start {agentName(col.agent)} when it's done</label>
        <label><input type="radio" name="when" value={false} bind:group={wait} />Stop {working} and start now</label>
      </div>
    </div>
  {/if}
  {#if col?.delivers && col.agent && card}
    <div class="field-row">
      <span class="lab">Before it merges <span class="mut">{agentName(col.agent)} works in the main checkout, and asks you before merging</span></span>
      <ul class="checks">
        {#if !chk}<li class="mut">Checking…</li>{/if}
        {#each chk?.rows ?? [] as r (r.text)}<li class:no={!r.ok}>{#if r.ok}<Tick size={14} strokeWidth={2} />{:else}<X size={14} strokeWidth={2} />{/if}<span>{r.text}</span></li>{/each}
        {#if chk?.conflicts.length}<li class="warn"><TriangleAlert size={14} strokeWidth={1.75} /><span>Conflicts with {chk.target} in {chk.conflicts.join(", ")}. {agentName(col.agent)} resolves them first.</span></li>{/if}
        {#if unpassed.length}<li class="warn"><TriangleAlert size={14} strokeWidth={1.75} /><span>{unpassed.join(", ")} {unpassed.length > 1 ? "haven't" : "hasn't"} passed on this commit. {agentName(col.agent)} runs the checks before merging.</span></li>{/if}
      </ul>
    </div>
  {/if}
  {#if col?.delivers && !card}
    <p class="note">A new worktree has nothing to deliver yet.</p>
  {:else if col?.agent}
    <div class="field-row">
      <label class="lab" for="sheet-input">{col.ask || "Anything to add?"}</label>
      {#if card}<textarea id="sheet-input" class="field" rows="2" bind:value={input} use:autofocus></textarea>{:else}<textarea id="sheet-input" class="field" rows="2" bind:value={input}></textarea>{/if}
    </div>
    <div class="field-row">
      <span class="lab">Prompt <span class="mut">typed into {agentName(col.agent)} for you</span></span>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (it scrolls: the keyboard must reach it) -->
      <div class="prompt" role="group" aria-label="Prompt" tabindex="0">{#each segs as s, i (i)}<span class:tok={s.v}>{s.t}</span>{/each}</div>
    </div>
  {/if}
  <div class="acts">
    {#if canStart || (col?.delivers && col.agent && card)}<button class="btn pri big" type="button" disabled={busy || !canStart} onclick={start}>{queue ? "Queue" : "Start"} {agentName(col.agent)}<kbd>⌘↩</kbd></button>{/if}
    <button class="btn big" type="button" disabled={busy || (!card && !title.trim())} onclick={only}>{card ? "Move without starting" : "Create without starting"}</button>
  </div>
</div>

<style>
  .checks {
    display: flex;
    flex-direction: column;
    gap: 7px;
    margin: 0;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--well);
    font-size: 12.5px;
    line-height: 1.45;
    list-style: none;
  }
  .checks li {
    display: flex;
    gap: 8px;
  }
  .checks :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--diff-add-gutter);
  }
  .checks .no :global(svg) {
    color: var(--ember-tx);
  }
  .checks .warn :global(svg) {
    color: oklch(0.68 0.15 75);
  }
  .well {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px;
    border-radius: 14px;
    background: var(--well);
  }
  .name {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .where {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .title {
    font-size: 14.5px;
    font-weight: 600;
    letter-spacing: -0.012em;
  }
  .path {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .names {
    display: flex;
    flex-direction: column;
    line-height: 1.35;
  }
  .arrow {
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 20px;
    color: var(--muted-foreground);
  }
  .arrow span {
    flex: 1;
    height: 1.5px;
    margin-right: -7px;
    border-radius: 2px;
    background: var(--border-strong);
  }
  .files {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    font-size: 12.5px;
  }
  .files .mut {
    margin-right: 3px;
  }
  .file {
    display: inline-flex;
    align-items: center;
    height: 22px;
    padding: 0 7px;
    border-radius: 6px;
    background: var(--chip);
    box-shadow: var(--sh-chip);
    font-family: var(--font-mono);
    font-size: 11px;
  }
  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .pick {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 11px 0 9px;
    border: 0;
    border-radius: 9px;
    background: none;
    box-shadow: inset 0 0 0 1px var(--border-strong);
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
  }
  .pick.on {
    background: color-mix(in oklab, var(--rc) 10%, var(--chip));
    box-shadow: inset 0 0 0 1.5px var(--rc);
    color: var(--foreground);
    font-weight: 500;
  }
  .note {
    margin: 0;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--ember-bg);
    color: var(--ember-tx);
    font-size: 12.5px;
    line-height: 1.45;
  }
  .prompt {
    max-height: 260px;
    overflow-y: auto;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--well);
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.6;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .tok {
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--gold-soft);
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
  }
</style>
