// What the Forum's buttons do beyond asking the backend: starting an agent in a terminal of its own, and telling a running
// one what a review found.
import { invoke } from "@tauri-apps/api/core";
import { message } from "@tauri-apps/plugin-dialog";
import { agentProvider, typeIntoAgent } from "./agents.svelte";
import { feedbackText, taskPrompt, type Comment, type RepoSettings, type Run, type Task } from "./forum";
import * as L from "./layout";
import { pick } from "./QuickPick.svelte";
import { queueInput } from "./Terminal.svelte";
import { paste, taskLaunch } from "./taskLaunch";
import { PROVIDERS, providerName, type Provider } from "./usageStats";
import { openRunDock } from "./forumView.svelte";

type Launcher = { agent: Provider; command: string | null };
type Started = { run: Run; promptPath: string };

const commandOf = (p: Provider) => Object.keys(agentProvider).find((c) => agentProvider[c] === p)!;
export const fail = (e: unknown) => message(String(e), { kind: "error" });

/** What a run is for: a task, or a branch with no task. */
type Target = { taskId: number; repo: string } | { branch: string; repo: string };

/** Pick an agent and start it on `target`, told `prompt`: a worktree is made if there's none, and its terminal opens beside
 * the page. The shell starts when that terminal mounts, and types the command then. Returns whether it started. */
async function startAgent(target: Target, base: string | null, prompt: string, label: string, onstarted: () => void) {
  if (!base) return void (await message("This repository has no main branch to start from.")), false;
  const launchers = await invoke<Launcher[]>("agent_launchers");
  const installed = PROVIDERS.flatMap((p) => launchers.filter((l) => l.agent === p && l.command));
  if (!installed.length) return void (await message("No coding agent is installed.")), false;
  const chosen = await pick(`Start which agent on ${label}?`, installed.map((l) => ({ label: providerName[l.agent], detail: l.command!, value: l.agent })));
  const launcher = installed.find((l) => l.agent === chosen);
  if (!launcher) return false;
  const { setupCmd } = await invoke<RepoSettings>("repo_settings_get", { repo: target.repo });
  const shellId = L.uid();
  const agent = commandOf(launcher.agent);
  const { promptPath, run } = await invoke<Started>("run_start", { req: { ...target, base, agent, shellId, prompt } });
  const { command, steps } = taskLaunch(launcher.agent, launcher.command!, prompt, promptPath, setupCmd);
  queueInput(shellId, command + "\r");
  typeIntoAgent(shellId, agent, steps);
  openRunDock(run, label);
  onstarted();
  return true;
}

export const runTask = (task: Task, main: string | null, onstarted: () => void) =>
  startAgent({ taskId: task.id, repo: task.repo }, main, taskPrompt(task), task.title, onstarted).catch(fail);

type Tell = { repo: string; main: string | null; branch: string; task: Task | null; live: Run | null; text: string; onchange: () => void };

/** Tell the agent on this branch something: pasted in when it's next ready, if one is running, else a new one is started on it,
 * told the task as well. Returns whether it was told. */
export async function tellAgent(o: Tell) {
  try {
    if (o.live) return typeIntoAgent(o.live.shellId, o.live.agent, [{ when: "ready", keys: [paste(o.text), "\r"] }]), true;
    if (o.task) return await startAgent({ taskId: o.task.id, repo: o.repo }, o.main, `${taskPrompt(o.task)}\n\n${o.text}`, o.task.title, o.onchange);
    return await startAgent({ branch: o.branch, repo: o.repo }, o.main, `You're working on the branch ${o.branch}, in a worktree of its own. Commit your work here as you go. Don't merge or push it.\n\n${o.text}`, o.branch, o.onchange);
  } catch (e) {
    await fail(e);
    return false;
  }
}

/** Tell the agent on this branch what the review found. The comments then count as sent. */
export async function sendFeedback(o: Omit<Tell, "text"> & { comments: Comment[] }) {
  if (!(await tellAgent({ ...o, text: feedbackText(o.comments) }))) return;
  await invoke("comment_mark_sent", { repo: o.repo, ids: o.comments.map((c) => c.id) }).catch(fail);
  o.onchange();
}
