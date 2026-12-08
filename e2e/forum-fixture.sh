#!/usr/bin/env bash
# The Forum tests' repository, made afresh each run: real git, nothing canned. `harbor` has a main branch, a branch with a
# worktree (committed work, plus an uncommitted file), a branch with no worktree, and one already merged. `quay` is another
# project, for a second workspace. `docks` is a folder of repos, for a third: the first is a worktree whose main checkout is
# gone, so git can't read it.
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)/fixtures/.forum"
rm -rf "$root"
mkdir -p "$root/harbor"
cd "$root/harbor"

g() { git -c user.name=Tester -c user.email=tester@example.invalid -c commit.gpgsign=false "$@"; }

g init -q -b main
# What the Forum commits as, when asked to
git config user.name Tester
git config user.email tester@example.invalid
git config commit.gpgsign false
printf 'Harbor\n' > README.md
g add README.md
g commit -q -m "Start the harbor"

g switch -q -c merged-one
printf 'done\n' > done.txt
g add done.txt
g commit -q -m "Already merged work"
g switch -q main
g merge -q --no-edit merged-one

g switch -q -c loose-idea
printf 'maybe\n' > idea.txt
g add idea.txt
g commit -q -m "An idea nobody is on"
g switch -q main

g switch -q -c clash
printf 'Harbor, their way\n' > README.md
g add README.md
g commit -q -m "Rename the harbor"
g switch -q main
printf 'Harbor, our way\n' > README.md
g add README.md
g commit -q -m "Rename it differently"

g worktree add -q -b agent/T-1-auth "$root/harbor-agent-T-1-auth"
cd "$root/harbor-agent-T-1-auth"
mkdir src
printf 'export const login = () => "signed in";\n' > src/auth.ts
g add src/auth.ts
g commit -q -m "Add the login"
printf 'work in progress\n' > notes.txt

g init -q -b main "$root/quay"
cd "$root/quay"
g commit -q --allow-empty -m "Start the quay"

g init -q -b main "$root/gone"
g -C "$root/gone" commit -q --allow-empty -m "Start what goes"
g -C "$root/gone" worktree add -q -b orphan "$root/docks/a-orphan"
rm -rf "$root/gone"
g init -q -b main "$root/docks/b-slip"
g -C "$root/docks/b-slip" commit -q --allow-empty -m "Start the slip"
