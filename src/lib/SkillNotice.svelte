<script lang="ts">
  // Once per Mac: when no agent has the pretorium skill, offer to install it. Never installs without the click; "Not now"
  // and setting it up both end it for good (Settings › Agents & CLI still has it). Shown in the window you're in.
  import { invoke } from "@tauri-apps/api/core";
  import { Sparkles, X } from "@lucide/svelte";
  import { settings, toggleSettings } from "./settingsView.svelte";

  type DoctorCheck = { id: string; status: string; message: string };
  const KEY = "skillNotice"; // "done" once dismissed or set up

  let missing = $state<string[]>([]); // the agents without it
  let phase = $state<"hidden" | "offer" | "busy" | "done" | "failed">("hidden");
  let note = $state("");

  const seen = () => {
    try {
      return localStorage.getItem(KEY) === "done";
    } catch {
      return false;
    }
  };
  const finish = () => {
    try {
      localStorage.setItem(KEY, "done");
    } catch {}
  };

  // A moment after launch, so it doesn't land on top of the app opening
  $effect(() => {
    if (seen()) return;
    const t = setTimeout(async () => {
      if (seen() || !document.hasFocus()) return;
      const checks = await invoke<DoctorCheck[] | null>("pretorium_doctor", { repo: null }).catch(() => null);
      const lacking = (checks ?? []).filter((c) => c.id === "skill.installed");
      if (!lacking.length) return;
      missing = lacking.flatMap((c) => c.message.split(":")[0].split(", "));
      phase = "offer";
    }, 4000);
    return () => clearTimeout(t);
  });

  async function setUp() {
    phase = "busy";
    try {
      const done = await invoke<{ ok: boolean; message: string }[]>("pretorium_fix", { ids: ["skill.installed"], force: false, repo: null });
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
</script>

{#if phase !== "hidden"}
  <div class="skill-notice glass-float" role="dialog" aria-label="Set up the pretorium skill">
    <span class="mark"><Sparkles size={15} strokeWidth={1.75} /></span>
    <div class="text">
      {#if phase === "done"}
        <b>Your agents know Pretorium now</b>
        <span>They can read and open issues and pull requests with the pretorium command.</span>
      {:else if phase === "failed"}
        <b>Couldn't install the skill</b>
        <span>{note}</span>
        <div class="actions"><button class="btn" onclick={details}>Open Settings</button><button class="btn ghost" onclick={later}>Dismiss</button></div>
      {:else}
        <b>Teach your agents Pretorium?</b>
        <span>Installs the pretorium skill for {missing.join(", ")}, so they can work with this project's issues and pull requests.</span>
        <div class="actions">
          <button class="btn primary" disabled={phase === "busy"} onclick={setUp}>{phase === "busy" ? "Installing…" : "Set up"}</button>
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
