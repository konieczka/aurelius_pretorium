// What Strategy's buttons do beyond asking the backend: starting a column's agent in a terminal of its own, opening a card's
// terminal beside the board, and answering its agent from the card.
import { invoke } from "@tauri-apps/api/core";
import { tick } from "svelte";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { agentProvider, shells, typeIntoAgent } from "./agents.svelte";
import type { RepoSettings } from "./forum";
import { closeDock, dock, openDock, type Docked } from "./forumView.svelte";
import { adoptTerminal, dropTab } from "./state.svelte";
import * as L from "./layout";
import { currentStage, type Card, type StageStarted } from "./strategy";
import { queueInput, startHidden } from "./Terminal.svelte";
import { resumeCommand, taskLaunch, type Resume } from "./taskLaunch";
import { boardOfTab, showTab } from "./workspaces.svelte";
import { providerName, type Provider } from "./usageStats";

export const fail = (e: unknown) => message(String(e), { kind: "error" });
export const agentName = (cmd: string) => (agentProvider[cmd] ? providerName[agentProvider[cmd]] : cmd);
const under = (p: string, dir: string) => p === dir || p.startsWith(dir + "/");

export type StartReq = { board: string; card: number | null; new: { repo: string; name: string } | null; column: number; agent: string; input: string; prompt: string; queue?: boolean };
type Launcher = { provider: Provider; command: string };

/** Agents in `card`'s worktree other than its own (one started from the + button, say): starting beside them is asked first. */
/** Agents from elsewhere in the card's worktree; for a delivery, in the main checkout too, where it merges.
 * shortcut: a worktree kept inside the main checkout's folder counts as the main checkout; most are beside it. */
export function othersIn(card: Card, delivery = false) {
  const mine = currentStage(card)?.shellId;
  const here = (cwd: string) => under(cwd, card.worktree) || (delivery && under(cwd, card.repo));
  return Object.entries(shells.all).flatMap(([id, s]) => (s.agent && id !== mine && here(s.cwd) ? [agentName(s.agent)] : []));
}

/** Start a column's agent: the backend ends the card's last one and records the run, then its command is typed into a fresh
 * shell, which starts when its terminal opens beside the board. Returns what started, or null if it didn't. */
export async function startStage(req: StartReq, card: Card | null, delivery = false) {
  const others = card ? othersIn(card, delivery) : [];
  const where = delivery ? "this worktree or the main checkout" : "this worktree";
  if (others.length && !(await ask(`${others.join(" and ")} ${others.length > 1 ? "are" : "is"} also running in ${where}, from a pane. Start ${agentName(req.agent)} beside ${others.length > 1 ? "them" : "it"}?`, { kind: "warning" }))) return null;
  const launcher = await launcherOf(req.agent);
  if (!launcher) return void (await message(`${agentName(req.agent)} isn't installed.`)), null;
  const old = card && currentStage(card)?.shellId;
  const r = await invoke<StageStarted>("strategy_start", { req: { ...req, shellId: L.uid() } });
  if (r.promptPath) await launch(r, launcher, old, true);
  return r;
}

async function launcherOf(agent: string): Promise<Launcher | null> {
  const provider = agentProvider[agent] as Provider | undefined;
  const launchers = await invoke<{ agent: Provider; command: string | null }[]>("agent_launchers");
  const command = launchers.find((l) => l.agent === provider && l.command)?.command;
  return provider && command ? { provider, command } : null;
}

/** Type a started step's command into its fresh shell: shown beside the board (asked for, or the last agent's was there), or
 * started off screen. */
async function launch(r: StageStarted, l: Launcher, old: string | null | undefined, show: boolean) {
  const shellId = r.stage.shellId!;
  // The last agent's pane, if it was opened as one: its shell is gone, and a reload would start that agent again.
  // shortcut: only a pane on this window's board, the usual place; one on another board stays until closed by hand.
  if (old) dropTab(old);
  const setup = r.setup ? ((await invoke<RepoSettings>("repo_settings_get", { repo: r.card.repo }).catch(() => null))?.setupCmd ?? "") : "";
  const { command, steps } = taskLaunch(l.provider, l.command, r.prompt, r.promptPath!, setup, r.addDir ?? "");
  queueInput(shellId, command + "\r");
  typeIntoAgent(shellId, r.stage.agent, steps);
  if (show || (old && dock.shell?.id === old)) openDock({ id: shellId, agent: r.stage.agent, cwd: r.stage.dir, label: r.card.title, card: r.card.id });
  else startHidden(shellId, r.stage.dir);
}

type Queued = { board: string; stage: number; agent: string; beforeState: string | null; beforeShell: string | null };

/** Start what waited its turn, once the agent before it has reported done and gone quiet. Every window looks, whichever
 * workspace it shows; the backend lets one of them start it. Anything else before it (a problem, the agent quit) and it
 * doesn't start by itself: the card says so. */
export function watchQueue() {
  const failed = new Set<number>(); // shortcut: a start the backend refused isn't tried again until a reload; the card still says Queued
  let looking = false;
  const t = setInterval(async () => {
    if (looking) return;
    looking = true;
    try {
      for (const q of await invoke<Queued[]>("strategy_queued")) {
        const before = q.beforeShell ? shells.all[q.beforeShell] : undefined;
        if (failed.has(q.stage) || q.beforeState !== "done" || before?.busy || before?.asking) continue;
        const launcher = await launcherOf(q.agent);
        if (!launcher) continue;
        try {
          const r = await invoke<StageStarted | null>("strategy_start_queued", { board: q.board, stage: q.stage });
          if (r?.promptPath) await launch(r, launcher, q.beforeShell, false);
        } catch (e) {
          failed.add(q.stage);
          console.warn("strategy: couldn't start what was queued", e);
        }
      }
    } catch {
      // the backend isn't up: next time
    } finally {
      looking = false;
    }
  }, 2000);
  return () => clearInterval(t);
}

/** The card's agent: its pane if it was opened as one, else its terminal beside the board. With no shell there (the app
 * was restarted, say) the side terminal shows its notes and offers Resume: mounting a terminal would start an empty shell. */
export function openCard(card: Card) {
  const s = currentStage(card);
  if (!s?.shellId) return;
  const pane = boardOfTab(s.shellId);
  if (pane) return void showTab(pane.ws, s.shellId);
  openDock({ id: s.shellId, agent: s.agent, cwd: s.dir || card.worktree, label: card.title, card: card.id, idle: !shells.all[s.shellId] });
}

/** Take the card's agent back to the session it was in, in the same shell, as a new run of the same stage. */
export async function resumeCard(board: string, card: Card) {
  const s = currentStage(card);
  if (!s?.shellId) return;
  const cwd = s.dir || card.worktree;
  const session = await invoke<Resume | null>("agent_resume", { id: s.shellId }).catch(() => null);
  const command = resumeCommand(s.agent, session, cwd);
  if (!command) return void (await message(`${agentName(s.agent)} left no session to go back to. Start it again from the card.`));
  await invoke("strategy_resume", { board, stage: s.id });
  // A shell still there has its terminal already: typed into now. A fresh one types it when its terminal opens.
  if (shells.all[s.shellId]) await invoke("pty_write", { id: s.shellId, data: command + "\r" });
  else queueInput(s.shellId, command + "\r");
  openDock({ id: s.shellId, agent: s.agent, cwd, label: card.title, card: card.id });
}

/** The side terminal's shell in a pane of its own. The dock lets go of its view first, or its cleanup would dispose the
 * one the pane just took. Opening a pane brings the panes back in place of the page. */
export async function openAsPane(d: Docked) {
  closeDock();
  await tick();
  adoptTerminal(d.id, d.cwd, d.agent);
}

/** Allow or Deny the approval its agent shows, as the pane's header does: only if it's still the one the card showed. */
export const answer = (shellId: string, allow: boolean) => invoke("pty_answer", { id: shellId, allow, about: shells.all[shellId]?.about ?? null }).catch(() => {});
