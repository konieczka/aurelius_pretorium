<script module lang="ts">
  const fetched = new Map<string, number>(); // repo → when it was last fetched, across tab switches
</script>

<script lang="ts">
  // The GitHub remote's branches, from git itself (no API): fetched at most once a minute while shown, each with how
  // far it is from the default branch, its pull request, and the agent working on it.
  import { ask } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { GitBranch } from "@lucide/svelte";
  import { shells } from "./agents.svelte";
  import { reviewStatus, type Run } from "./forum";
  import { ago, type GhView } from "./gh";

  let { repo, view, runs, worktrees, onopen }: { repo: string; view: GhView; runs: Run[]; worktrees: Record<string, string>; onopen: (n: number) => void } = $props();

  type Branch = { name: string; tip: string; time: number; subject: string; ahead: number; behind: number };
  let list = $state<Branch[] | null>(null);
  let error = $state("");
  let note = $state("");
  const git = (args: string[]) => invoke<string>("git", { cwd: repo, args });
  const remote = $derived(view.remote?.name ?? "origin");
  const main = $derived(view.data?.defaultBranchRef?.name ?? "main");

  async function load(force = false) {
    try {
      if (force || Date.now() - (fetched.get(repo) ?? 0) > 60_000) {
        fetched.set(repo, Date.now());
        await git(["fetch", "--prune", "--quiet", remote]).catch((e) => (note = `Couldn't fetch: ${e}`));
      }
      const out = await git(["for-each-ref", "--sort=-committerdate", "--count=60", "--format=%(refname:lstrip=3)%09%(objectname)%09%(committerdate:unix)%09%(subject)", `refs/remotes/${remote}`]);
      const rows = out.split("\n").filter(Boolean).map((l) => l.split("\t")).filter(([n]) => n && n !== "HEAD");
      list = await Promise.all(
        rows.map(async ([name, tip, time, subject]) => {
          const [behind, ahead] = name === main ? [0, 0] : (await git(["rev-list", "--left-right", "--count", `${remote}/${main}...${remote}/${name}`]).catch(() => "0\t0")).trim().split(/\s+/).map(Number);
          return { name, tip, time: Number(time), subject: subject ?? "", ahead, behind };
        }),
      );
      error = "";
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void repo;
    void remote;
    load();
  });

  const prOf = (b: string) => view.data && ([...view.data.open.nodes, ...view.data.done.nodes].find((p) => p.headRefName === b) ?? null);
  const agentOn = (b: string) => {
    const live = runs.find((r) => r.branch === b && !r.endedAt);
    return live ? `${live.agent}${(() => { const s = reviewStatus(live, shells.all[live.shellId], false); return s ? ` · ${s.label}` : ""; })()}` : "";
  };
  async function remove(b: Branch) {
    if (!(await ask(`Delete ${b.name} on GitHub (${remote})? Its commits stay wherever else they are.`, { title: "Delete branch", kind: "warning" }))) return;
    try {
      await git(["push", remote, "--delete", b.name]);
      note = `Deleted ${b.name} on ${remote}.`;
      await load();
    } catch (e) {
      note = String(e);
    }
  }
</script>

{#if note}<p class="note">{note}</p>{/if}
{#if error}
  <p class="empty">Couldn't read {remote}'s branches: {error}</p>
{:else if !list}
  <p class="empty">Fetching {remote}…</p>
{:else if !list.length}
  <p class="empty">{remote} has no branches yet.</p>
{:else}
  <ul>
    {#each list as b (b.name)}
      {@const pr = prOf(b.name)}
      {@const agent = agentOn(b.name)}
      <li>
        <span class="glyph"><GitBranch size={15} strokeWidth={1.5} /></span>
        <span class="main">
          <b>{b.name}</b>
          <span class="meta">
            {#if b.name === main}<span>default</span>{:else}<span title="Commits ahead of / behind {main}">↑{b.ahead} ↓{b.behind}</span>{/if}
            <span>{b.subject} · {ago(b.time * 1000)} ago</span>
            {#if worktrees[b.name]}<span title={worktrees[b.name]}>worktree {worktrees[b.name].slice(worktrees[b.name].lastIndexOf("/") + 1)}</span>{/if}
          </span>
        </span>
        <span class="side">
          {#if agent}<span class="agent">{agent}</span>{/if}
          {#if pr}<button type="button" class="link" onclick={() => onopen(pr.number)}>#{pr.number} {pr.state === "MERGED" ? "merged" : pr.state === "CLOSED" ? "closed" : "open"}</button>{/if}
          {#if b.name !== main && !(pr && pr.state === "OPEN")}<button type="button" class="link quiet" onclick={() => remove(b)}>Delete</button>{/if}
        </span>
      </li>
    {/each}
  </ul>
{/if}

<style>
  ul {
    margin: 0;
    padding: 12px 0 0;
    list-style: none;
  }
  li {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 10px 4px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }
  .glyph {
    padding-top: 1px;
    color: var(--muted-foreground);
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  b {
    font-family: var(--font-mono);
    font-weight: 600;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .side {
    display: flex;
    flex: none;
    gap: 10px;
    align-items: center;
    font-size: 12px;
  }
  .agent {
    color: var(--foreground);
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--foreground);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .link.quiet {
    color: var(--muted-foreground);
  }
  .note {
    margin: 12px 0 0;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .empty {
    margin: 32px 0;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
</style>
