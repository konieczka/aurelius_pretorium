<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { ChevronLeft, ChevronRight, X } from "@lucide/svelte";
  import { agentProvider } from "./agents.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { columnIndex, type Board, type Column } from "./strategy";
  import { agentName, fail } from "./strategyActions";
  import type { Provider } from "./usageStats";

  // A column's settings: its name, its agent and what that agent is told. Prompts live in the app, never in a repo.
  let { board, at, column, onclose, onmoved }: { board: Board; at: string; column: Column | null; onclose: () => void; onmoved: () => void } = $props();

  // svelte-ignore state_referenced_locally
  const draft = $state<Column>(column ? { ...column } : { id: 0, pos: 0, name: "", agent: "claude", prompt: "", ask: "", note: "", backTo: null, delivers: false });
  let busy = $state(false);
  let installed = $state<string[]>([]);
  invoke<{ agent: Provider; command: string | null }[]>("agent_launchers").then(
    (ls) => (installed = Object.keys(agentProvider).filter((cmd) => ls.some((l) => l.agent === agentProvider[cmd] && l.command))),
    () => {},
  );
  // The installed agents, and the column's own even if it isn't any more
  const agents = $derived([...new Set([...installed, ...(column?.agent ? [column.agent] : [])])]);

  const i = $derived(column ? columnIndex(board.columns, column.id) : -1);
  const others = $derived(board.columns.filter((k) => k.id !== draft.id));
  const before = $derived(column ? board.columns[i - 1] : board.columns.at(-1));
  const cards = $derived(column ? board.cards.filter((c) => c.columnId === column.id).length : 0);
  const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 32);
  const noteFor = $derived(draft.note.trim() || (slug(draft.name) || "notes") + ".md");

  async function save() {
    if (busy || !draft.name.trim()) return;
    busy = true;
    try {
      await invoke("strategy_column_save", { board: at, column: { ...draft, note: draft.agent ? noteFor : draft.note.trim() } });
      onclose();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  const move = (delta: number) => invoke("strategy_column_move", { board: at, id: column!.id, delta }).then(onmoved, fail);
  async function remove() {
    const where = cards ? ` Its ${cards > 1 ? `${cards} worktrees go` : "worktree goes"} to "Not in a column"; notes and history stay.` : "";
    if (!(await ask(`Remove the ${column!.name} column?${where}`, { kind: "warning", okLabel: "Remove" }))) return;
    try {
      await invoke("strategy_column_remove", { board: at, id: column!.id });
      onclose();
    } catch (e) {
      fail(e);
    }
  }
  const key = (e: KeyboardEvent) => e.key === "Enter" && e.metaKey && (e.preventDefault(), save());
  const autofocus = (el: HTMLInputElement) => void (el.focus(), el.select());
</script>

<svelte:window onkeydown={key} />

<div class="pop" role="dialog" aria-label={column ? `${column.name} settings` : "New column"} tabindex="-1">
  <div class="top">
    <h2>{column ? `${column.name} settings` : "New column"}</h2>
    {#if column}
      <button class="icon-btn" type="button" aria-label="Move left" title="Move left" disabled={i <= 0} onclick={() => move(-1)}><ChevronLeft size={15} strokeWidth={1.5} /></button>
      <button class="icon-btn" type="button" aria-label="Move right" title="Move right" disabled={i >= board.columns.length - 1} onclick={() => move(1)}><ChevronRight size={15} strokeWidth={1.5} /></button>
    {/if}
    <button class="icon-btn" type="button" aria-label="Cancel" onclick={onclose}><X size={15} strokeWidth={1.5} /></button>
  </div>
  <div class="field-row">
    <label class="lab" for="col-name">Name</label>
    <input id="col-name" class="field" bind:value={draft.name} maxlength="40" use:autofocus />
  </div>
  <div class="field-row">
    <span class="lab">Agent</span>
    <div class="seg" role="radiogroup" aria-label="Agent">
      {#each agents as a (a)}
        <button type="button" role="radio" class:on={draft.agent === a} aria-checked={draft.agent === a} onclick={() => (draft.agent = a)}><ProviderIcon provider={agentProvider[a]} size={13} />{agentName(a)}</button>
      {/each}
      <button type="button" role="radio" class:on={!draft.agent} aria-checked={!draft.agent} onclick={() => (draft.agent = "")}>None</button>
    </div>
  </div>
  {#if draft.agent}
    <div class="field-row">
      <label class="lab" for="col-ask">Question when a worktree moves here</label>
      <input id="col-ask" class="field" bind:value={draft.ask} placeholder="Anything to add?" />
    </div>
    <div class="field-row">
      <label class="lab" for="col-prompt">Prompt</label>
      <textarea id="col-prompt" class="field mono" rows="7" bind:value={draft.prompt}></textarea>
      <span class="mut">
        <code>{"{input}"}</code> is the answer to the question, <code>{"{handoff}"}</code> where the notes before it are, <code>{"{branch}"}</code> and <code>{"{main}"}</code> the branches. A paragraph left empty goes. Pretorium adds where to write the note and how to report.
      </span>
    </div>
    <div class="pair">
      <div class="field-row">
        <label class="lab" for="col-note">Its note</label>
        <input id="col-note" class="field mono" bind:value={draft.note} placeholder={noteFor} />
      </div>
      <div class="field-row">
        <label class="lab" for="col-back">If it finds a problem, send back to</label>
        <select id="col-back" class="field" bind:value={draft.backTo}>
          <option value={null}>{before ? `${before.name}, the one before` : "Nowhere"}</option>
          {#each others as k (k.id)}<option value={k.id}>{k.name}</option>{/each}
        </select>
      </div>
    </div>
  {/if}
  <label class="check"><input type="checkbox" bind:checked={draft.delivers} />Its agent merges into main and cleans up (Delivery)</label>
  <div class="acts">
    <button class="btn pri big" type="button" disabled={busy || !draft.name.trim()} onclick={save}>{column ? "Save" : "Add column"}<kbd>⌘↩</kbd></button>
    <button class="btn big" type="button" onclick={onclose}>Cancel</button>
    {#if column}<button class="btn big rm" type="button" disabled={board.columns.length < 2} title={board.columns.length < 2 ? "A board needs one column at least" : undefined} onclick={remove}>Remove</button>{/if}
  </div>
</div>

<style>
  .seg button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .field.mono {
    font-family: var(--font-mono);
    font-size: 12px;
  }
  code {
    font-family: var(--font-mono);
    font-size: 11px;
  }
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    cursor: pointer;
  }
  .check input {
    margin: 0;
    accent-color: var(--primary);
  }
  .rm {
    margin-left: auto;
    color: var(--ember-tx);
  }
</style>
