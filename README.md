# Pretorium

A macOS workspace for running a fleet of coding agents (Claude Code, Codex, Antigravity, Grok, OpenCode, Muse
Code) side by side: tiled terminals across workspaces, their boards and windows, with a file tree, editor, diffs and
git alongside, plus views for the agents' usage limits, skills and settings.

Built with Tauri 2 (Rust) and SvelteKit (Svelte 5).

## Opening local links

Click a file path or a named link in a terminal to open it beside the agent. Relative paths start in that
terminal’s working directory. Links in local Markdown previews start in the document’s folder.

HTML reports and PDFs open in a private browser pane. HTML can load scripts, styles and images from its folder
and subfolders. Press ⌘R in the preview to reload a regenerated report. Open HTML from the file tree to edit it.
Images and other supported media use their built-in viewers. A link like `src/main.rs:12:5` jumps to the line and
column in the editor. Archives and unsupported binaries are revealed in Finder.

For web addresses in a terminal, click to copy or ⌘-click to open in Pretorium.

## Development

```sh
bun install
bun run tauri dev      # the app, with hot reload
bun test               # frontend unit tests
bun run check          # type check
cd src-tauri && cargo test
```

## Releases and updates

Installed copies update themselves: soon after launch (and twice a day) the app reads `latest.json` from this repo's
latest GitHub release, and "Check for Updates…" in the app menu does the same on demand. An update is only installed
if its signature matches the public key in `tauri.conf.json` (`plugins > updater`) and records the version
`latest.json` announces.

To release:

1. Bump `version` in `src-tauri/tauri.conf.json` (also `package.json` and `src-tauri/Cargo.toml`, to keep them in
   step), commit and push.
2. Run the **Release** workflow (Actions tab). It builds a universal app and creates a draft release with the `.dmg`,
   the signed update archive and `latest.json`.
3. Publish the draft. Installed apps see it from then on.

The workflow needs the repository secret `TAURI_SIGNING_PRIVATE_KEY`: the contents of `~/.tauri/pretorium.key`, the
updater's private key. Keep a backup of it outside this machine: without it, installed copies can never be updated
again.

A local build signs updates when the key is in the environment:

```sh
TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/pretorium.key)" bun run tauri build   # src-tauri/target/release/bundle/
```

The workflow also signs the app with a Developer ID and notarizes it. A stable signature is what lets macOS remember
the permissions it granted (folder access, keychain "Always Allow") across updates; an ad-hoc signed build looks like a
new app every time. It needs the repository secrets `APPLE_CERTIFICATE` (the "Developer ID Application" certificate
and key as a base64'd `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, and for notarization `APPLE_ID`,
`APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`; the workflow stops if any is missing. Local builds stay
ad-hoc signed unless the same variables are set. See <https://v2.tauri.app/distribute/sign/macos/>.
