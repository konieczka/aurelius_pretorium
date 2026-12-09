// How each agent is started on a task: the prompt is in a file (see the backend's `write_prompt`), read by the shell when
// it runs the command. OpenCode's first argument is a project, not a prompt, so it's pasted in once it's up.
import type { Step } from "./agents.svelte";
import { quote } from "./review";
import type { Provider } from "./usageStats";

/** Pasted, not typed: a prompt's line breaks would each send it. */
export const paste = (text: string) => `\x1b[200~${text}\x1b[201~`;

/** What to type in a fresh shell to start `agent` (started by `command`) on a task, and what to type into it after. A
 * setup command runs first, and the agent only if it worked. `addDir`: another folder it works in, for the agents that
 * take one (after the prompt: Claude's takes a list, and would take the prompt for one of them). */
export function taskLaunch(agent: Provider, command: string, prompt: string, promptPath: string, setup = "", addDir = ""): { command: string; steps: Step[] } {
  const read = `"$(cat ${quote(promptPath)})"`;
  const start = (c: string) => (setup.trim() ? `${setup.trim()} && ${c}` : c);
  switch (agent) {
    case "claude":
    case "codex":
      return { command: start(`${command} ${read}${addDir ? ` --add-dir ${quote(addDir)}` : ""}`), steps: [] };
    case "grok":
    case "muse":
      return { command: start(`${command} ${read}`), steps: [] };
    case "antigravity":
      return { command: start(`${command} -i ${read}`), steps: [] };
    case "opencode":
      return { command: start(command), steps: [{ when: "ready", keys: [paste(prompt), "\r"] }] };
  }
}

/** The session a tab's agent was in when its shell went away, as the backend keeps it. */
export type Resume = { agent: string; id: string; cwd: string };

/** What to type in a fresh shell, started in `cwd`, to take `agent` back to session `r`. Sessions are filed under the
 * folder they started in, which isn't where the tab is if the agent moved into a worktree. Null if `r` is another agent's. */
export function resumeCommand(agent: string, r: Resume | null, cwd: string): string | null {
  if (!r || r.agent !== agent) return null;
  const id = quote(r.id);
  const go: Record<string, string> = {
    claude: `claude --resume ${id}`,
    codex: `codex resume ${id}`,
    agy: `agy --conversation ${id}`,
    grok: `grok --resume ${id}`,
    opencode: `opencode --session ${id}`,
    muse: `muse resume ${id}`,
  };
  if (!go[agent]) return null;
  return r.cwd && r.cwd !== cwd ? `cd ${quote(r.cwd)} && ${go[agent]}` : go[agent];
}
