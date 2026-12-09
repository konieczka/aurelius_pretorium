<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ask, message } from "@tauri-apps/plugin-dialog";
  import { GitMerge, Trash2, TriangleAlert, Wand2 } from "@lucide/svelte";
  import { checkRows, mergeBlock, resolvePrompt, type Check, type Mergeable, type RepoSettings, type Run, type Task } from "./forum";
  import { fail, tellAgent } from "./forumActions";
  import { closeReview } from "./forumView.svelte";
  import { prompt } from "./QuickPick.svelte";
  import { disposeTerm } from "./Terminal.svelte";

  // The foot of a review: whether this work can go in, and putting it in.
  let { at, main, mainTip, branch, tip, uncommitted, hasWork, live, task, runs, onchange }: { at: string; main: string; mainTip: string; branch: string; tip: string; uncommitted: number; hasWork: boolean; live: Run | null; task: Task | null; runs: Run[]; onchange: () => void } = $props();

  let verdict = $state<Mergeable | null>(null);
  let error = $state(""); // why it can't tell: an old git, say
  let settings = $state<RepoSettings | null>(null);
  let checks = $state<Check[]>([]);
  let justMerged = $state("");
  const merged = $derived(justMerged || task?.mergedSha || "");
  let busy = $state(false);

  const unsettled = $derived(settings ? checkRows(settings.checks, checks, tip, uncommitted).filter((r) => r.state !== "passed") : []);
  const block = $derived(verdict ? mergeBlock(verdict, uncommitted, !!tip, hasWork) : null);

  $effect(() => {
    const [a, m, t] = [at, main, tip];
    void mainTip;
    if (!t) return;
    let dead = false;
    invoke<Mergeable>("review_mergeable", { repo: a, target: m, tip: t }).then(
      (s) => {
        if (!dead) (verdict = s), (error = "");
      },
      (e) => {
        if (!dead) (verdict = null), (error = String(e));
      },
    );
    return () => (dead = true);
  });
  async function loadChecks() {
    const [s, c] = await Promise.all([invoke<RepoSettings>("repo_settings_get", { repo: at }), invoke<Check[]>("check_list", { repo: at, branch })]);
    settings = s;
    checks = c;
  }
  $effect(() => {
    void at, branch;
    loadChecks().catch(fail);
    const off = listen("tasks-changed", () => loadChecks().catch(() => {}));
    return () => void off.then((f) => f?.());
  });

  async function merge(squash: boolean) {
    if (live && !(await ask("An agent is still running on this branch. Merge what it has committed so far?"))) return;
    if (unsettled.length && !(await ask(`Not every check has passed on this commit (${unsettled.map((r) => `${r.name}: ${r.label.toLowerCase()}`).join(", ")}). Merge anyway?`))) return;
    const message = await prompt(`Message for the ${squash ? "squashed commit" : "merge commit"}`, task ? `L-${task.num}: ${task.title}` : `Merge ${branch}`);
    if (!message) return;
    busy = true;
    try {
      justMerged = await invoke<string>("review_merge", { req: { repo: at, target: main, branch, expectedTip: tip, squash, message, allowLive: !!live } });
      onchange();
    } catch (e) {
      await fail(e);
    } finally {
      busy = false;
    }
  }

  /** The work is in: its worktree, branch and terminals have done their job. */
  async function cleanUp() {
    const shells = runs.filter((r) => r.branch === branch).map((r) => r.shellId);
    busy = true;
    try {
      await Promise.all(shells.map((id) => (disposeTerm(id, false), invoke("pty_kill", { id }).catch(() => {}))));
      const kept = await invoke<string | null>("review_cleanup", { repo: at, target: main, branch });
      if (kept) await message(`Its ignored files (.env and the like) are kept in ${kept}.`);
      onchange();
      closeReview();
    } catch (e) {
      await fail(e);
    } finally {
      busy = false;
    }
  }

  const resolve = () => verdict && tellAgent({ repo: at, main, branch, task, live, text: resolvePrompt(main, verdict.conflicts), onchange });
</script>

<div class="merge-box" class:merged={!!merged}>
  {#if merged}
    <p data-merge="merged"><GitMerge size={14} strokeWidth={1.5} />Merged into {main} as <code>{merged.slice(0, 8)}</code>.</p>
    <button type="button" class="btn" onclick={cleanUp} disabled={busy}><Trash2 size={13} strokeWidth={1.5} />Remove worktree and branch</button>
  {:else if error}
    <p data-merge="unknown"><TriangleAlert size={14} strokeWidth={1.5} />{error}</p>
  {:else if !verdict}
    <p class="muted">Checking whether this can merge…</p>
  {:else if verdict.conflicts.length}
    <p data-merge="conflicts"><TriangleAlert size={14} strokeWidth={1.5} />Conflicts with {main} in {verdict.conflicts.join(", ")}.</p>
    <button type="button" class="btn" onclick={resolve}><Wand2 size={13} strokeWidth={1.5} />Have an agent resolve them</button>
  {:else}
    <div class="note">
      {#if block}
        <p data-merge="blocked"><TriangleAlert size={14} strokeWidth={1.5} />{block}</p>
      {:else}
        <p data-merge="ready">
          <GitMerge size={14} strokeWidth={1.5} />Can merge into {main}{#if unsettled.length} · {unsettled.length} check{unsettled.length === 1 ? "" : "s"} not passed{/if}.
        </p>
        <p class="muted">{verdict.targetAt ? `Merges in ${verdict.targetAt}, where ${main} is checked out.` : `${main} isn't checked out anywhere, so this makes the commit directly: its git hooks won't run.`}</p>
      {/if}
    </div>
    <button type="button" class="btn primary" onclick={() => merge(false)} disabled={busy || !!block}>Merge</button>
    <button type="button" class="btn" onclick={() => merge(true)} disabled={busy || !!block}>Squash and merge</button>
  {/if}
</div>

<style>
  .merge-box {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12.5px;
  }
  .note {
    flex: 1;
    min-width: 0;
  }
  p {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .muted {
    color: var(--muted-foreground);
    font-size: 11.5px;
  }
  code {
    font-family: var(--font-mono);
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
</style>
