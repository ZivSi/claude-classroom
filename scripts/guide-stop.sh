#!/bin/sh
# Claude Code runs this when Claude wants to stop (.claude/settings.json). If the program has changed since docs/GUIDE.md was changed, it sends
# Claude back once to bring the guide up to date: the "?" in the classroom answers from it. Whoever changes nothing that a user can notice says
# so in the message of the commit: "Guide: no change needed". scripts/hooks/commit-msg asks for the same.
case $(cat) in *'"stop_hook_active":true'* | *'"stop_hook_active": true'*) exit 0 ;; esac
cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null || exit 0
cd "$(git rev-parse --show-toplevel 2>/dev/null)" 2>/dev/null || exit 0
[ -f docs/GUIDE.md ] || exit 0

# It is being changed right now.
[ -z "$(git status --porcelain -- docs/GUIDE.md)" ] || exit 0
# Nobody sees tests, and the old app is not supported any more.
set -- crates plugin installer ':!crates/app' ':!crates/*/tests/*' ':!*/tests.rs' ':!crates/*/examples/*'
last=$(git log -1 --format=%H -- docs/GUIDE.md)
[ -n "$last" ] || exit 0
# After a merge that took the guide of one side, those of the other side brought their own changes to it too.
own=$(git log --full-history --no-merges --format='  %h ' "$last..HEAD" -- docs/GUIDE.md)
new=$(git log --no-merges --invert-grep --grep='^Guide: no change needed' --format='  %h %s' "$last..HEAD" -- "$@" | { [ -z "$own" ] && cat || grep -vF -- "$own"; } | head -8)
open=$(git status --porcelain -uall -- "$@" | head -8)
[ -n "$new$open" ] || exit 0
{
    echo 'The program has changed, but docs/GUIDE.md has not. The "?" in the classroom answers questions of the user from that file.'
    [ -z "$new" ] || printf 'Commits since then:\n%s\n' "$new"
    [ -z "$open" ] || printf 'Not committed yet:\n%s\n' "$open"
    echo 'Bring docs/GUIDE.md up to date now: only what a user can notice, short, at most 16,000 characters, with the real names of the buttons.'
    echo 'If a user can notice none of it, say so honestly: a commit with the line "Guide: no change needed" in its message.'
} >&2
exit 2
