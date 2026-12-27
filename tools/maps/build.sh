#!/bin/sh
# Build a generated map: tools/maps/build.sh NAME [OUT_DIR]
# Runs tools/maps/NAME.py, compiles with q3map2 (BSP, vis, light) and packs
# maps/NAME.bsp, .mapinfo and the .map source into OUT_DIR/map-NAME.pk3
# (default: the current folder). Needs q3map2 (Q3MAP2, default
# ~/Bureau/rexradiant/q3map2.x86_64) and the game data (REXUIZ, default
# ~/Rexuiz, which holds data/). The build happens in a temporary folder.
set -eu
name=$1
out=$(cd "${2:-.}" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
q3map2=${Q3MAP2:-$HOME/Bureau/rexradiant/q3map2.x86_64}
game=${REXUIZ:-$HOME/Rexuiz}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/maps"
python3 "$here/$name.py" "$work/maps/$name.map"
cp "$here/$name.mapinfo" "$work/maps/"
cd "$work"
"$q3map2" -game rexuiz -fs_basepath "$game" -meta "maps/$name.map" > bsp.log
"$q3map2" -game rexuiz -fs_basepath "$game" -vis -saveprt -fast "maps/$name.map" > vis.log
"$q3map2" -game rexuiz -fs_basepath "$game" -light -deluxe -fast -samples 2 -filter "maps/$name.map" > light.log
rm -f "$out/map-$name.pk3"
zip -q -9 "$out/map-$name.pk3" "maps/$name.bsp" "maps/$name.mapinfo" "maps/$name.map"
echo "built $out/map-$name.pk3"
