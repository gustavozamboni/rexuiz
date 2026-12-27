#!/bin/sh
# Build a generated map: tools/maps/build.sh NAME [OUT_DIR]
# Runs tools/maps/NAME.py (and NAME_assets.py and vehicles.py when the map
# has them), compiles with q3map2 (BSP, vis, light) and packs the map, its
# mapinfo, the .map source and the made textures, sky, shaders and models
# into OUT_DIR/map-NAME.pk3 (default: the current folder).
# Needs q3map2 (Q3MAP2, default ~/Bureau/rexradiant/q3map2.x86_64), the game
# data (REXUIZ, default ~/Rexuiz, which holds data/) and python3 with Pillow
# and numpy. Downloads go to ~/.cache/rexuiz-maps. The build happens in a
# temporary folder.
set -eu
name=$1
out=$(cd "${2:-.}" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
q3map2=${Q3MAP2:-$HOME/Bureau/rexradiant/q3map2.x86_64}
game=${REXUIZ:-$HOME/Rexuiz}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
data=$work/base/data
mkdir -p "$data/maps" "$data/scripts"
if [ -f "$here/${name}_assets.py" ]; then
    python3 -I "$here/${name}_assets.py" "$data"
    # q3map2 reads the shaders its shaderlist names; the game reads them all.
    echo "$name" > "$data/scripts/shaderlist.txt"
fi
if grep -q vehicle_car "$here/$name.py"; then
    python3 -I "$here/vehicles.py" "$data"
fi
python3 -I "$here/$name.py" "$data/maps/$name.map"
cp "$here/$name.mapinfo" "$data/maps/"
cd "$data"
q() { "$q3map2" -game rexuiz -fs_basepath "$game" -fs_basepath "$work/base" "$@"; }
q -meta "maps/$name.map" > "$work/bsp.log"
q -vis -saveprt -fast "maps/$name.map" > "$work/vis.log"
q -light -deluxe -fast -samples 2 -filter -bounce 1 "maps/$name.map" > "$work/light.log"
rm -f scripts/shaderlist.txt "$out/map-$name.pk3"
zip -q -9 -r "$out/map-$name.pk3" "maps/$name.bsp" "maps/$name.mapinfo" "maps/$name.map" $(ls -d textures env scripts models 2>/dev/null)
echo "built $out/map-$name.pk3"
