# Blender tools

## `gltf_to_iqm.py`: a glTF character into a Rexuiz player model

The Rust viewer and server also read glTF models directly
(`rust-assets/src/gltf.rs`), and the Rust server accepts glTF player
models (`sv_rust_gltf_playermodels`). For DarkPlaces servers and
players, a player model still needs this conversion: Rexuiz's QuakeC
accepts only `.zym`, `.dpm`, `.md3`, `.psk` and `.iqm` names, and
DarkPlaces reads no glTF.

Converts a rigged glTF character, with an animation library made for the
same skeleton, into an IQM (version 2) player model that DarkPlaces and the
Rust viewer animate (`rust-assets/src/iqm.rs`).

```sh
blender -b --factory-startup --python tools/blender/gltf_to_iqm.py -- \
    CHARACTER.gltf ANIMATIONS.glb OUT_DIR NAME
```

It writes `OUT_DIR/models/player/NAME.iqm`, the colour texture of each
mesh as `OUT_DIR/models/player/NAME_<mesh>.png`, which the IQM names as
materials, and the model selector's entry `NAME.txt` with its picture
`NAME.png`, so the model appears in the Player settings. Checked with Blender 5.1.

- **Size and axes:** the model is scaled to stand 69 units tall, feet at
  z = -24 (the player box, -24 to 45), and turned to face +X.
- **Animations:** the 23 that `body.qc` reads by number when a model has
  no `.animinfo` (death, draw, crouching, idle, jump, pain, shoot, taunt,
  running in every direction, dead), each taken from an action of the
  library (`SCENES` in the script; the names are those of Quaternius'
  Universal Animation Library). Backward runs play an action reversed.
- **Weapon sockets:** joints `bip01 r hand` and `bip01 l hand`, where the
  game attaches weapons, are added under `hand_r` and `hand_l`. The game
  points a weapon along its joint's X axis with no offset, so each socket
  is turned to face forward, Z up, in the first idle frame; it then
  follows the hand.
- **Limits:** joint scales are dropped (DarkPlaces ignores them), each
  vertex keeps its 4 strongest joints, and the bounds are the rest pose's,
  a fifth wider, for every frame.

Tested with Quaternius' Universal Base Characters and Universal Animation
Library, both CC0 1.0. Converted models are not kept in Git: rebuild them
from the packs.
