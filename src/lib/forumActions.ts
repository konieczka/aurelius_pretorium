// What the Forum's buttons do beyond asking the backend: starting an agent on a task, in a terminal of its own.
import { invoke } from "@tauri-apps/api/core";
import { message } from "@tauri-apps/plugin-dialog";
import { agentProvider, typeIntoAgent } from "./agents.svelte";
import { taskPrompt, type RepoSettings, type Run, type Task } from "./forum";
import * as L from "./layout";
import { pick } from "./QuickPick.svelte";
import { queueInput } from "./Terminal.svelte";
import { taskLaunch } from "./taskLaunch";
import { PROVIDERS, providerName, type Provider } from "./usageStats";
import { openRunDock } from "./forumView.svelte";

type Launcher = { agent: Provider; command: string | null };
type Started = { task: Task; run: Run; promptPath: string };

const commandOf = (p: Provider) => Object.keys(agentProvider).find((c) => agentProvider[c] === p)!;
export const fail = (e: unknown) => message(String(e), { kind: "error" });

/** Pick an agent and start it on `task`: its worktree is made if it has none, and its terminal opens beside the page. The
 * shell starts when that terminal mounts, and types the command then. */
export async function runTask(task: Task, main: string | null, onstarted: () => void) {
  try {
    if (!main) return void (await message("This repository has no main branch to start a task from."));
    const launchers = await invoke<Launcher[]>("agent_launchers");
    const installed = PROVIDERS.flatMap((p) => launchers.filter((l) => l.agent === p && l.command));
    if (!installed.length) return void (await message("No coding agent is installed."));
    const chosen = await pick(`Run T-${task.num} with which agent?`, installed.map((l) => ({ label: providerName[l.agent], detail: l.command!, value: l.agent })));
    const launcher = installed.find((l) => l.agent === chosen);
    if (!launcher) return;
    const { setupCmd } = await invoke<RepoSettings>("repo_settings_get", { repo: task.repo });
    const shellId = L.uid();
    const prompt = taskPrompt(task);
    const { promptPath, run } = await invoke<Started>("run_start", { req: { taskId: task.id, base: main, agent: commandOf(launcher.agent), shellId, prompt } });
    const { command, steps } = taskLaunch(launcher.agent, launcher.command!, prompt, promptPath, setupCmd);
    queueInput(shellId, command + "\r");
    typeIntoAgent(shellId, commandOf(launcher.agent), steps);
    openRunDock(run, task.title);
    onstarted();
  } catch (e) {
    await fail(e);
  }
}
