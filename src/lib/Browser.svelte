<script module lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { allTabs, app, load, openBrowser, store } from "./state.svelte";
  import * as L from "./layout";
  import { remember, type Visit } from "./web";

  // The page is a native webview over the tab's body (the backend's web.rs), not part of this page: it's moved to
  // wherever the body is on screen, and hidden whenever something of ours has to show on top of it (a dragged tab's
  // drop zones, the quick pick) or the tab isn't shown. Like a terminal's shell it outlives the component, so
  // switching tabs or moving it to another pane keeps the page as it was.

  type WebTab = Extract<L.Tab, { kind: "web" }>;
  const webTab = (id: string) => allTabs().find((t): t is WebTab => t.id === id && t.kind === "web");

  const loading = $state<Record<string, boolean>>({}); // tab id -> page loading
  const nav = $state<Record<string, { back: boolean; forward: boolean }>>({}); // tab id -> where Back/Forward can go
  /** Tab id -> its page's icon (a data: URL) and the origin it's for. Not saved: pages send it again as they load. */
  export const icons = $state<Record<string, { src: string; origin: string }>>({});
  const originOf = (url: string) => URL.parse(url)?.origin ?? "";
  /** Tab id -> its site's saved logins (by user) and the origin they're for: sent when a page shows a password field. */
  const logins = $state<Record<string, { origin: string; users: string[] }>>({});
  /** Tab id -> a login its page just sent, for its toolbar to offer saving (or a saved user's new password). */
  const asks = $state<Record<string, { origin: string; user: string; update: boolean }>>({});
  const inputs = new Map<string, HTMLInputElement>(); // tab id -> its address bar, while shown

  // Calls that place, hide or close a tab's view go one at a time, latest wins: dragging a split sends one per frame,
  // and a show landing after the hide that followed it would leave a page over another tab.
  const queues = new Map<string, { busy: boolean; next: (() => Promise<unknown>) | null }>();
  async function send(id: string, call: () => Promise<unknown>) {
    let q = queues.get(id);
    if (!q) queues.set(id, (q = { busy: false, next: null }));
    q.next = call;
    if (q.busy) return;
    q.busy = true;
    while (q.next) {
      const c = q.next;
      q.next = null;
      await c().catch(() => {});
    }
    q.busy = false;
  }

  /** The tab is closed (`kill`, the page goes) or its workspace left this window (the page waits, hidden). */
  export function disposeBrowser(id: string, kill = true) {
    send(id, () => invoke(kill ? "web_close" : "web_hide", { id }));
    delete loading[id];
    delete nav[id];
    delete icons[id];
    delete logins[id];
    delete asks[id];
  }

  export function focusAddress(id: string) {
    const el = inputs.get(id);
    el?.focus();
    el?.select();
  }

  /** Back (-1) or forward (1). */
  export const browserGo = (id: string, delta: number) => invoke("web_go", { id, delta }).catch(() => {});

  /** Workspace folder -> pages its browser tabs went to, newest first. Kept on this Mac only. */
  export const history = $state(load<Record<string, Visit[]>>("webHistory", {}));
  const saveHistory = () => store.set("webHistory", JSON.stringify(history));
  function visit(url: string, title?: string) {
    if (!/^https?:/.test(url) || !app.workspace) return;
    history[app.workspace] = remember(history[app.workspace] ?? [], { url, title, at: Date.now() });
    saveHistory();
  }
  export function forgetVisit(url: string) {
    const ws = app.workspace;
    if (!history[ws]) return;
    history[ws] = history[ws].filter((v) => v.url !== url);
    saveHistory();
  }
  export function clearHistory() {
    delete history[app.workspace];
    saveHistory();
  }

  // Pages report where they are and what they're called, to every window: the one with the tab takes it.
  listen<{ id: string; url: string; title?: string; loading?: boolean; back?: boolean; forward?: boolean }>("web-state", ({ payload: p }) => {
    const t = webTab(p.id);
    if (!t) return;
    if (p.url && p.url !== "about:blank" && (!t.artifact || p.url.startsWith("file:"))) t.url = p.url;
    if (p.title !== undefined) t.title = p.title || undefined;
    if (p.loading !== undefined) loading[p.id] = p.loading;
    if (!t.artifact && (p.loading === false || p.title)) visit(t.url, t.title);
    if (p.back !== undefined) nav[p.id] = { back: p.back, forward: !!p.forward };
    // Off to another site: its icon isn't this one (it sends its own once it has loaded)
    if (p.loading && icons[p.id] && originOf(p.url) !== icons[p.id].origin) delete icons[p.id];
  });
  // Saved logins (logins.rs): only for this Mac's own servers, by the tab's project and the port
  listen<{ id: string; origin: string; users: string[] }>("web-logins", ({ payload: p }) => {
    if (webTab(p.id)) logins[p.id] = { origin: p.origin, users: p.users };
  });
  listen<{ id: string; origin: string; user: string; update: boolean }>("web-login-ask", ({ payload: { id, ...ask } }) => {
    if (webTab(id)) asks[id] = ask;
  });
  listen<{ id: string; url: string; icon: string | null }>("web-icon", ({ payload: p }) => {
    const t = webTab(p.id);
    if (!t || originOf(p.url) !== originOf(t.url)) return; // late: the tab has moved on
    if (p.icon) icons[p.id] = { src: p.icon, origin: originOf(p.url) };
    else delete icons[p.id];
  });
  // A link that opens a new window (target=_blank, window.open): a tab right after its page's
  listen<[string, string]>("web-open", ({ payload: [from, url] }) => {
    const t = webTab(from);
    if (t && !t.artifact) openBrowser(url, from);
  });

  // This page just (re)loaded; the backend's views didn't. Hide them until their tabs mount again.
  invoke("web_hide_all").catch(() => {});

  // Clicking into a page takes the keyboard from this one: the page's pane becomes the focused one.
  window.addEventListener("blur", () =>
    invoke<string | null>("web_focused").then((id) => {
      if (id && L.findTab(app.board, id)) app.focused = id;
    }),
  );
</script>

<script lang="ts">
  import { ArrowLeft, ArrowRight, ExternalLink, FolderSearch, Globe, KeyRound, RotateCw, X } from "@lucide/svelte";
  import { picking } from "./QuickPick.svelte";
  import { zoomLevel } from "./zoom";
  import { hostOf, matches, toUrl } from "./web";
  import BrowserStart, { servers, serverUrl } from "./BrowserStart.svelte";
  import { untrack } from "svelte";

  import type { Snippet } from "svelte";
  // lead / trail: the pane's own controls (drag grip; minimize, close), at the ends of the toolbar, which is the pane's header
  let { tab, lead, trail }: { tab: WebTab; lead?: Snippet; trail?: Snippet } = $props();
  const id = untrack(() => tab.id); // the pane remounts this for another tab

  let view: HTMLDivElement;
  let input: HTMLInputElement;
  let editing = $state(false);
  let address = $state("");
  $effect(() => {
    if (!editing) address = tab.url;
  });
  let error = $state("");
  let created = false; // the view exists (the first show made it, or it outlived a reload of this page)
  let focusPage = false; // give the page the keyboard once it's shown (an address was just entered)

  $effect(() => {
    inputs.set(id, input);
    return () => inputs.delete(id);
  });

  const radius = () => parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--r-pane")) || 16;

  // Follow the body: splits, the sidebar and the window all move it, mostly without resizing it. Not every frame (that
  // keeps the page drawing, and the Mac warm, for as long as the tab is up): a few frames' look after anything that
  // can move it (a resize, a transition or animation, a drag, the address), until it holds still, and a slow look
  // now and then for whatever else.
  let kick = () => {};
  $effect(() => {
    let last = "";
    let frame = 0;
    let still = 0; // frames it hasn't moved in
    const STILL = 20;
    const step = () => {
      frame = place() ? ((still = 0), requestAnimationFrame(step)) : ++still < STILL ? requestAnimationFrame(step) : 0;
    };
    kick = () => {
      still = 0;
      if (!frame) frame = requestAnimationFrame(step);
    };
    const ro = new ResizeObserver(kick);
    ro.observe(view);
    ro.observe(document.documentElement);
    const moves = ["resize", "transitionrun", "transitionend", "animationstart", "animationend"];
    for (const m of moves) window.addEventListener(m, kick, true);
    const slow = setInterval(() => frame || place(), 1000);
    kick();
    /** Show, place or hide the view where the body is now. True if that changed. */
    function place() {
      const r = view.getBoundingClientRect();
      const shown = !!tab.url && !error && r.width > 0 && r.height > 0 && !app.dragging && !app.floating && !picking() && !suggesting;
      const z = zoomLevel(); // CSS px × zoom = the window's logical px
      // Until the view exists a new address has to reach it too
      const key = shown ? [r.left, r.top, r.width, r.height, z, created ? "" : tab.url].join() : "";
      if (key === last) return false;
      last = key;
      if (!shown) return send(id, () => invoke("web_hide", { id })), true;
      // Opening its first page settles its project: whose cookies and logins
      const where = tab.artifact ? { artifact: tab.artifact } : { project: tab.project ?? null, folder: tab.folder ?? app.workspace };
      const args = { id, url: tab.url, ...where, x: r.left * z, y: r.top * z, width: r.width * z, height: r.height * z, radius: radius() * z };
      send(id, () =>
        invoke<string | null>("web_show", args).then(
          (project) => {
            if (project !== null) (tab.project = project), (tab.folder = undefined);
            created = true;
            kick(); // the address is no longer part of where it is
            if (focusPage) (focusPage = false), invoke("web_focus", { id });
          },
          (e) => (error = String(e)),
        ),
      );
      return true;
    }
    return () => {
      cancelAnimationFrame(frame);
      clearInterval(slow);
      ro.disconnect();
      for (const m of moves) window.removeEventListener(m, kick, true);
      kick = () => {};
      send(id, () => invoke("web_hide", { id }));
    };
  });
  // What else decides whether it's shown, and where
  $effect(() => {
    void [tab.url, error, app.dragging, app.floating, picking(), suggesting];
    kick();
  });

  function go(url = toUrl(address)) {
    if (!url) return;
    address = url;
    editing = false;
    error = "";
    input.blur();
    if (created) {
      tab.url = url;
      invoke("web_navigate", { id, url }).then(() => invoke("web_focus", { id }), (e) => (error = String(e)));
    } else {
      focusPage = true;
      tab.url = url; // the next frame shows the view, which opens it
    }
  }

  // What's typed, matched against this workspace's pages and servers: the address bar's list, under it
  type Pick = { url: string; label: string; detail: string; kind: "go" | "recent" | "server" };
  const picks = $derived.by((): Pick[] => {
    const q = address.trim();
    if (!editing || !q) return [];
    const url = toUrl(q);
    const out: Pick[] = url ? [{ url, label: q, detail: url.startsWith("https://www.google.com/search") ? "Search" : "Go to", kind: "go" }] : [];
    for (const v of matches(q, history[app.workspace] ?? []).slice(0, 6))
      if (v.url !== url) out.push({ url: v.url, label: v.title || hostOf(v.url), detail: v.url.replace(/^https?:\/\//, ""), kind: "recent" });
    const { here, others } = servers(app.workspace);
    const ql = q.toLowerCase().replace(/^(https?:\/\/)?localhost:?/, "");
    for (const s of [...here, ...others].filter((s) => ql && (String(s.port).startsWith(ql) || s.name.toLowerCase().includes(ql))).slice(0, 4))
      out.push({ url: serverUrl(s), label: `:${s.port}  ${s.name}`, detail: s.hint, kind: "server" });
    return out;
  });
  // Only "Go to" what's typed is no list worth hiding the page for
  const suggesting = $derived(picks.length > 1);
  let sel = $state(0);

  /** In this tab, or (`beside`) a tab next to it. */
  function open(url: string, beside = false) {
    if (!beside) return go(url);
    editing = false;
    address = tab.url;
    input.blur();
    openBrowser(url, id);
  }

  function key(e: KeyboardEvent) {
    const p = suggesting ? picks[sel] : undefined;
    if (e.key === "Enter") p ? open(p.url, e.metaKey) : go();
    else if (e.key === "Escape") {
      editing = false;
      address = tab.url;
      input.blur();
    } else if (suggesting && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      sel = (sel + (e.key === "ArrowDown" ? 1 : picks.length - 1)) % picks.length;
    } else if (p?.kind === "recent" && e.key === "Backspace" && e.shiftKey) {
      e.preventDefault();
      forgetVisit(p.url);
      sel = Math.min(sel, picks.length - 2);
    }
  }

  // Google's "This browser or app may not be secure" page: it won't sign in inside an embedded WebKit view
  const refused = $derived(/^https:\/\/accounts\.google\.com\/(v3\/)?signin\/rejected/.test(tab.url));

  // The site's saved logins, when the page has a password field (the key shows them to pick from or forget)
  const saved = $derived(logins[id]?.origin === originOf(tab.url) ? logins[id].users : []);
  let showLogins = $state(false);
  $effect(() => {
    if (!saved.length) showLogins = false;
  });
  const projectName = $derived(tab.project?.split("/").pop() || "");
  const answer = (a: "save" | "never" | "dismiss") => {
    delete asks[id];
    invoke("web_login_answer", { id, answer: a }).catch(() => {});
  };
  const fill = (user: string) => invoke("web_login_fill", { id, user }).then(() => (showLogins = false), (e) => console.warn(e));
  const forget = (user: string) => invoke("web_login_forget", { id, user }).catch(() => {});

  // A load that fails may never report finishing: Stop also clears it
  function reload() {
    if (error && !created) {
      error = "";
      return;
    }
    (loading[id] ? ((loading[id] = false), invoke("web_stop", { id })) : invoke("web_reload", { id })).catch(() => {});
  }
</script>

<div class="browser">
  <div class="toolbar">
    {@render lead?.()}
    <button class="icon-btn" onclick={() => browserGo(id, -1)} disabled={!tab.url || nav[id]?.back === false} title="Back (⌘[)"><ArrowLeft size={14} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={() => browserGo(id, 1)} disabled={!tab.url || nav[id]?.forward === false} title="Forward (⌘])"><ArrowRight size={14} strokeWidth={1.5} /></button>
    <button class="icon-btn" onclick={reload} disabled={!tab.url} title={loading[id] ? "Stop" : "Reload (⌘R)"}>
      {#if loading[id]}<X size={14} strokeWidth={1.5} />{:else}<RotateCw size={13} strokeWidth={1.5} />{/if}
    </button>
    <input
      class="address"
      class:loading={loading[id]}
      bind:this={input}
      bind:value={address}
      readonly={!!tab.artifact}
      aria-label={tab.artifact ? "Local preview" : "Address"}
      placeholder="Search or enter an address"
      spellcheck="false"
      autocomplete="off"
      oninput={() => ((editing = true), (sel = 0))}
      role="combobox"
      aria-expanded={suggesting}
      aria-controls="picks-{id}"
      aria-activedescendant={suggesting ? `pick-${id}-${sel}` : undefined}
      onfocus={() => input.select()}
      onblur={() => (editing = false)}
      onkeydown={tab.artifact ? undefined : key}
    />
    {#if saved.length}
      <button class="icon-btn" class:on={showLogins} onclick={() => (showLogins = !showLogins)} title="Saved logins"><KeyRound size={13} strokeWidth={1.5} /></button>
    {/if}
    {#if tab.artifact}
      <button class="icon-btn" onclick={() => invoke("reveal_path", { path: tab.artifact }).catch(() => {})} title="Reveal in Finder"><FolderSearch size={14} strokeWidth={1.5} /></button>
    {:else}
      <button class="icon-btn" onclick={() => invoke("open_url", { url: tab.url }).catch(() => {})} disabled={!/^https?:/.test(tab.url)} title="Open in your browser"><ExternalLink size={13} strokeWidth={1.5} /></button>
    {/if}
    {@render trail?.()}
  </div>
  <!-- Strips under the toolbar, not over the page: the page is a native view, above anything of ours in its place -->
  {#if asks[id]}
    {@const ask = asks[id]}
    <div class="strip" role="alertdialog" aria-label="Save login">
      <KeyRound size={13} strokeWidth={1.5} />
      <span class="text">
        {ask.update ? "Update the password for" : "Save the login for"} <strong>{ask.user || "this site"}</strong> on {hostOf(ask.origin)}{#if projectName}&nbsp;in {projectName}{/if}?
      </span>
      <button class="primary" onclick={() => answer("save")}>{ask.update ? "Update" : "Save"}</button>
      {#if !ask.update}<button class="ghost" onclick={() => answer("never")}>Never for This Site</button>{/if}
      <button class="icon-btn" onclick={() => answer("dismiss")} title="Not now" aria-label="Not now"><X size={13} strokeWidth={1.5} /></button>
    </div>
  {:else if refused}
    <div class="strip" role="alert">
      <KeyRound size={13} strokeWidth={1.5} />
      <span class="text">Google won't sign in inside the app. Finish in your browser; that sign-in stays in your browser.</span>
      <button class="primary" onclick={() => invoke("open_url", { url: tab.url }).catch(() => {})}>Open in Your Browser</button>
    </div>
  {:else if showLogins}
    <div class="strip">
      <KeyRound size={13} strokeWidth={1.5} />
      <span class="label">Fill in</span>
      <span class="users">
        {#each saved as user (user)}
          <span class="user">
            <button class="ghost" onclick={() => fill(user)}>{user || "No username"}</button>
            <button class="icon-btn" onclick={() => forget(user)} title="Forget this login" aria-label="Forget {user}"><X size={11} strokeWidth={1.5} /></button>
          </span>
        {/each}
      </span>
      <span class="where">{hostOf(tab.url)}{#if projectName}&nbsp;· {projectName}{/if}</span>
    </div>
  {/if}
  <div class="view" bind:this={view}>
    {#if error}
      <p class="note">{error}</p>
    {:else if !tab.url}
      <BrowserStart {open} />
    {/if}
    {#if suggesting}
      <!-- mousedown would blur the address bar, closing the list before the click lands -->
      <ul class="picks" id="picks-{id}" role="listbox" aria-label="Suggestions">
        {#each picks as p, i (p.kind + p.url)}
          <!-- svelte-ignore a11y_click_events_have_key_events (the address bar, a combobox, has the keys: ↑↓ ↵) -->
          <li
            id="pick-{id}-{i}"
            role="option"
            aria-selected={i === sel}
            class:sel={i === sel}
            onmousedown={(e) => e.preventDefault()}
            onclick={(e) => open(p.url, e.metaKey)}
            onmousemove={() => (sel = i)}
          >
            {#if p.kind === "server"}<span class="dot" aria-hidden="true"></span>{:else if p.kind === "go"}<Globe size={13} strokeWidth={1.5} />{:else}<span class="mark" aria-hidden="true">{hostOf(p.url)[0]?.toUpperCase()}</span>{/if}
            <span class="label" class:mono={p.kind === "server"}>{p.label}</span>
            <span class="detail">{p.detail}</span>
          </li>
          {#if i === 0 && p.kind === "go"}<li class="sep" role="presentation"></li>{/if}
        {/each}
        <li class="keys" role="presentation"><kbd>↑↓</kbd> choose <kbd>⌘↵</kbd> open beside <kbd>⇧⌫</kbd> forget <kbd>esc</kbd> back to the page</li>
      </ul>
    {/if}
  </div>
</div>

<style>
  .browser {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 38px;
    flex: none;
    padding: 0 6px 0 4px;
    background: var(--slab-head);
    border-bottom: 1px solid color-mix(in oklch, var(--border) 60%, transparent);
  }
  .toolbar > .icon-btn {
    width: 26px;
    height: 26px;
  }
  .toolbar > .icon-btn.on {
    background: var(--hover);
    color: var(--foreground);
  }
  .strip {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    min-height: 36px;
    padding: 4px 8px 4px 12px;
    border-bottom: 1px solid color-mix(in oklch, var(--border) 60%, transparent);
    border-left: 2px solid var(--gold);
    background: var(--card);
    font-size: 12.5px;
  }
  .strip > :global(svg) {
    flex: none;
    color: var(--muted-foreground);
  }
  .strip .text {
    flex: 1;
    min-width: 0;
  }
  .strip .label,
  .strip .where {
    flex: none;
    color: var(--muted-foreground);
  }
  .strip .users {
    display: flex;
    flex-wrap: wrap;
    flex: 1;
    min-width: 0;
    gap: 4px;
  }
  .strip .user {
    display: inline-flex;
    align-items: center;
  }
  .strip .user .icon-btn {
    width: 20px;
    height: 20px;
  }
  .ghost,
  .primary {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 10px;
    border-radius: var(--radius-md);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
  }
  .ghost {
    border: 1px solid var(--input);
    background: var(--background);
    color: var(--foreground);
  }
  .ghost:hover {
    background: var(--accent);
  }
  .primary {
    border: 0;
    background: var(--primary);
    color: var(--primary-foreground);
    box-shadow: var(--shadow-raised);
    font-weight: 500;
  }
  .primary:hover {
    opacity: 0.9;
  }
  .address {
    flex: 1;
    min-width: 0;
    height: 24px;
    margin: 0 4px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--r-control);
    background: var(--background);
    color: var(--foreground);
    font: inherit;
    font-size: 12px;
    outline: none;
    transition: border-color var(--dur-quick) var(--ease-standard), box-shadow var(--dur-quick) var(--ease-standard);
  }
  .address:focus {
    border-color: var(--gold-ring);
    box-shadow: 0 0 0 3px var(--gold-soft);
  }
  .address.loading:not(:focus) {
    color: var(--muted-foreground);
  }
  .view {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .picks {
    position: absolute;
    z-index: 2;
    top: 6px;
    left: 8px;
    right: 8px;
    margin: 0;
    padding: 6px;
    list-style: none;
    border-radius: var(--r-float);
    background: var(--popover);
    backdrop-filter: var(--blur-float);
    box-shadow: var(--sh-float);
  }
  .picks li[role="option"] {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 32px;
    padding: 0 10px;
    border-radius: var(--radius-md);
    font-size: 13px;
    cursor: pointer;
  }
  .picks li.sel {
    background: var(--gold-soft);
  }
  .picks li > :global(svg) {
    flex: none;
    color: var(--muted-foreground);
  }
  .picks .label {
    flex: none;
    max-width: 50%;
    overflow: hidden;
    white-space: pre;
    text-overflow: ellipsis;
  }
  .picks .mono {
    font-family: var(--font-mono);
    font-size: 12.5px;
  }
  .picks .detail {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 11.5px;
    color: var(--muted-foreground);
  }
  .picks .mark {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: var(--muted);
    font-size: 9px;
    font-weight: 600;
    color: var(--muted-foreground);
  }
  .picks .dot {
    flex: none;
    width: 7px;
    height: 7px;
    margin: 0 4px;
    border-radius: 50%;
    background: var(--diff-add-gutter);
  }
  .picks .sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border);
  }
  .picks .keys {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 8px 10px 2px;
    margin-top: 4px;
    border-top: 1px solid var(--border);
    font-size: 11px;
    color: var(--muted-foreground);
  }
  .picks .keys kbd:not(:first-child) {
    margin-left: 8px;
  }
  .note {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    height: 100%;
    margin: 0;
    padding: 0 24px;
    color: var(--muted-foreground);
    font-size: 13px;
    text-align: center;
  }
  kbd {
    padding: 1px 6px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--muted);
    font-family: inherit;
    font-size: 11px;
  }
</style>
