// What Strategy's buttons do beyond asking the backend: starting a column's agent in a terminal of its own, opening a card's
// terminal beside the board, and answering its agent from the card.
import { invoke } from "@tauri-apps/api/core";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { agentProvider, shells, typeIntoAgent } from "./agents.svelte";
import type { RepoSettings } from "./forum";
import { openDock } from "./forumView.svelte";
import * as L from "./layout";
import { currentStage, type Card, type StageStarted } from "./strategy";
import { queueInput } from "./Terminal.svelte";
import { taskLaunch } from "./taskLaunch";
import { providerName, type Provider } from "./usageStats";

export const fail = (e: unknown) => message(String(e), { kind: "error" });
export const agentName = (cmd: string) => (agentProvider[cmd] ? providerName[agentProvider[cmd]] : cmd);
const under = (p: string, dir: string) => p === dir || p.startsWith(dir + "/");

export type StartReq = { board: string; card: number | null; new: { repo: string; name: string } | null; column: number; agent: string; input: string; prompt: string };

/** Agents in `card`'s worktree other than its own (one started from the + button, say): starting beside them is asked first. */
export function othersIn(card: Card) {
  const mine = currentStage(card)?.shellId;
  return Object.entries(shells.all).flatMap(([id, s]) => (s.agent && id !== mine && under(s.cwd, card.worktree) ? [agentName(s.agent)] : []));
}

/** Start a column's agent: the backend ends the card's last one and records the run, then its command is typed into a fresh
 * shell, which starts when its terminal opens beside the board. Returns what started, or null if it didn't. */
export async function startStage(req: StartReq, card: Card | null) {
  const others = card ? othersIn(card) : [];
  if (others.length && !(await ask(`${others.join(" and ")} ${others.length > 1 ? "are" : "is"} also running in this worktree, from a pane. Start ${agentName(req.agent)} beside ${others.length > 1 ? "them" : "it"}?`, { kind: "warning" }))) return null;
  const provider = agentProvider[req.agent] as Provider | undefined;
  const launchers = await invoke<{ agent: Provider; command: string | null }[]>("agent_launchers");
  const launcher = launchers.find((l) => l.agent === provider && l.command);
  if (!provider || !launcher) return void (await message(`${agentName(req.agent)} isn't installed.`)), null;
  const shellId = L.uid();
  const r = await invoke<StageStarted>("strategy_start", { req: { ...req, shellId } });
  if (!r.promptPath) return r;
  const setup = r.setup ? ((await invoke<RepoSettings>("repo_settings_get", { repo: r.card.repo }).catch(() => null))?.setupCmd ?? "") : "";
  const { command, steps } = taskLaunch(provider, launcher.command!, r.prompt, r.promptPath, setup);
  queueInput(shellId, command + "\r");
  typeIntoAgent(shellId, req.agent, steps);
  openDock({ id: shellId, agent: req.agent, cwd: r.stage.dir, label: r.card.title });
  return r;
}

/** The card's terminal beside the board, if its shell is still there: opening one that isn't would start an empty shell. */
export function openCard(card: Card) {
  const s = currentStage(card);
  if (!s?.shellId || !shells.all[s.shellId]) return false;
  openDock({ id: s.shellId, agent: s.agent, cwd: s.dir || card.worktree, label: card.title });
  return true;
}

/** Allow or Deny the approval its agent shows, as the pane's header does: only if it's still the one the card showed. */
export const answer = (shellId: string, allow: boolean) => invoke("pty_answer", { id: shellId, allow, about: shells.all[shellId]?.about ?? null }).catch(() => {});
