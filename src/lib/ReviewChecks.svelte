<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { Play, Settings2, Square } from "@lucide/svelte";
  import { checkLines, checkRows, formatCheckLines, parseCheckLines, type Check, type RepoSettings } from "./forum";
  import { fail } from "./forumActions";

  // A review's checks: the repo's commands, what each last did on this branch, and whether that still counts.
  let { at, branch, tip, dirty, hasWorktree, onchange }: { at: string; branch: string; tip: string; dirty: number; hasWorktree: boolean; onchange: () => void } = $props();

  let settings = $state<RepoSettings | null>(null);
  let checks = $state<Check[]>([]);
  let editing = $state(false);
  let text = $state("");
  let shown = $state<number | null>(null); // the check whose output is open
  let log = $state("");

  const rows = $derived(settings ? checkRows(settings.checks, checks, tip, dirty) : []);
  const running = $derived(checks.some((c) => c.status === "running"));

  async function reload() {
    try {
      const [s, list] = await Promise.all([invoke<RepoSettings>("repo_settings_get", { repo: at }), invoke<Check[]>("check_list", { repo: at, branch })]);
      settings = s;
      checks = list;
      if (shown !== null) log = await invoke<string>("check_log", { id: shown });
    } catch (e) {
      await fail(e);
    }
  }
  $effect(() => {
    void at, branch;
    reload();
    const off = listen("tasks-changed", () => reload());
    return () => void off.then((f) => f?.());
  });
  // Output comes in as a check runs, and its end has nothing to wake this up in a window with no events to hear
  $effect(() => {
    if (!running) return;
    const t = setInterval(reload, 1000);
    return () => clearInterval(t);
  });

  async function run(name: string) {
    await invoke("check_run", { repo: at, branch, name }).catch(fail);
    await reload();
    onchange();
  }
  const runAll = () => Promise.all(rows.filter((r) => !r.check || r.check.status !== "running").map((r) => run(r.name)));
  async function cancel(id: number) {
    await invoke("check_cancel", { id }).catch(fail);
    await reload();
  }
  async function toggleLog(id: number) {
    shown = shown === id ? null : id;
    log = shown === null ? "" : await invoke<string>("check_log", { id }).catch(() => "");
  }
  function edit() {
    text = formatCheckLines(settings?.checks ?? []);
    editing = true;
  }
  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!settings) return;
    const next = { ...$state.snapshot(settings), checks: parseCheckLines(text) };
    await invoke("repo_settings_set", { repo: at, settings: next }).catch(fail);
    editing = false;
    await reload();
  }
</script>

<div class="checks">
  <div class="bar">
    {#if rows.length}
      <button type="button" class="btn" onclick={runAll} disabled={!hasWorktree}><Play size={13} strokeWidth={1.5} />Run all</button>
    {/if}
    <button type="button" class="btn" onclick={edit}><Settings2 size={13} strokeWidth={1.5} />Configure</button>
    {#if !hasWorktree}<span class="muted">Checks run in a worktree, and this branch has none yet.</span>{/if}
  </div>
  {#if editing}
    <form onsubmit={save}>
      <textarea bind:value={text} rows="4" spellcheck="false" aria-label="Checks" placeholder={checkLines}></textarea>
      <div class="bar">
        <button type="submit" class="btn primary">Save checks</button>
        <button type="button" class="btn" onclick={() => (editing = false)}>Cancel</button>
      </div>
    </form>
  {/if}
  {#if !rows.length && !editing}
    <p class="empty">No checks yet. Configure the commands that say this repository's work is good, like its tests.</p>
  {:else}
    <ul>
      {#each rows as r (r.name)}
        <li data-check={r.name}>
          <div class="row">
            <span class="state {r.state}" data-state={r.state}>{r.label}</span>
            <span class="name"><b>{r.name}</b><code>{r.command}</code></span>
            {#if r.check}<button type="button" class="btn" onclick={() => toggleLog(r.check!.id)} aria-expanded={shown === r.check.id}>Output</button>{/if}
            {#if r.check?.status === "running"}
              <button type="button" class="btn" onclick={() => cancel(r.check!.id)}><Square size={12} strokeWidth={1.5} />Stop</button>
            {:else}
              <button type="button" class="btn" onclick={() => run(r.name)} disabled={!hasWorktree}><Play size={13} strokeWidth={1.5} />Run</button>
            {/if}
          </div>
          {#if r.check && shown === r.check.id}<pre class="log">{log || "No output."}</pre>{/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .checks {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding-top: 12px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .muted {
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .btn {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn:hover:not(:disabled) {
    background: var(--muted);
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .btn.primary {
    border-color: var(--primary);
    background: var(--primary);
    color: var(--primary-foreground);
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 10px;
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    padding: 7px 9px;
    border: 1px solid var(--input);
    border-radius: 8px;
    background: none;
    color: inherit;
    font-family: var(--font-mono);
    font-size: 12.5px;
    resize: vertical;
  }
  ul {
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: 8px 4px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .state {
    flex: none;
    width: 150px;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .state.passed {
    color: var(--diff-add-gutter);
    font-weight: 600;
  }
  .state.failed {
    color: var(--diff-del-gutter);
    font-weight: 600;
  }
  .name {
    display: flex;
    flex: 1;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .name b {
    font-weight: 600;
  }
  code {
    overflow: hidden;
    color: var(--muted-foreground);
    font-family: var(--font-mono);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .log {
    max-height: 320px;
    margin: 8px 0 0;
    padding: 8px 10px;
    overflow: auto;
    border-radius: 6px;
    background: var(--muted);
    font-family: var(--font-mono);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
