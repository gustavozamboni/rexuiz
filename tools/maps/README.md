# Generated maps

Maps written by a script rather than drawn in an editor, so that their
shapes keep real proportions. Each `NAME.py` writes a Quake 3 `.map`, and
`NAME.mapinfo` describes it to the game.

| Map | What it is |
| --- | --- |
| `bocachica` | A launch pad by the sea: a launch tower with its two "chopstick" arms and the ship arm, a ship stacked on its super heavy booster on the launch mount, a tank farm, a high bay. Deathmatch and team deathmatch, about 10 players. |

## Build

```sh
tools/maps/build.sh bocachica ~/.rexuiz/data
```

This writes `~/.rexuiz/data/map-bocachica.pk3` (the BSP, the mapinfo and the
`.map` source), playable on the Rust and the DarkPlaces engines. It needs:

- `python3`;
- `q3map2` (`Q3MAP2`, default `~/Bureau/rexradiant/q3map2.x86_64`, from
  rexradiant);
- the game data (`REXUIZ`, default `~/Rexuiz`, the folder holding `data/`).

The build runs in a temporary folder; nothing is written to the sources.
Lighting uses `-fast -samples 2 -filter`: about 10 seconds.

## Check

The viewer's ignored tests take any map:

```sh
TRIGGER_MAP=bocachica cargo test -p rexuiz-viewer --release any_maps_triggers -- --ignored --nocapture
LIFT_MAP=bocachica cargo test -p rexuiz-viewer --release any_maps_lifts -- --ignored --nocapture
```

They drop a player on every jump pad and teleporter, and ride every lift.

## Bocachica's layout

1 metre is 32 units. The stack is about 124 m (3970 units); the tower is
146 m.

- From the pad, two jump pads (south east and north east) throw you onto
  the launch mount's table.
- In the tower, the south west elevator goes to the chopsticks' deck. The
  north west one goes to the roof (rail gun). A jump pad between them leads
  to the ship arm's deck (mega health).
- From the chopsticks' deck, walk out on the arms around the booster
  (rocket launcher).

Plats travel their own height less 8 units, as in Quake. The game reads a
plat's `height` key only when the server sets
`sv_gameplayfix_useheightforplat`, so the elevators are tall columns.
No logos or marks of any company are drawn.
