// How each agent is started on a task: the prompt is in a file (see the backend's `write_prompt`), read by the shell when
// it runs the command. OpenCode's first argument is a project, not a prompt, so it's pasted in once it's up.
import type { Step } from "./agents.svelte";
import { quote } from "./review";
import type { Provider } from "./usageStats";

/** Pasted, not typed: a prompt's line breaks would each send it. */
export const paste = (text: string) => `\x1b[200~${text}\x1b[201~`;

/** What to type in a fresh shell to start `agent` (started by `command`) on a task, and what to type into it after. A
 * setup command runs first, and the agent only if it worked. */
export function taskLaunch(agent: Provider, command: string, prompt: string, promptPath: string, setup = ""): { command: string; steps: Step[] } {
  const read = `"$(cat ${quote(promptPath)})"`;
  const start = (c: string) => (setup.trim() ? `${setup.trim()} && ${c}` : c);
  switch (agent) {
    case "claude":
    case "codex":
    case "grok":
    case "muse":
      return { command: start(`${command} ${read}`), steps: [] };
    case "antigravity":
      return { command: start(`${command} -i ${read}`), steps: [] };
    case "opencode":
      return { command: start(command), steps: [{ when: "ready", keys: [paste(prompt), "\r"] }] };
  }
}
