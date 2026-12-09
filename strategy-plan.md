# Strategy: implementation plan

## Context

The War Table is gone (PR #8). Strategy replaces it: one kanban per workspace where a card is a git worktree, and each
column has an agent with a prompt. Moving a card to a column starts that column's agent in the worktree. The design is
approved: https://claude.ai/artifact/NspLDcheXjPpYQRWEeJ3sT

Decided by the user:
- It's called "Strategy", and all of a workspace's repos share one board, marked in the repo colours.
- Cards never advance by themselves.
- Delivery's agent merges and cleans up itself, from the main checkout, after asking. It merges into local main and pushes nothing.

Work on branch `feat/strategy`, worktree `../fleet_command-strategy` (needs `bun install`). Not on main: `tauri dev` runs
from there, so a half-built database schema would reach the real data. First commit: this plan as `strategy-plan.md`,
beside `boards-plan.md`.

## The model

- **Board**: a workspace's columns and cards, keyed by the workspace's folder.
- **Card**: a worktree that's been placed, keyed by its path. Size, commits and conflicts are read from git, never stored.
  The main checkout and detached worktrees are never cards.
- **Shelf** ("Not in a column"): worktrees with no card, or whose column was removed. Computed, not stored.
- **Stage**: one visit of a card to a column: agent, what you wrote, how it ended, its note. The last one is current.
- **Run**: today's Forum run (`runs` table). One open run per branch stays the rule.

## Where this differs from the mockups

| Mockup | Plan | Why |
| --- | --- | --- |
| Notes in the main checkout, `.pretorium/strategy/<worktree>/` | In the worktree, `.pretorium/strategy/design.md`, and copied into the app's database | Codex's sandbox refuses writes outside the worktree (tested, codex 0.172). The copy survives the worktree |
| Delivery's agent removes the worktree with git | It runs `pretorium stage clean`: checks main has the work, saves local files, then removes the worktree and branch | `git worktree remove` deletes ignored files such as `.env` without a word (tested) |
| No send-back setting | Column settings gain "If it finds a problem, send back to" | "Send back to Implementation" needs a target once columns are customizable |
| No such state | "Your turn": the agent stopped without reporting | It will happen, and the card mustn't look like it's working |

## Storage

Migration 4 in `src-tauri/src/forum/store.rs` (`forum.sqlite`). Prompts and agents live here and never in the repo, by the
rule already written there: a downloaded repo must not get to run anything.

```
strategy_columns  id, board, pos, name, agent ('' = none), prompt, ask, note, back_to?, delivers
strategy_cards    id, board, repo, worktree, branch, tip (last seen), title, column_id?, moved_at, merged_sha?, delivered_at?, created_at
                  unique (board, worktree) where delivered_at is null
strategy_stages   id, card_id, column_name, note_file, agent, input, prompt, shell_id?, run_id?,
                  state: queued | started | done | problem, summary, note, created_at, reported_at?
```

`.pretorium/strategy/` in the checkout the agent starts in (the worktree; the main checkout for Delivery):
- `brief.md`: what you wrote first. Then one note per column.
- `stage.json`: `{stage, column, note, repo, worktree, branch, target, state, summary, cleaned?}`. The app writes it when a
  stage starts, the CLI updates it.

Rules:
- Start calls `local::exclude` and stops unless `excluded` is then true. Most repos don't have the rule yet (this one doesn't), and
  without it agents would commit these files.
- A `.pretorium` or `strategy` that's a symlink is refused, so a repo can't point the app's writes elsewhere.
- Note names match `[a-z0-9-]+\.md`, are unique on the board and aren't `brief.md`.
- What an agent wrote is data: notes up to 256 KB through `renderMarkdown` (sanitized), summaries up to 300 characters as text.

## How an agent reports

| Command | Does |
| --- | --- |
| `pretorium stage` | Shows the stage here and its notes |
| `pretorium stage done 12 ["summary"]` | Reports stage 12 finished. Refused until its note is written |
| `pretorium stage problem 12 "what's wrong"` | Reports a problem |
| `pretorium stage clean 12` | Delivery only: see below |

The number is the stage's id, given in the prompt. The CLI looks for it in the `stage.json` of the current checkout, then the
main one, and refuses any other id. So an agent that changed folder, or an old one resumed later, can't report on someone
else's stage. Files are written by temp file and rename.

Every prompt ends with fixed text that column settings can't remove: where to write the note, and the two report commands.

`Forum::collect()` reads each card's current stage whatever its state, so "done" after "problem" counts. It stores state,
summary and note. Called from `on_poll` (before its early return, off the main path), from `strategy_get`, and by Start.

## What a card shows

Pure `cardState(card, stage, run, shell)` in `strategy.ts`, first match wins:

1. Queued → **Queued**; if the stage before ended any other way than done → "Didn't start" + Start anyway
2. Shell asking → **question** (Answer) or **approval** (Allow/Deny through `pty_answer` when `answerable`, else Answer)
3. Shell busy → **Working**, with `nowLine(doing)`
4. Done → **Done**, summary, "Move to <next column>"; in a delivering column, what's still missing
5. Problem → **Found a problem**, summary, "Send back to <back_to, or the column before>"
6. Run open, agent not seen yet → "Starting"
7. An agent in the shell, idle → **Your turn** (with or without a run: a pane restarts its agent without one)
8. Else → **No agent running**: "Resume" when its session is known, else "Start <agent>"

Tally: need you = question, approval, your turn, problem, didn't start; ready = done; working = working, starting.

Done cards on a visible board count as `seen` in the poll. Otherwise an agent that finished out of view keeps its attention
mark and never hibernates, and every Done card would hold its agent in memory.

## Flows

**Start** (drop or button → sheet → Start). `strategy_start`, under the repo's lock, in this order:
1. Check everything that can refuse, and make the worktree if it's new.
2. Close the card's old run as `moved_on`, end its shell and wait for its processes to go.
3. `collect` its last report and note.
4. Write `brief.md`, `stage.json` and the prompt file; insert run and stage; move the card.

The window then types `taskLaunch`'s command with `queueInput` and opens the side terminal, as the Forum does. If that never
happens, `RunTrack` ends the run as `never_started` after 60 s and the card offers Start again. The repo's setup command runs
until an agent has been seen on the card, so a failed setup is retried.

**Other agents in the folder.** Agents from the + button have no run, so the one-run rule misses them. The sheet looks for
shells with an agent in the worktree (`under(s.cwd, …)`, as `gitActions.ts` does) and asks before starting beside them.

**Queue** ("Start when it's done"). The card moves, with a `queued` stage holding agent and prompt. When the stage before is
done and its shell isn't busy, each window with the app open calls `strategy_start` with the queued stage's id. The backend
refuses it under the lock if it's no longer queued, so one window wins. If that agent found a problem, quit or was cut off,
nothing starts by itself. Moving the card again replaces the queued stage.

A queued agent has no terminal on screen, and a shell only starts when one is made. New `startHidden(id, cwd)` in
`Terminal.svelte` uses the existing `create()` in an off-screen container and lets go of it on the usual timer. Agents need a
view at the start: it's what answers their colour and theme questions.

**Send back**: Start with the sheet on `back_to`; `{handoff}` includes the note that says what's wrong.

**Move without starting / a column with no agent**: only the placement changes. A running agent is left alone.

**New worktree**: the sheet plus repo and name. `feat/<gitops::slug(name)>` from the repo's main branch, at
`worktree_of_branch`, with a number if taken (as `agent_worktree` does).

**Resume**: same shell id, a new run on the same stage, `resumeCommand(agent_resume(shell))`. Refused if an agent is in that shell.

**Worktree gone by other means** (the Forum can already remove one): if main has the card's last seen tip it goes to Delivered,
else it leaves the board and its record stays. Only decided after git has listed the repo's worktrees successfully.

### Delivery

Start in a column with `delivers` set, with these differences:
- **Checklist in the sheet.** It can't start while the main checkout has uncommitted changes or is on another branch (the agent
  would have to move your work aside), while the worktree has uncommitted files, or while another delivery is going in that
  repo. Conflicts and checks that haven't passed are warnings: they're the agent's job. An agent in the main checkout is asked
  about. Reuses `review_mergeable`, `mergeBlock`, `checkRows`.
- **Where.** The agent starts in the main checkout, its run recorded on the card's branch. The notes so far are written to that
  checkout's `.pretorium/strategy/`. Claude and Codex get `--add-dir <worktree>` after the prompt (Claude's takes a list and
  would swallow it).
- **Fixed steps**, in the text settings can't remove: in the worktree, merge main into the branch, resolve conflicts and run the
  checks. Ask the user before merging. Merge in the main checkout, by the repo's merge strategy. `pretorium stage clean`, write
  the note, `pretorium stage done`. Never push, stash, force, `reset --hard`, `checkout --` or `clean`.
- **Delivered** is git's word, not the agent's: the worktree is gone and main has the tip. Otherwise the card says what's missing.
  A delivered card's agent is ended once it's idle and off screen, which also closes its run.

**`stage clean`** takes repo, worktree, branch and target from `stage.json`, calls `gitops::cleanup`, and only then marks a linked
local issue or pull request merged. It records the tip and main's commit in `stage.json`.

### Cleaning up without losing work

In `gitops::cleanup`, so the Forum and `pretorium pr merge --delete-branch` are fixed too. Today the Forum trusts that a
branch *name* was merged once: commit again after a squash, press "Remove worktree and branch", and the commit is gone.
- `merged_here: bool` becomes the merged commit, if one is recorded. The new `is_in(commit, tip)` must hold for main or for that
  commit: the tip is in its history, or merging it changes nothing (`merge-tree`; covers a squash; a conflict means no).
- The branch is deleted with `update-ref -d <ref> <checked tip>`, so one that moved meanwhile stays.
- `git worktree prune` first, so a cleanup cut off halfway can be finished.
- Ignored files that main lacks, or has differently, are copied to a fresh `<main>/.pretorium/kept/<branch>/` folder. Only a
  named list of rebuildable folders is skipped (`node_modules`, `target`, `dist`, `.svelte-kit`, `.venv`…), plus `.pretorium`,
  `.DS_Store` and `*.log`. Main's files are never overwritten. If a copy fails, nothing is removed.

## Code map

**Backend**
- `forum/gitops.rs`: `is_in`, `keep_local`, `cleanup` as above. Callers: `cleanup_review`, `cli/commands.rs` (`pr merge`).
- `forum/local.rs`: `branch_was_merged` returns the merged commit.
- `forum/store.rs`: migration 4 and its queries.
- New `forum/strategy.rs`: default columns (agents and prompts from the canvas), the flows, `collect`, and the commands
  `strategy_get`, `strategy_place`, `strategy_start`, `strategy_resume`, `strategy_column_save`, `strategy_column_move`,
  `strategy_column_remove`. Through `with`/`change`, so `tasks-changed` reaches every window. Ending a shell is passed in as a
  closure: the harness has no terminals.
- `forum/mod.rs`: `start_run` split so its body can run with the lock already held, and may create a branch; `run_start` still
  refuses a missing one. Never call it inside `db()`.
- `lib.rs`: an `end_shell` that waits, shared with `pty_kill`; commands registered; Strategy in the View menu, so `⇧⌘Y` works with
  a browser tab focused.
- `cli/mod.rs`, `cli/commands.rs`, `cli/SKILL.md`: `stage`. `harness.rs`: `strategy_*`, in the fixtures only.

**Frontend, new in `src/lib`**

| File | Holds |
| --- | --- |
| `strategy.ts` + `strategy.test.ts` | Types; `cardState`, `tally`, `fillPrompt` (an empty variable takes its paragraph with it), `handoff`, `fixedText`, `shelf`, `nextColumn`, `backColumn`, `titleOf(branch)` |
| `strategyView.svelte.ts` | State (open, data, sheet, settings), toggle and close, `watchStrategy` (loads the board, hears `tasks-changed`, starts what's queued), start, resume, open a card |
| `strategyGit.ts` | Commits and conflicts per card, cached by tips, with `conflictsWithMain` exported from `forumGit.ts`. Only while the page is open. +/− come from `diffs` |
| `Strategy.svelte` | The page: header, trays, shelf, Delivered, drag and drop (HTML5, as `BoardsOverview.svelte`) |
| `StrategyCard.svelte`, `StrategySheet.svelte`, `StrategyColumn.svelte` | A card; the move, new-worktree and delivery sheet; a column's settings |

**Frontend, changed**
- `+page.svelte` (page, `⇧⌘Y`, `⌘W`, `watchStrategy`), `WorkspaceBar.svelte` (button beside the Forum's).
- `forumView.svelte.ts`, `state.svelte.ts`, `workspaces.svelte.ts`: the Forum, Strategy and the drawer's views take turns.
- `SideTerminal.svelte`: for a card, the repo chip, title, path of stages with their notes, and "Open as a pane". With no shell it
  offers Resume instead of a terminal, since mounting one starts an empty shell.
- `Terminal.svelte`: `startHidden`. `agents.svelte.ts`: Done cards in `inView`.
- `Notices.svelte`: a card's agent gets a notice that opens it; today agents without a tab get none.

"Open as a pane" adds a term tab with the shell's own id. The dock lets go first (`closeDock`, `tick`, then add), or its cleanup
disposes the view the pane just took. From then on the card goes to the pane (`showTab`), and starting the next stage closes
that tab, or a reload would start the old agent again.

## Phases (a commit each, app usable after every one)

1. **Cleanup that can't lose work.** `is_in`, `keep_local`, prune, with tests. Fixes the Forum today; needs nothing below.
2. **Records and reporting, nothing visible.** Migration, `strategy.rs`, the CLI without `clean`, the skill text.
3. **The board.** Page, button, key, live cards, shelf, placing, the sheet, New worktree, Start, Allow/Deny, worktrees gone by other
   means, and no empty shell for a card without one. Delivery can hold cards but not start yet.
4. **The side terminal.** Path and notes, Open as a pane, Resume.
5. **Queue, stop and start, send back.**
6. **Column settings.** Edit, add, move, remove.
7. **Delivery.** Checklist, start in the main checkout, `stage clean`, Delivered.
8. **Edges.** Notices, menu, e2e README, light, dark and narrow windows against the canvas.

## Verification

- `cargo test`
  - Cleanup: a squash is allowed, also after main moved on; a commit after the squash is refused; a reused branch name; a cut-off
    cleanup finishes; `.env` and an ignored `data/` are kept, main's untouched, a second time doesn't overwrite the first.
  - Records: a version 3 database with runs migrates; defaults are seeded once; a repo without the exclude rule gets it.
  - Stages: Start keeps the old agent's last report and note; a queued stage starts once for two callers, and not after a problem;
    done after a problem counts; another id, a malformed file and a symlink are refused.
  - Delivery: refused on a dirty main, another branch, or beside another one; done with the worktree still there isn't Delivered.
- CLI tests: no note yet, a wrong id, from a subfolder, and Delivery's stage reported from inside the worktree.
- `bun test`: every row of `cardState`, `fillPrompt`, `shelf`, `backColumn`. `bun run check` after each phase.
- New `e2e/tests/7-strategy.e2e.ts` on `/e2e/forum` (real git through the harness, shells from `window.__e2eShells`): place from the
  shelf, drop → sheet → the command typed, a report turning the card Done, queue, send back, a column edited and kept, a
  delivery. Needs `nvm use 24` and Docker.
- By hand, with the user's own app closed (same bundle id, same data): a small feature through all five columns with real agents in
  a throwaway repo; quit with an agent working, then Resume; two windows with one queued card.

## Risks to check early

- **The database is shared.** Once a dev build migrates it, an installed 0.5.2 refuses it and its Forum is off until it's updated.
  Copy `forum.sqlite` before the first real run.
- **Codex asks before commits.** Its sandbox can't write the main repo's `.git` from a worktree (tested). It shows on the card as an
  approval. Not worked around: opening `.git` to it would let it write hooks.
- **An old `pretorium` first on PATH.** In a dev build's terminals `~/.local/bin` may come before the app's own folder, and the
  installed CLI has no `stage`. Check in phase 2.
- **"Ask before you merge" is an instruction, not a lock.** An agent set to run without approvals could skip it. The checklist and
  `stage clean` guard against losing work; the merge is local, so it can be undone.
- **Main is live.** A delivery changes files `tauri dev` is watching, and you may edit main while it runs. The fixed steps forbid
  commands that would throw your edits away.

## Left out

Auto-advance, filtering by repo, ordering cards by hand, renaming a card, pushing, and GitHub pull requests on delivery. Source
Control's own worktree removal (`gitActions.ts`) also deletes ignored files; it calls git directly and isn't changed here.
