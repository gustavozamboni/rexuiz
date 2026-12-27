# Generated maps

Maps written by a script rather than drawn in an editor, so that their
shapes keep real proportions. Each `NAME.py` writes a Quake 3 `.map`, and
`NAME.mapinfo` describes it to the game.

| Map | What it is |
| --- | --- |
| `bocachica` | A launch pad by the sea: a launch tower with its two "chopstick" arms and the ship arm, a ship stacked on its super heavy booster on the launch mount, a tank farm, a high bay, a crawler crane, floodlights, cars to drive. Deathmatch and team deathmatch, about 10 players. Rust client only. |

The scripts of a map:

- `NAME.py` writes the `.map`;
- `NAME_assets.py` (optional) makes its textures, sky box and shaders;
- `vehicles.py` makes the car models, for maps placing `vehicle_car`;
- `NAME.mapinfo` describes the map to the game.

## Build

```sh
tools/maps/build.sh bocachica ~/.rexuiz/data
```

This writes `~/.rexuiz/data/map-bocachica.pk3`: the BSP, the mapinfo, the
`.map` source, and the textures, sky, shader and models made for it. It
needs:

- `python3`;
- `q3map2` (`Q3MAP2`, default `~/Bureau/rexradiant/q3map2.x86_64`, from
  rexradiant);
- the game data (`REXUIZ`, default `~/Rexuiz`, the folder holding `data/`);
- Pillow and numpy for Python, and `curl`: the photographs are downloaded
  once into `~/.cache/rexuiz-maps`.

The build runs in a temporary folder; nothing is written to the sources.
Lighting uses `-fast -samples 2 -filter -bounce 1`: about 35 seconds in
all.

## Sources

Everything in the pk3 is made by the scripts or is CC0 (public domain):

- textures from [ambientCG](https://ambientcg.com): Metal009 (the stack's
  stainless steel, with weld seams drawn on), Concrete034, Ground054,
  Asphalt031, Metal011, Metal051A, CorrugatedSteel005, MetalPlates006,
  Metal027;
- the sky from [Poly Haven](https://polyhaven.com): "Kloofendal 43d Clear
  (Pure Sky)" by Greg Zaal, cut into a sky box turned so that its sun
  matches the map's sunlight (yaw 235, 43 degrees high);
- the heat shield's hexagonal tiles, the cars and their textures are drawn
  by the scripts.

No logos or marks of any company are drawn.

## Rust client only

A map whose worldspawn sets `"rust_client_only" "1"` (Boca Chica does) is
for the Rust client. On the Rust server, a client that has not said it is
one (`clientversion rexuiz-rs...`) four seconds after it begins is told, in
the console and on screen, where to get it; eight seconds later it is
disconnected. Bots are not checked. DarkPlaces servers ignore the key.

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
- Four cars (`vehicle_car`): two pickups on the way in and by the road, two
  crossovers by the high bay. Touch one to get in; the use or hook key gets
  you out.

Plats travel their own height less 8 units, as in Quake. The game reads a
plat's `height` key only when the server sets
`sv_gameplayfix_useheightforplat`, so the elevators are tall columns.

The cars use the game's `vehicle_car` with their own body (`model`) and
wheel (`weaponmodel`). The body's tags `wheel_f_l`, `wheel_f_r`,
`wheel_b_l` and `wheel_b_r` hold the wheels; its collision box is the
game's (180 by 180 units) whatever the model. The car needs the `car_v1`
DLC (its sounds), which the server offers.
