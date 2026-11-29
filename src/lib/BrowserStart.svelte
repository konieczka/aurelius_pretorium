<script module lang="ts">
  import { infra, near, webContainerPort, webPort } from "./Infra.svelte";

  /** A page one of this Mac's servers serves, for the start page and the address bar's suggestions. */
  export type Server = { port: number; name: string; hint: string; container: boolean };
  const base = (p: string) => p.split("/").filter(Boolean).pop() ?? p;

  /** Servers with a page: the workspace's (`here`), and other projects' (`others`). */
  export function servers(ws: string): { here: Server[]; others: Server[] } {
    const here: Server[] = [];
    const others: Server[] = [];
    const s = infra.scan;
    if (!s) return { here, others };
    for (const l of s.listeners) {
      const port = webPort(l);
      if (l.kind !== "project" || !port) continue;
      (near(l.root, ws) ? here : others).push({ port, name: l.name, hint: base(l.cwd || l.root), container: false });
    }
    for (const c of s.containers) {
      const port = webContainerPort(c);
      if (port) (near(c.root, ws) ? here : others).push({ port, name: c.service || c.name, hint: c.project || c.image, container: true });
    }
    return { here, others };
  }

  export const serverUrl = (s: Server) => `http://localhost:${s.port}`;

  /** "2 min", "3 h", "yesterday", "Fri", "12 Oct". */
  export function ago(at: number, now = Date.now()) {
    const m = Math.round((now - at) / 60_000);
    if (m < 1) return "now";
    if (m < 60) return `${m} min`;
    if (m < 24 * 60) return `${Math.round(m / 60)} h`;
    if (m < 48 * 60) return "yesterday";
    const d = new Date(at);
    return m < 7 * 24 * 60 ? d.toLocaleDateString(undefined, { weekday: "short" }) : d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { X } from "@lucide/svelte";
  import { refreshInfra } from "./Infra.svelte";
  import { app } from "./state.svelte";
  import { clearHistory, forgetVisit, history } from "./Browser.svelte";
  import { hostOf } from "./web";

  // open: in this tab, or (`beside`, ⌘-click) a tab next to it
  let { open }: { open: (url: string, beside: boolean) => void } = $props();

  onMount(() => {
    if (!infra.scan) refreshInfra(false);
  });

  const list = $derived(servers(app.workspace));
  const recent = $derived(history[app.workspace] ?? []);
  const name = $derived(base(app.workspace));
  const click = (url: string) => (e: MouseEvent) => {
    e.preventDefault();
    open(url, e.metaKey);
  };
</script>

{#snippet server(s: Server)}
  <a class="server" href={serverUrl(s)} onclick={click(serverUrl(s))} title="Open {hostOf(serverUrl(s))} (⌘-click: beside)">
    <span class="top"><span class="dot" class:box={s.container} aria-hidden="true"></span><span class="port">:{s.port}</span></span>
    <span class="name">{s.name}</span>
    <span class="hint">{s.hint}</span>
  </a>
{/snippet}

<div class="start">
  {#if list.here.length || list.others.length}
    <section>
      <h2>Running{#if name}&nbsp;in {name}{/if}</h2>
      {#if list.here.length}
        <div class="servers">{#each list.here as s (s.port)}{@render server(s)}{/each}</div>
      {:else}
        <p class="empty">Nothing running in this workspace.</p>
      {/if}
      {#if list.others.length}
        <details>
          <summary>{list.others.length} more in other projects</summary>
          <div class="servers">{#each list.others as s (s.port)}{@render server(s)}{/each}</div>
        </details>
      {/if}
    </section>
  {/if}

  {#if recent.length}
    <section>
      <h2>Recent<span class="grow"></span><button class="link" onclick={clearHistory}>Clear</button></h2>
      <ul class="recent">
        {#each recent as v (v.url)}
          <li>
            <a href={v.url} onclick={click(v.url)} title={v.url}>
              <span class="mark" aria-hidden="true">{hostOf(v.url)[0]?.toUpperCase()}</span>
              <span class="title">{v.title || hostOf(v.url)}</span>
              <span class="url">{v.url.replace(/^https?:\/\//, "")}</span>
              <span class="when">{ago(v.at)}</span>
            </a>
            <button class="icon-btn" onclick={() => forgetVisit(v.url)} title="Forget" aria-label="Forget {v.title || v.url}"><X size={11} strokeWidth={1.5} /></button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <p class="foot">
    {#if !list.here.length && !list.others.length && !recent.length}Servers you run and pages you visit in this workspace show up here.{:else}History stays on this Mac, per workspace.{/if}
    <kbd>⌘L</kbd> address
  </p>
</div>

<style>
  .start {
    position: absolute;
    inset: 0;
    overflow: auto;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: 28px;
    padding: 36px max(20px, calc((100% - 780px) / 2)) 24px;
    box-sizing: border-box;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  h2 {
    display: flex;
    align-items: baseline;
    margin: 0 0 2px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted-foreground);
  }
  .grow {
    flex: 1;
  }
  .link {
    border: 0;
    padding: 0;
    background: none;
    font-size: 12px;
    letter-spacing: 0;
    text-transform: none;
    color: var(--muted-foreground);
    cursor: pointer;
  }
  .link:hover {
    color: var(--foreground);
  }
  .servers {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 8px;
  }
  .server {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--card);
    color: inherit;
    text-decoration: none;
    box-shadow: var(--shadow-raised);
  }
  .server:hover {
    background: var(--accent);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--diff-add-gutter);
  }
  .dot.box {
    border-radius: 2px;
  }
  .port {
    font-family: var(--font-mono);
    font-size: 14px;
    font-weight: 500;
  }
  .name {
    font-size: 12.5px;
    font-weight: 500;
  }
  .hint,
  .url {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--muted-foreground);
  }
  .hint {
    font-size: 11.5px;
  }
  details {
    font-size: 12px;
    color: var(--muted-foreground);
  }
  details[open] summary {
    margin-bottom: 8px;
  }
  summary {
    cursor: pointer;
  }
  .empty {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted-foreground);
  }
  .recent {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .recent li {
    display: flex;
    align-items: center;
    border-radius: var(--radius-md);
  }
  .recent li:hover {
    background: var(--hover);
  }
  .recent a {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
    min-width: 0;
    height: 34px;
    padding: 0 8px;
    color: inherit;
    text-decoration: none;
  }
  .mark {
    flex: none;
    width: 16px;
    height: 16px;
    border-radius: 4px;
  }
  .mark {
    display: grid;
    place-items: center;
    background: var(--muted);
    font-size: 9px;
    font-weight: 600;
    color: var(--muted-foreground);
  }
  .title {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 13px;
  }
  .url {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: 11.5px;
  }
  .when {
    flex: none;
    font-size: 11.5px;
    color: var(--muted-foreground);
  }
  .recent .icon-btn {
    width: 24px;
    height: 24px;
    margin-right: 4px;
    opacity: 0;
  }
  .recent li:hover .icon-btn,
  .recent .icon-btn:focus-visible {
    opacity: 1;
  }
  .foot {
    margin: auto 0 0;
    font-size: 11.5px;
    color: var(--muted-foreground);
  }
  kbd {
    padding: 1px 6px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--muted);
    font-family: inherit;
    font-size: 11px;
  }
  /* A narrow pane: the URL goes, rows stay one line */
  @container (max-width: 460px) {
    .url {
      display: none;
    }
    .title {
      flex: 1;
      max-width: none;
    }
    .servers {
      grid-template-columns: 1fr;
    }
  }
</style>
