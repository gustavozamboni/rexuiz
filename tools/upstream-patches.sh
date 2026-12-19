#!/bin/sh
# List the upstream Rexuiz commits not reviewed yet (UPSTREAM-PATCHES.md).
#
# Fetches kasymovga/rexuiz (remote "upstream") and the submodules'
# origins, without checking anything out: the pinned submodule revisions
# and their local edits stay as they are. For each repository, prints the
# commits after the revision in the "Reviewed up to" table, with the
# files they change.
set -eu
cd "$(dirname "$0")/.."
reviewed() {
    # The revision reviewed for repository $1, from the table.
    sed -n "s/^| kasymovga\/$1 [^|]*| \([0-9a-f]*\) |.*/\1/p" UPSTREAM-PATCHES.md | head -1
}
show() {
    # $1 name, $2 git directory, $3 branch.
    rev=$(reviewed "$1")
    if [ -z "$rev" ]; then
        echo "== $1: no reviewed revision in UPSTREAM-PATCHES.md" >&2
        return
    fi
    count=$(git -C "$2" rev-list --count "$rev..$3")
    echo "== $1: $count new commit(s) since $rev"
    [ "$count" = 0 ] || git -C "$2" log --reverse --format='--- %h %cs %s' --stat=100 "$rev..$3" | grep -v '^$'
}
git fetch -q upstream
show rexuiz . upstream/master
for repo in 1vs1 DarkPlacesRM rexdlc; do
    git -C "$repo" fetch -q origin
    show "$repo" "$repo" origin/master
done
