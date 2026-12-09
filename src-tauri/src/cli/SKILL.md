---
name: pretorium
description: Work with the project's issues and pull requests through Pretorium. Use when a task names an issue or pull request (#41, L-12), asks to open a pull request, or asks you to answer review comments.
---

# Pretorium

Pretorium tracks this project's work in two places:

- **GitHub** items are written `#41`. Use `gh` for them, as usual.
- **Local** items are written `L-12`. They live only on this machine, in the repository's `.pretorium` folder. Use the `pretorium` command for them. It works from any folder of the repository, worktrees included.

## Before you start

Read the item first, with its comments:

```sh
pretorium issue view 12 --comments      # or: gh issue view 41 --comments
```

To see who else is working in the repository, and on which branch: `pretorium run list`.

## Opening a pull request

When the work is committed on its branch:

```sh
pretorium pr create --issue 12 --title "Short summary" --body-file - <<'MD'
What changed and why.
MD
```

`--issue` links the issue, which closes when the pull request merges. Leave out `--head` to use the current branch.

## Answering review comments

```sh
pretorium pr view 18 --comments --unresolved
```

Fix each one, commit, then mark it resolved: `pretorium pr resolve 18 <comment-id>`. Reply with `pretorium pr comment 18 --body-file -` when a comment needs an answer instead of a change.

## Strategy stages

When Pretorium's Strategy board started you, your prompt ends with what to write and a `pretorium stage done N` command. Write the note it names in `.pretorium/strategy/`, then run that command; if the work can't be done as asked, write why there and run `pretorium stage problem N "what's wrong"`. Earlier steps' notes are in the same folder. Moving the work on is the user's call: never start the next step yourself. A delivery's prompt lists its own steps; after merging, `pretorium stage clean N` removes the worktree and branch, and only if main has all their work.

## Rules

- Never merge, close, delete or publish anything unless you were asked to. Those commands ask for confirmation; don't pass `--yes` on your own.
- Write bodies through `--body-file -` (stdin), so quotes and newlines arrive intact.
- `--json` gives machine-readable output with gh's field names (`number`, `title`, `state`, `headRefName`, …).
- Full reference: `pretorium help --all`. Setup problems: `pretorium doctor`.
