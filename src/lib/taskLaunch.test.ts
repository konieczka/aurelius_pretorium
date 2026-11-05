import { expect, test } from "bun:test";
import { taskLaunch } from "./taskLaunch";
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
