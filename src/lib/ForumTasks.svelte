<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { GitBranch, Play, Plus, Settings2, SquareTerminal, Undo2, X } from "@lucide/svelte";
  import { shells } from "./agents.svelte";
  import { latestRun, taskStatus, type RepoSettings, type Task } from "./forum";
  import { fail, runTask } from "./forumActions";
  import type { ForumData } from "./forumGit";
  import { openReview, openRunDock } from "./forumView.svelte";
  import { prompt } from "./QuickPick.svelte";

  let { data, onchange }: { data: ForumData; onchange: () => void } = $props();

  let adding = $state(false);
  let title = $state("");
  let body = $state("");

  const aheadOf = (t: Task) => data.reviews.some((r) => r.task?.id === t.id && (r.ahead || r.dirty > 0));
  const reviewable = (t: Task) => data.reviews.some((r) => r.task?.id === t.id);

  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!title.trim()) return;
    try {
      await invoke<Task>("task_create", { repo: data.repo, title, body });
      title = body = "";
      adding = false;
      onchange();
    } catch (err) {
      await fail(err);
    }
  }

  async function setState(t: Task, state: Task["state"]) {
    await invoke("task_set_state", { repo: data.repo, id: t.id, state }).catch(fail);
    onchange();
  }

  /** The repo's setup command: what a fresh worktree needs before an agent can work in it, like installing dependencies. */
  async function editSetup() {
    try {
      const settings = await invoke<RepoSettings>("repo_settings_get", { repo: data.repo });
      const v = await prompt("Command to run in a new worktree before its agent starts (e.g. bun install)", settings.setupCmd);
      if (v !== null) await invoke("repo_settings_set", { repo: data.repo, settings: { ...settings, setupCmd: v } });
    } catch (err) {
      await fail(err);
    }
  }
</script>

<div class="bar">
  <button type="button" class="btn" onclick={() => (adding = !adding)} aria-expanded={adding}><Plus size={14} strokeWidth={1.5} />New task</button>
  <button type="button" class="btn" onclick={editSetup} title="What a fresh worktree needs before its agent starts"><Settings2 size={14} strokeWidth={1.5} />Setup command</button>
</div>

{#if adding}
  <form onsubmit={create}>
    <!-- svelte-ignore a11y_autofocus -->
    <input bind:value={title} placeholder="What needs doing?" aria-label="Task title" autofocus spellcheck="false" />
    <textarea bind:value={body} rows="4" placeholder="What the agent should know: goals, files, how to tell it's done" aria-label="Task description"></textarea>
    <p class="note">Each task gets its own branch and worktree. Agents run on this Mac with your logins, and share its ports, so two dev servers on one port will clash.</p>
    <div class="acts">
      <button type="submit" class="btn primary" disabled={!title.trim()}>Create task</button>
      <button type="button" class="btn" onclick={() => (adding = false)}>Cancel</button>
    </div>
  </form>
{/if}

{#if !data.tasks.length}
  {#if !adding}<p class="empty">No tasks yet. A task is work for an agent, done on a branch of its own for you to review.</p>{/if}
{:else}
  <ul>
    {#each data.tasks as t (t.id)}
      {@const run = latestRun(data.runs, t.id)}
      {@const live = run && !run.endedAt ? run : null}
      {@const status = taskStatus(t, run, run ? shells.all[run.shellId] : undefined, aheadOf(t), !!t.branch && data.conflicted.has(t.branch))}
      <li class:closed={t.state !== "open"} data-task={t.title}>
        <span class="status {status.id}" data-status={status.id}>{status.label}</span>
        <span class="main">
          <b><span class="num">L-{t.num}</span> {t.title}</b>
          {#if t.branch}<span class="meta"><GitBranch size={12} strokeWidth={1.5} />{t.branch}</span>{/if}
        </span>
        <span class="row-acts">
          {#if live}
            <button type="button" class="btn" onclick={() => openRunDock(live, t.title)} aria-label="Open L-{t.num}'s terminal"><SquareTerminal size={13} strokeWidth={1.5} />Terminal</button>
          {:else if t.state === "open"}
            <button type="button" class="btn" onclick={() => runTask(t, data.main, onchange)} aria-label="Run L-{t.num}"><Play size={13} strokeWidth={1.5} />{run ? "Run again" : "Run"}</button>
          {/if}
          {#if t.mergedSha && t.branch}<button type="button" class="btn" onclick={() => openReview(t.branch!)} aria-label="Clean up L-{t.num}">Clean up</button>{/if}
          {#if reviewable(t)}<button type="button" class="btn" onclick={() => openReview(t.branch!)} aria-label="Review L-{t.num}">Review</button>{/if}
          {#if t.state === "open" && !live}
            <button type="button" class="icon-btn" onclick={() => setState(t, "dropped")} title="Drop this task: its branch and worktree stay" aria-label="Drop L-{t.num}"><X size={14} strokeWidth={1.5} /></button>
          {:else if t.state === "dropped"}
            <button type="button" class="icon-btn" onclick={() => setState(t, "open")} title="Bring this task back" aria-label="Reopen L-{t.num}"><Undo2 size={14} strokeWidth={1.5} /></button>
          {/if}
        </span>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .bar {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }
  .btn {
    display: inline-flex;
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
    margin-top: 12px;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  input,
  textarea {
    box-sizing: border-box;
    width: 100%;
    padding: 7px 9px;
    border: 1px solid var(--input);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 13px;
    resize: vertical;
  }
  .note {
    margin: 0;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .acts {
    display: flex;
    gap: 8px;
  }
  ul {
    margin: 12px 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 4px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }
  li.closed .main {
    opacity: 0.6;
  }
  .status {
    flex: none;
    width: 72px;
    color: var(--muted-foreground);
    font-size: 11.5px;
  }
  /* What needs you stands out, as in Fleet. The rest stays quiet. */
  .status.needs-you {
    color: oklch(0.6 0.17 50);
    font-weight: 600;
  }
  .status.conflicts {
    color: var(--diff-del-gutter);
    font-weight: 600;
  }
  .status.ready {
    color: var(--diff-add-gutter);
    font-weight: 600;
  }
  .status.didnt-start {
    color: var(--diff-del-gutter);
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  b {
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .num {
    color: var(--muted-foreground);
    font-weight: 400;
  }
  .meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--muted-foreground);
    font-family: var(--font-mono);
    font-size: 12px;
  }
  .row-acts {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
