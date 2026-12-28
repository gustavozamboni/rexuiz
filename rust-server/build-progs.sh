#!/bin/sh
# Build Rexuiz's game code from the 1vs1 submodule, out of the sources:
# progs.dat (server), csprogs.dat (client), menu.dat, rexuiz-extra.cfg
# and the translations, what the main Makefile's update-qc puts in
# rexuiz.pk3. The Rust rules (src/rules) carry fingerprints of this
# progs.dat; the lockstep tests run on it with REXUIZ_TEST_PROGS.
#
#   rust-server/build-progs.sh [revision]
#
# The revision (default HEAD: the submodule's checked-out commit, without
# its uncommitted edits) is exported with git archive. gmqcc is built
# from the gmqcc submodule with CMake, out of its tree. Everything goes in
# target/progs (not in Git); the last line printed is the folder holding
# the files, for REXUIZ_TEST_PROGS:
#
#   REXUIZ_TEST_PROGS=$(rust-server/build-progs.sh | tail -n1) \
#       cargo test --release -p rexuiz-server -- --ignored
#
# The folder also holds rexuiz_qc-COMMIT.pk3 with those files: put in a
# server's game folder, it goes over its rexuiz.pk3 (packs load in name
# order, the later winning; `_` sorts after `.`), and the server offers
# its csprogs.dat to the clients. Removing it brings the release back.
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
    SET_CURL_PACKAGE=no progs.dat csprogs.dat menu.dat rexuiz-extra.cfg >/dev/null
cp "$SRC"/translations/*.po "$SRC"/
(cd "$SRC" && zip -q -X "rexuiz_qc-$COMMIT.pk3" progs.dat csprogs.dat menu.dat rexuiz-extra.cfg ./*.po)
realpath "$SRC"
