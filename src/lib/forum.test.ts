import { expect, test } from "bun:test";
import { forumProjects } from "./forum";

test("a project is a repo's main checkout, however many of its worktrees are open", () => {
  const repos = {
    "/dev/app": { root: "/dev/app", main: "/dev/app" },
    "/dev/app-feature": { root: "/dev/app-feature", main: "/dev/app" },
    "/dev/lib/src": { root: "/dev/lib", main: "" }, // no main known: its own root
  };
  expect(forumProjects(["/dev/app-feature", "/dev/app", "/dev/lib/src"], repos)).toEqual([
    { key: "/dev/app", name: "app" },
    { key: "/dev/lib", name: "lib" },
  ]);
});

test("folders that aren't git checkouts, or not looked at yet, aren't projects", () => {
  expect(forumProjects(["/notes", "/unknown"], { "/notes": { root: "", main: "" } })).toEqual([]);
});
