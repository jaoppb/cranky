#!/bin/sh
# The record of a passed `just check`, and the pre-push hook that trusts it.
#
#   gate.sh run <command...>   runs the gate and, on a pass, records the tree it passed on
#   gate.sh push               pre-push: reads git's ref lines and runs what the push needs
#
# Any doubt (a git failure, no or unreadable record, a change since) means the full gate.

say() {
    printf 'gate: %s\n' "$*" >&2
}

# The record lives in the git directory of this worktree alone, so it is never committed or shared.
record_path() {
    git_dir=$(git rev-parse --git-dir) && [ -n "$git_dir" ] && printf '%s/cranky-gate-passed\n' "$git_dir"
}

# Prints the tree of HEAD, only when nothing in the worktree differs from it. A warning of
# `git status` counts as a difference.
clean_tree() {
    changes=$(git status --porcelain --untracked-files=all 2>&1) || return 1
    [ -z "$changes" ] || return 1
    tree=$(git rev-parse --verify --quiet 'HEAD^{tree}') && [ -n "$tree" ] && printf '%s\n' "$tree"
}

# record_pass <record> <tree before the run>
record_pass() {
    after=$(clean_tree) || after=
    if [ -z "$2" ] || [ "$2" != "$after" ]; then
        say "pass not recorded: the worktree was not clean and unchanged for the whole run"
    elif [ -n "${CRANKY_GOLDEN:-}" ]; then
        say "pass not recorded: CRANKY_GOLDEN is set"
    elif ! { printf '%s\n' "$after" >"$1.tmp" && mv -f -- "$1.tmp" "$1"; }; then
        say "pass not recorded: cannot write $1"
    fi
}

run() {
    record=$(record_path) || record=
    # Dropped before the run, so a failed or interrupted one leaves none.
    if [ -n "$record" ]; then
        rm -f -- "$record" || exit 1
    fi
    before=$(clean_tree) || before=
    "$@" || exit
    if [ -n "$record" ]; then
        record_pass "$record" "$before"
    else
        say "pass not recorded: no git directory"
    fi
}

# pushes_head <local ref> <local sha>
pushes_head() {
    branch=$(git symbolic-ref --quiet HEAD) && [ -n "$branch" ] || return 1
    # git names the ref as it was typed: `git push origin HEAD` sends `HEAD`.
    [ "$1" = "$branch" ] || [ "$1" = HEAD ] || return 1
    head=$(git rev-parse --verify --quiet 'HEAD^{commit}') && [ "$2" = "$head" ]
}

# covered <git's ref lines>: succeeds, printing the tree, only when the record covers the push;
# otherwise fails, printing why.
covered() {
    case $1 in
    *'
'*)
        echo "several refs are pushed"
        return 1
        ;;
    esac
    set -f
    # shellcheck disable=SC2086 # split into the four fields; ref names hold no spaces
    set -- $1
    set +f
    # An up-to-date push gives no line at all.
    if [ $# -ne 4 ]; then
        echo "git named no ref to push"
        return 1
    fi
    if ! pushes_head "$1" "$2"; then
        echo "the push is not the checked-out branch at HEAD"
        return 1
    fi
    if ! { record=$(record_path) && passed=$(cat -- "$record" 2>/dev/null) && [ -n "$passed" ]; }; then
        echo "there is no readable record of a pass"
        return 1
    fi
    if ! tree=$(clean_tree); then
        echo "the worktree is not clean"
        return 1
    fi
    if [ "$tree" != "$passed" ]; then
        echo "the tree of HEAD is not the one that passed"
        return 1
    fi
    printf '%s\n' "$tree"
}

push() {
    refs=$(cat) || refs=
    if result=$(covered "$refs"); then
        say "skipping \`just check\`: it already passed on tree $result from a clean worktree; running the network checks"
        exec just deps-check workflows-check
    fi
    say "running \`just check\`: $result"
    exec just check
}

case ${1:-} in
run)
    shift
    run "$@"
    ;;
push)
    push
    ;;
*)
    echo "usage: gate.sh run <command...> | push" >&2
    exit 2
    ;;
esac
