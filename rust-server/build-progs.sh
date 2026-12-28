#!/bin/sh
# Build the server's progs.dat and rexuiz-extra.cfg from the 1vs1
# submodule, out of the sources: the game code and settings a Rexuiz
# release built from that revision would ship (as the main Makefile's
# update-qc does). The Rust rules (src/rules) carry fingerprints of this code; the
# lockstep tests run on it with REXUIZ_TEST_PROGS.
#
#   rust-server/build-progs.sh [revision]
#
# The revision (default HEAD: the submodule's checked-out commit, without
# its uncommitted edits) is exported with git archive. gmqcc is built
# from the gmqcc submodule with CMake, out of its tree. Everything goes in
# target/progs (not in Git); the last line printed is the folder holding
# them, for REXUIZ_TEST_PROGS:
#
#   REXUIZ_TEST_PROGS=$(rust-server/build-progs.sh | tail -n1) \
#       cargo test --release -p rexuiz-server -- --ignored
set -eu
cd "$(dirname "$0")/.."
REV=${1:-HEAD}
OUT=target/progs
COMMIT=$(git -C 1vs1 rev-parse --short "$REV")

GMQCC="$OUT/gmqcc-build/gmqcc"
if [ ! -x "$GMQCC" ]; then
    cmake -S gmqcc -B "$OUT/gmqcc-build" -DCMAKE_BUILD_TYPE=Release >/dev/null
    cmake --build "$OUT/gmqcc-build" --target gmqcc -j4 >/dev/null 2>&1
fi
GMQCC=$(realpath "$GMQCC")

SRC="$OUT/1vs1-$COMMIT"
rm -rf "$SRC"
mkdir -p "$SRC"
git -C 1vs1 archive "$REV" | tar -x -C "$SRC"
# 1vs1/Makefile's own rules and flags, with the main Makefile's names.
make -s -C "$SRC" QCC="$GMQCC" SV_PROGNAME=progs.dat CL_PROGNAME=csprogs.dat CFG_NAME=rexuiz-extra.cfg \
    SET_CURL_PACKAGE=no progs.dat rexuiz-extra.cfg >/dev/null
realpath "$SRC"
