<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { inDrawer } from "./drawerView.svelte";
  import { Check, Monitor, Moon, Sun, X } from "@lucide/svelte";
  import { activity, clearActivity, setKeepDays, setRecording } from "./activityView.svelte";
  import { closeSettings } from "./settingsView.svelte";
  import { PALETTES, setMode, setPalette, theme, type Mode, type Palette } from "./theme.svelte";
  import { paletteName } from "./palette";
  import { effectivePaletteOf, paletteOf, setWorkspacePalette, ws } from "./workspaces.svelte";
  import { app } from "./state.svelte";

  const modes: { id: Mode; label: string; icon: typeof Sun }[] = [
    { id: "light", label: "Light", icon: Sun },
    { id: "dark", label: "Dark", icon: Moon },
    { id: "system", label: "System", icon: Monitor },
  ];

  const keeps = [[30, "30 days"], [90, "90 days"], [0, "Forever"]] as const;
  let clearing = $state<"" | "ask" | "done">("");
  async function clear() {
    await clearActivity().catch(() => {});
    clearing = "done";
    setTimeout(() => (clearing = ""), 2000);
  }

  // ---- Agents & CLI: `pretorium doctor`'s checks, with its fixes ----
  type DoctorCheck = { id: string; group: string; status: "ok" | "info" | "warn" | "fail"; message: string; fix: string | null; fixable: boolean };
  let checks = $state<DoctorCheck[] | null>(null);
  let checkError = $state("");
  let fixing = $state("");
  let asking = $state(""); // the check whose fix waits for a yes
  let fixNote = $state("");
  // Installing the skill, editing the shell profile and replacing an edited skill change files outside the app: asked first
  const ASK: Record<string, string> = {
    "skill.installed": "Install the pretorium skill for every agent on this Mac?",
    "cli.path": "Add ~/.local/bin to PATH in your shell profile?",
    "skill.modified": "Replace your edited copy with the one this version ships?",
  };
  async function runDoctor() {
    try {
      checks = await invoke<DoctorCheck[]>("pretorium_doctor", { repo: app.workspace || null });
      checkError = "";
    } catch (e) {
      checkError = String(e);
    }
  }
  async function fixCheck(id: string) {
    asking = "";
    fixing = id;
    try {
      const done = await invoke<{ id: string; ok: boolean; message: string }[]>("pretorium_fix", { ids: [id], force: id === "skill.modified", repo: app.workspace || null });
      fixNote = done.map((d) => (d.ok ? d.message : `Couldn't fix it: ${d.message}`)).join(" · ");
    } catch (e) {
      fixNote = String(e);
    } finally {
      fixing = "";
      await runDoctor();
    }
  }
  const fixable = (c: DoctorCheck) => (c.fixable && (c.status === "warn" || c.status === "fail")) || c.id === "skill.modified";
  $effect(() => {
    void app.workspace;
    runDoctor();
  });
  let signingOut = $state<"" | "ask" | "done">("");
  let signOutNote = $state("");
  async function signOut() {
    const ok = await invoke("web_sign_out_shared").then(() => true, (e) => ((signOutNote = `Couldn't sign out: ${e}`), false));
    if (ok) signOutNote = "Signed out";
    signingOut = "done";
    setTimeout(() => (signingOut = ""), ok ? 2000 : 6000);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.defaultPrevented && inDrawer() && !(e.target as Element).closest?.("input, textarea")) closeSettings();
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="settings">
  <div class="page">
    <header>
      <div>
        <h1>Settings</h1>
        <p class="sub">How Pretorium looks and what it records, in every window</p>
      </div>
      <button class="icon-btn" onclick={closeSettings} title="Close (Esc)" aria-label="Close settings"><X size={16} strokeWidth={1.5} /></button>
    </header>

    <section>
      <h2>Theme</h2>
      <div class="modes" role="radiogroup" aria-label="Theme">
        {#each modes as m (m.id)}
          <button class="mode" class:on={theme.mode === m.id} role="radio" aria-checked={theme.mode === m.id} onclick={() => setMode(m.id)}>
            <m.icon size={14} strokeWidth={1.5} />{m.label}
          </button>
        {/each}
      </div>
      <p class="hint">System follows macOS: light by day, dark by night if you have it set that way.</p>
    </section>

    <section>
      <h2>Palette — global default</h2>
      <p class="hint top">The fallback for every workspace. A workspace with its own palette (below) keeps that one in its window.</p>
      <div class="palettes" role="radiogroup" aria-label="Global palette">
        {#each PALETTES as p (p.id)}
          <button class="palette" class:on={theme.globalPalette === p.id} role="radio" aria-checked={theme.globalPalette === p.id} onclick={() => setPalette(p.id)}>
            <!-- A tiny Pretorium in this palette (and the current mode): its variables apply from data-palette down -->
            <div class="preview" data-palette={p.id} aria-hidden="true">
              <div class="mini-bar"><i class="lamp"></i><i class="chip"></i><i class="chip short"></i></div>
              <div class="mini-body">
                <div class="mini-side"><i></i><i class="sel"></i><i></i><i></i></div>
                <div class="mini-slab">
                  <div class="mini-head"><i class="tab"></i><i class="tab dim"></i></div>
                  <div class="mini-lines"><i style="width: 70%"></i><i class="acc" style="width: 38%"></i><i style="width: 55%"></i><i class="dim" style="width: 44%"></i></div>
                </div>
              </div>
            </div>
            <div class="label">
              <span class="name">{p.name}{#if p.id === "aurelius"}<span class="default">Default</span>{/if}</span>
              <span class="blurb">{p.blurb}</span>
            </div>
            {#if theme.globalPalette === p.id}<span class="check"><Check size={12} strokeWidth={2.5} /></span>{/if}
          </button>
        {/each}
      </div>
    </section>

    <section>
      <h2>Workspace palettes</h2>
      <p class="hint top">Give a workspace its own colour scheme, or leave it on the global default. It applies in the window showing that workspace; other windows keep theirs. You can also right-click a workspace tab and choose “Palette…”.</p>
      <div class="ws-list">
        {#each ws.all as m (m.id)}
          {@const own = paletteOf(m.id)}
          {@const effective = effectivePaletteOf(m.id)}
          <div class="ws-row" class:active={m.id === ws.active}>
            <span class="dot" data-palette={effective} aria-hidden="true"></span>
            <span class="ws-name">{m.name}{#if m.id === ws.active}<span class="default">This window</span>{/if}</span>
            <span class="ws-state">{own ? paletteName(own) : `Global · ${paletteName(theme.globalPalette)}`}</span>
            <select
              aria-label="Palette for {m.name}"
              value={own ?? ""}
              onchange={(e) => setWorkspacePalette(m.id, e.currentTarget.value === "" ? null : (e.currentTarget.value as Palette))}
            >
              <option value="">Use global ({paletteName(theme.globalPalette)})</option>
              {#each PALETTES as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
            </select>
          </div>
        {:else}
          <p class="hint">No workspaces yet.</p>
        {/each}
      </div>
    </section>

    <section>
      <h2>Activity</h2>
      <p class="hint top">When you're active, which folder is in front, how long agents work and wait on you, and how many work at once. Shown on the Usage page. Kept on this Mac only, as counts and times: what you type is never stored.</p>
      <div class="act">
        <div class="act-row">
          <span class="act-label"><b>Record workspace activity</b></span>
          <button class="switch" role="switch" aria-checked={activity.on} aria-label="Record workspace activity" onclick={() => setRecording(!activity.on)}></button>
        </div>
        <div class="act-row">
          <span class="act-label"><b>Keep for</b><span>Older days are deleted when recording starts.</span></span>
          <div class="modes" role="radiogroup" aria-label="Keep activity for">
            {#each keeps as [d, label] (d)}
              <button class="mode" class:on={activity.keepDays === d} role="radio" aria-checked={activity.keepDays === d} onclick={() => setKeepDays(d)}>{label}</button>
            {/each}
          </div>
        </div>
        <div class="act-row">
          <span class="act-label"><b>Clear activity data</b><span>Deletes everything recorded so far, records and streaks included.</span></span>
          <span class="act-clear">
            {#if clearing === "ask"}
              <span class="hint-inline">Delete all activity data?</span>
              <button class="act-btn" onclick={() => (clearing = "")}>Cancel</button>
              <button class="act-btn danger" onclick={clear}>Delete</button>
            {:else if clearing === "done"}
              <span class="hint-inline">Deleted</span>
            {:else}
              <button class="act-btn danger" onclick={() => (clearing = "ask")}>Clear…</button>
            {/if}
          </span>
        </div>
      </div>
    </section>
    <section>
      <h2>Agents &amp; CLI</h2>
      <p class="hint top">The <code>pretorium</code> command and the skill that teaches agents to use it. The same checks as <code>pretorium doctor</code> in a terminal.</p>
      <div class="act">
        {#if checkError}
          <div class="act-row"><span class="act-label"><span>{checkError}</span></span></div>
        {:else if !checks}
          <div class="act-row"><span class="act-label"><span>Checking…</span></span></div>
        {:else}
          {#each checks as c, i (c.id + i)}
            <div class="act-row">
              <span class="act-label doc">
                <b><span class="mark {c.status}" aria-label={c.status}>{c.status === "ok" ? "✓" : c.status === "info" ? "·" : c.status === "warn" ? "!" : "✕"}</span>{c.message}</b>
                {#if c.fix && !fixable(c)}<span>Run <code>{c.fix}</code></span>{/if}
              </span>
              {#if fixable(c)}
                <span class="act-clear">
                  {#if asking === c.id}
                    <span class="hint-inline">{ASK[c.id]}</span>
                    <button class="act-btn" onclick={() => (asking = "")}>Cancel</button>
                    <button class="act-btn" onclick={() => fixCheck(c.id)}>{c.id === "skill.modified" ? "Replace" : "Go ahead"}</button>
                  {:else}
                    <button class="act-btn" disabled={!!fixing} onclick={() => (ASK[c.id] ? (asking = c.id) : fixCheck(c.id))}>{fixing === c.id ? "Fixing…" : c.id === "skill.installed" ? "Set up…" : c.id === "skill.modified" ? "Replace…" : "Fix"}</button>
                  {/if}
                </span>
              {/if}
            </div>
          {/each}
        {/if}
      </div>
      <p class="hint">{fixNote || "Pretorium's terminals always have the command. An app update also updates the skill wherever you installed it and didn't edit it."}</p>
    </section>

    <section>
      <h2>Browser</h2>
      <p class="hint top">Sign in to Google, YouTube, Anthropic, Claude, OpenAI, ChatGPT or GitHub once and stay signed in in every browser tab. Your own servers' pages still keep their cookies apart, project by project.</p>
      <div class="act">
        <div class="act-row">
          <span class="act-label"><b>Sign out everywhere</b><span>Signs you out of those sites in every tab and project.</span></span>
          <span class="act-clear">
            {#if signingOut === "ask"}
              <span class="hint-inline">Sign out of them everywhere?</span>
              <button class="act-btn" onclick={() => (signingOut = "")}>Cancel</button>
              <button class="act-btn danger" onclick={signOut}>Sign Out</button>
            {:else if signingOut === "done"}
              <span class="hint-inline">{signOutNote}</span>
            {:else}
              <button class="act-btn danger" onclick={() => (signingOut = "ask")}>Sign Out…</button>
            {/if}
          </span>
        </div>
      </div>
    </section>
  </div>
</div>

<style>
  /* Fills the right drawer, which is the slab */
  .settings {
    height: 100%;
    min-width: 0;
    overflow: auto;
    /* Room for the scrollbar on both sides, so the column stays centred (and as wide) whether or not it scrolls */
    scrollbar-gutter: stable both-edges;
  }
  .page {
    box-sizing: border-box; /* like Skills and Agents: --page-width includes the padding */
    max-width: var(--page-width);
    margin: 0 auto;
    padding: 28px 32px 48px;
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    margin-bottom: 8px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }
  .sub {
    margin: 4px 0 0;
    color: var(--muted-foreground);
    font-size: 13px;
  }
  section {
    margin-top: 28px;
  }
  h2 {
    margin: 0 0 12px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted-foreground);
  }
  .hint {
    margin: 10px 0 0;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .hint.top {
    margin: -4px 0 12px;
  }
  .act {
    display: flex;
    flex-direction: column;
    border-radius: 12px;
    background: var(--hover);
    box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--border) 60%, transparent);
  }
  .act-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 10px 12px;
  }
  .act-row + .act-row {
    border-top: 1px solid color-mix(in oklch, var(--border) 60%, transparent);
  }
  .act-label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-size: 13px;
  }
  .act-label b {
    font-weight: 500;
  }
  .act-label span,
  .hint-inline {
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .act-clear {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
  }
  .act-btn {
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--background);
    color: var(--foreground);
    font-size: 12px;
    cursor: pointer;
  }
  .act-label.doc b {
    display: flex;
    gap: 8px;
    align-items: baseline;
    font-weight: 400;
  }
  .act-label code,
  .hint code {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }
  .mark {
    flex: none;
    width: 12px;
    text-align: center;
    font-weight: 600;
  }
  .mark.ok {
    color: var(--fi-green);
  }
  .mark.info {
    color: var(--muted-foreground);
  }
  .mark.warn {
    color: var(--fi-amber);
  }
  .mark.fail {
    color: var(--destructive);
  }
  .act-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .act-btn:hover {
    background: var(--accent);
  }
  .act-btn.danger {
    color: var(--destructive);
  }
  .switch {
    position: relative;
    flex: none;
    width: 34px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 9999px;
    background: var(--border-strong);
    cursor: pointer;
    transition: background-color var(--dur-quick) var(--ease-standard);
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 9999px;
    background: var(--surface);
    box-shadow: 0 1px 2px oklch(0 0 0 / 0.25);
    transition: left var(--dur-quick) var(--ease-standard);
  }
  .switch[aria-checked="true"] {
    background: var(--gold);
  }
  .switch[aria-checked="true"]::after {
    left: 16px;
  }
  .switch:focus-visible {
    box-shadow: var(--ring-focus);
    outline: none;
  }
  .ws-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ws-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--hover);
    box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--border) 60%, transparent);
  }
  .ws-row.active {
    box-shadow: inset 0 0 0 1px var(--gold-ring);
  }
  .dot {
    flex: none;
    width: 12px;
    height: 12px;
    border-radius: 9999px;
    background: var(--gold);
    box-shadow: 0 0 0 1px color-mix(in oklch, var(--gold) 45%, transparent), 0 0 8px color-mix(in oklch, var(--gold) 55%, transparent);
  }
  .ws-name {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13.5px;
    font-weight: 550;
  }
  .ws-state {
    margin-left: auto;
    flex: none;
    color: var(--muted-foreground);
    font-size: 12px;
  }
  .ws-row select {
    flex: none;
    max-width: 220px;
    height: 30px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    color: var(--foreground);
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
  }

  /* Segmented control, like the sidebar's Files / Changes */
  .modes {
    display: inline-flex;
    gap: 2px;
    padding: 3px;
    border-radius: 12px;
    background: oklch(var(--shadow-tint) / 0.07);
    box-shadow: inset 0 1px 2px oklch(var(--shadow-tint) / 0.1);
  }
  :global(.dark) .modes {
    background: oklch(var(--shadow-tint) / 0.3);
    box-shadow: inset 0 1px 2px oklch(var(--shadow-tint) / 0.4);
  }
  .mode {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 14px;
    border: 0;
    border-radius: 9px;
    background: none;
    color: var(--muted-foreground);
    font-size: 13px;
    cursor: pointer;
    transition: color var(--dur-quick) var(--ease-standard), background-color var(--dur-quick) var(--ease-standard);
  }
  .mode:hover {
    color: var(--foreground);
  }
  .mode.on {
    background: var(--chip-on);
    box-shadow: var(--sh-chip);
    color: var(--foreground);
  }

  .palettes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 14px;
  }
  .palette {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 8px 8px 12px;
    border: 0;
    border-radius: 18px;
    background: var(--hover);
    box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--border) 60%, transparent);
    text-align: left;
    cursor: pointer;
    transition: box-shadow var(--dur-base) var(--ease-standard), transform var(--dur-quick) var(--ease-standard);
  }
  .palette:hover {
    box-shadow: inset 0 0 0 1px var(--border-strong);
  }
  .palette:active {
    transform: scale(0.99);
  }
  /* Gold marks selection (the app's gold, not the swatch's) */
  .palette.on {
    box-shadow: inset 0 0 0 1.5px var(--gold), 0 0 24px -8px color-mix(in oklch, var(--gold) 50%, transparent);
  }
  .check {
    position: absolute;
    top: 14px;
    right: 14px;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 9999px;
    background: var(--gold);
    color: var(--primary-foreground);
    box-shadow: 0 2px 6px oklch(var(--shadow-tint) / 0.3);
  }
  :global(.dark) .check {
    color: var(--surface);
  }
  .label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 6px;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13.5px;
    font-weight: 550;
  }
  .default {
    padding: 1px 7px;
    border-radius: 9999px;
    background: var(--gold-soft);
    color: var(--foreground);
    font-size: 10.5px;
    font-weight: 500;
  }
  .blurb {
    color: var(--muted-foreground);
    font-size: 12px;
  }

  /* The swatch: field, glass bar, sidebar island and a work slab, all from the palette's own variables */
  .preview {
    display: flex;
    flex-direction: column;
    gap: 5px;
    height: 128px;
    padding: 6px;
    box-sizing: border-box;
    border-radius: 12px;
    overflow: hidden;
    background:
      radial-gradient(60% 70% at 15% 0%, var(--glow-a), transparent 70%),
      radial-gradient(70% 70% at 100% 100%, var(--glow-b), transparent 70%),
      linear-gradient(135deg, var(--gradient-from), var(--gradient-to));
    color: var(--foreground);
  }
  .preview i {
    display: block;
  }
  .mini-bar {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 12px;
  }
  .lamp {
    width: 8px;
    height: 8px;
    margin: 0 4px 0 2px;
    border-radius: 9999px;
    background: var(--gold);
    box-shadow: 0 0 6px var(--gold);
  }
  .chip {
    width: 34px;
    height: 9px;
    border-radius: 4px;
    background: var(--chip-on);
  }
  .chip.short {
    width: 22px;
    background: var(--chrome);
  }
  .mini-body {
    display: flex;
    flex: 1;
    gap: 5px;
    min-height: 0;
  }
  .mini-side {
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 26%;
    padding: 6px 5px;
    box-sizing: border-box;
    border-radius: 8px;
    background: var(--chrome);
    box-shadow: inset 0 1px 0 var(--hl), 0 0 0 1px oklch(var(--shadow-tint) / 0.12);
  }
  .mini-side i {
    height: 5px;
    border-radius: 3px;
    background: color-mix(in oklch, var(--muted-foreground) 35%, transparent);
  }
  .mini-side i.sel {
    background: var(--gold-soft);
    box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--gold) 45%, transparent);
  }
  .mini-slab {
    flex: 1;
    display: flex;
    flex-direction: column;
    border-radius: 8px;
    overflow: hidden;
    background: var(--surface);
    box-shadow: inset 0 1px 0 var(--hl), 0 0 0 1px color-mix(in oklch, var(--gold) 50%, transparent), 0 6px 14px -6px oklch(var(--shadow-tint) / 0.5);
  }
  .mini-head {
    display: flex;
    gap: 3px;
    padding: 4px;
    background: var(--slab-head);
  }
  .tab {
    width: 28px;
    height: 7px;
    border-radius: 3px;
    background: var(--chip-on);
    box-shadow: 0 1px 2px oklch(var(--shadow-tint) / 0.25);
  }
  .tab.dim {
    width: 20px;
    background: none;
    box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--muted-foreground) 25%, transparent);
  }
  .mini-lines {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 7px 8px;
  }
  .mini-lines i {
    height: 4px;
    border-radius: 2px;
    background: color-mix(in oklch, var(--foreground) 55%, transparent);
  }
  .mini-lines i.acc {
    background: var(--gold);
  }
  .mini-lines i.dim {
    background: color-mix(in oklch, var(--muted-foreground) 40%, transparent);
  }
</style>
