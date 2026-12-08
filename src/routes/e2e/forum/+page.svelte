<script lang="ts">
  // The Forum's E2E page (see e2e/README.md): the whole app, on a workspace at a real git repository
  // (VITE_E2E_FORUM_REPO, made by e2e/forum-fixture.sh) and another at `quay` beside it. git and the Forum's records go to the harness; there are no
  // terminals, so those commands are recorded in `window.__e2eCalls`, and shells' states come from `window.__e2eShells`.
  // Dev builds only: production renders nothing here.
  import { onMount, type Component } from "svelte";

  let App = $state<Component | null>(null);
  onMount(async () => {
    if (!import.meta.env.DEV) return;
    const folder = import.meta.env.VITE_E2E_FORUM_REPO ?? "";
    const harness = import.meta.env.VITE_E2E_HARNESS ?? "http://127.0.0.1:7811";
    localStorage.clear();
    const pane = { id: "p1", type: "pane", tabs: [], active: 0 };
    const root = { id: "r1", type: "split", dir: "row", children: [pane], sizes: [1] };
    localStorage.setItem("workspaces", JSON.stringify([{ id: "w1", name: "Harbor" }, { id: "w2", name: "Quay" }]));
    localStorage.setItem("ws:w1", JSON.stringify({ folder, root, focused: "p1" }));
    localStorage.setItem("ws:w2", JSON.stringify({ folder: folder.replace(/[^/]+$/, "quay"), root, focused: "p1" }));
    localStorage.setItem("win:main", JSON.stringify({ open: ["w1", "w2"], active: "w1" }));

    const shells = ((window as unknown as { __e2eShells: unknown }).__e2eShells = {}) as Record<string, unknown>;
    const calls: { cmd: string; args: unknown }[] = ((window as unknown as { __e2eCalls: unknown[] }).__e2eCalls = []) as never;
    const served = /^(git|read_file|task_[a-z_]+|run_[a-z]+|comment_[a-z_]+|check_[a-z]+|commit_remaining|review_[a-z]+|repo_settings_[a-z]+|pull_list)$/;
    const { mockIPC, mockWindows } = await import("@tauri-apps/api/mocks");
    mockWindows("main");
    mockIPC(async (cmd, args) => {
      if (cmd === "pty_status") return structuredClone(shells);
      if (cmd === "agent_launchers") return [{ agent: "claude", command: "claude" }, { agent: "codex", command: "codex" }, { agent: "grok", command: null }];
      // Dialogs are answered yes (`ask` is this, with Yes and No buttons): a test goes through with what it starts
      if (cmd === "plugin:dialog|message") return calls.push({ cmd, args }), "Yes";
      if (!served.test(cmd)) {
        calls.push({ cmd, args });
        return null;
      }
      const r = await fetch(`${harness}/invoke/${cmd}`, { method: "POST", body: JSON.stringify(args ?? {}) });
      const body = await r.json();
      if (!r.ok) throw body;
      return body;
    });
    // Only now: the app's modules read the workspaces, and may call Tauri, as they load.
    App = (await import("../../+page.svelte")).default;
  });
</script>

{#if App}<App />{/if}
