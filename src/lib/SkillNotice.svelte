<script lang="ts">
  // The pretorium skill's notices, bottom left, in the window you're in. One at a time:
  // - missing: no agent has it. Offered once per Mac; never installs without the click.
  // - modified: your copy was edited, so updates skip it. Offers the diff, replacing it, or keeping it (asked again
  //   after the next app update).
  // - updated: this launch brought unedited copies up to this version, as agreed at setup. Said once per version.
  // Settings › Agents & CLI has the same fixes.
  import { invoke } from "@tauri-apps/api/core";
  import { Sparkles, X } from "@lucide/svelte";
  import { settings, toggleSettings } from "./settingsView.svelte";
  import { app, runInTerminal } from "./state.svelte";

  type DoctorCheck = { id: string; status: string; message: string };
  type Kind = "missing" | "modified" | "updated";

  let kind = $state<Kind>("missing");
  let missing = $state<string[]>([]); // the agents without it
  let version = $state("");
  let phase = $state<"hidden" | "offer" | "busy" | "done" | "failed">("hidden");
  let note = $state("");

  // What's been answered, per notice: "done" (missing), or the app version it was for (modified, updated)
  const KEYS: Record<Kind, string> = { missing: "skillNotice", modified: "skillModifiedKept", updated: "skillUpdatedSeen" };
  const read = (k: Kind) => {
    try {
      return localStorage.getItem(KEYS[k]);
    } catch {
      return null;
    }
  };
  const finish = (k = kind) => {
    try {
      localStorage.setItem(KEYS[k], k === "missing" ? "done" : version);
    } catch {}
  };

  // A moment after launch, so it doesn't land on top of the app opening
  $effect(() => {
    const t = setTimeout(async () => {
      if (!document.hasFocus()) return;
      const [checks, updated] = await Promise.all([
        invoke<DoctorCheck[] | null>("pretorium_doctor", { repo: null }).catch(() => null),
        invoke<string | null>("pretorium_skill_updated").catch(() => null),
      ]);
      const lacking = (checks ?? []).filter((c) => c.id === "skill.installed");
      const edited = (checks ?? []).some((c) => c.id === "skill.modified");
      version = updated ?? "";
      if (lacking.length && read("missing") !== "done") {
        missing = lacking.flatMap((c) => c.message.split(":")[0].split(", "));
        kind = "missing";
      } else if (edited && updated && read("modified") !== updated) kind = "modified";
      else if (updated && read("updated") !== updated) kind = "updated";
      else return;
      // Claimed before showing, so a second window doesn't say it too
      if (kind === "updated") finish();
      phase = "offer";
    }, 4000);
    return () => clearTimeout(t);
  });

  async function fix(id: "skill.installed" | "skill.modified") {
    phase = "busy";
    try {
      const done = await invoke<{ ok: boolean; message: string }[]>("pretorium_fix", { ids: [id], force: id === "skill.modified", repo: null });
      const failed = done.find((d) => !d.ok);
      if (failed) throw failed.message;
      finish();
      phase = "done";
      setTimeout(() => (phase = "hidden"), 2500);
    } catch (e) {
      note = String(e);
      phase = "failed";
    }
  }
  function later() {
    finish();
    phase = "hidden";
  }
  function details() {
    if (!settings.open) toggleSettings();
    later();
  }
  // The CLI prints it with git's coloring; Pretorium terminals have it on PATH
  function diff() {
    runInTerminal(app.workspace, "pretorium skill diff");
  }
</script>

{#if phase !== "hidden"}
  <div class="skill-notice glass-float" role="dialog" aria-label="The pretorium skill">
    <span class="mark"><Sparkles size={15} strokeWidth={1.75} /></span>
    <div class="text">
      {#if phase === "done"}
        <b>{kind === "modified" ? "Your agents have the new skill" : "Your agents know Pretorium now"}</b>
        <span>They can read and open issues and pull requests with the pretorium command.</span>
      {:else if phase === "failed"}
        <b>Couldn't install the skill</b>
        <span>{note}</span>
        <div class="actions"><button class="btn" onclick={details}>Open Settings</button><button class="btn ghost" onclick={later}>Dismiss</button></div>
      {:else if kind === "updated"}
        <b>Pretorium skill updated ({version})</b>
        <span>Your agents' copies now match this version of the app.</span>
      {:else if kind === "modified"}
        <b>Your pretorium skill was edited</b>
        <span>So {version} didn't update it. Compare it with the new one, replace it, or keep yours.</span>
        <div class="actions">
          {#if app.workspace}<button class="btn" disabled={phase === "busy"} onclick={diff}>Show the diff</button>{/if}
          <button class="btn primary" disabled={phase === "busy"} onclick={() => fix("skill.modified")}>{phase === "busy" ? "Replacing…" : "Replace"}</button>
          <button class="btn ghost" disabled={phase === "busy"} onclick={later}>Keep mine</button>
        </div>
      {:else}
        <b>Teach your agents Pretorium?</b>
        <span>Installs the pretorium skill for {missing.join(", ")}, so they can work with this project's issues and pull requests.</span>
        <div class="actions">
          <button class="btn primary" disabled={phase === "busy"} onclick={() => fix("skill.installed")}>{phase === "busy" ? "Installing…" : "Set up"}</button>
          <button class="btn ghost" disabled={phase === "busy"} onclick={later}>Not now</button>
          <button class="link" disabled={phase === "busy"} onclick={details}>Details</button>
        </div>
      {/if}
    </div>
    {#if phase !== "busy"}<button class="icon-btn close" onclick={later} aria-label="Dismiss"><X size={12} strokeWidth={1.75} /></button>{/if}
  </div>
{/if}

<style>
  /* Bottom left: the agents' notices keep the right corner */
  .skill-notice {
    position: fixed;
    left: 12px;
    bottom: 16px;
    z-index: 105;
    display: flex;
    gap: 10px;
    width: 320px;
    padding: 12px 8px 12px 12px;
    border-radius: 14px;
    animation: rise var(--dur-base) var(--ease-out-quint);
  }
  .mark {
    flex: none;
    padding-top: 1px;
    color: var(--gold);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    font-size: 12px;
    color: var(--muted-foreground);
  }
  b {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--foreground);
  }
  .actions {
    display: flex;
    gap: 6px;
    align-items: center;
    margin-top: 8px;
  }
  .btn {
    height: 24px;
    padding: 0 10px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn.primary {
    border-color: transparent;
    background: var(--primary);
    color: var(--primary-foreground);
    font-weight: 600;
  }
  .btn.ghost {
    border-color: transparent;
    background: none;
  }
  .link {
    margin-left: auto;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted-foreground);
    font: inherit;
    font-size: 12px;
    text-decoration: underline;
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .close {
    flex: none;
    width: 22px;
    height: 22px;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
  }
</style>
