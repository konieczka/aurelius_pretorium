import { expect, test } from "bun:test";
import { resumeCommand, taskLaunch } from "./taskLaunch";
import { PROVIDERS } from "./usageStats";

const PATH = "/data/Application Support/runs/s/prompt.md";

test("the prompt is read from its file by the shell, so its length and quotes can't break the command", () => {
  const { command, steps } = taskLaunch("claude", "claude", `it's "long"\nand\nmultiline`, PATH);
  expect(command).toBe(`claude "$(cat '${PATH}')"`);
  expect(steps).toEqual([]);
});

test("every agent gets the task, on its command line or pasted in", () => {
  for (const agent of PROVIDERS) {
    const { command, steps } = taskLaunch(agent, agent, "Do it", PATH);
    expect(command.includes("prompt.md") || steps.some((s) => s.keys.join("").includes("Do it"))).toBe(true);
  }
});

test("OpenCode's is pasted, so its line breaks don't send it early", () => {
  const { command, steps } = taskLaunch("opencode", "opencode", "one\ntwo", PATH);
  expect(command).toBe("opencode");
  expect(steps).toEqual([{ when: "ready", keys: ["\x1b[200~one\ntwo\x1b[201~", "\r"] }]);
});

test("Antigravity's goes by its interactive flag", () => {
  expect(taskLaunch("antigravity", "agy", "x", PATH).command).toBe(`agy -i "$(cat '${PATH}')"`);
});

test("a setup command runs first, and the agent only if it worked", () => {
  expect(taskLaunch("claude", "claude", "x", PATH, " bun install ").command).toBe(`bun install && claude "$(cat '${PATH}')"`);
  expect(taskLaunch("opencode", "opencode", "x", PATH, "make").command).toBe("make && opencode");
  expect(taskLaunch("claude", "claude", "x", PATH, "   ").command).toBe(`claude "$(cat '${PATH}')"`);
});

test("each agent goes back to its session by its own flag", () => {
  const at = (agent: string, id: string) => resumeCommand(agent, { agent, id, cwd: "/w" }, "/w");
  expect(at("claude", "c1")).toBe("claude --resume 'c1'");
  expect(at("codex", "x1")).toBe("codex resume 'x1'");
  expect(at("agy", "a1")).toBe("agy --conversation 'a1'");
  expect(at("grok", "g1")).toBe("grok --resume 'g1'");
  expect(at("opencode", "ses_1")).toBe("opencode --session 'ses_1'");
  expect(at("muse", "m1")).toBe("muse resume 'm1'");
});

test("a session resumes from the folder it started in, not one its agent moved to", () => {
  expect(resumeCommand("claude", { agent: "claude", id: "c1", cwd: "/my repo" }, "/my repo-wt")).toBe("cd '/my repo' && claude --resume 'c1'");
});

test("no session, or another agent's, or an agent we don't know: start it afresh", () => {
  expect(resumeCommand("claude", null, "/w")).toBeNull();
  expect(resumeCommand("claude", { agent: "codex", id: "x1", cwd: "/w" }, "/w")).toBeNull();
  expect(resumeCommand("other", { agent: "other", id: "o1", cwd: "/w" }, "/w")).toBeNull();
});

test("a delivery's agent gets the worktree as a folder it works in, after the prompt", () => {
  expect(taskLaunch("claude", "claude", "Do it", PATH, "", "/w/my tree").command).toBe(`claude "$(cat '${PATH}')" --add-dir '/w/my tree'`);
  expect(taskLaunch("grok", "grok", "Do it", PATH, "", "/w/t").command).toBe(`grok "$(cat '${PATH}')"`);
});
