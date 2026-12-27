#!/usr/bin/env python3
"""Boca Chica: a launch pad map for Rexuiz, written as a Quake 3 `.map`.

    python3 tools/maps/bocachica.py OUT.map

The map is generated rather than drawn so that its shapes keep their real
proportions. Scale: 32 Quake units a metre (a player is 72 units).

- A launch mount: a table about 20 m up on six legs, a flame deflector
  plate under it.
- On it, a super heavy booster (9 m wide, 72 m tall: grid fins, chines,
  engines under the table, the hot staging ring) and its ship (52 m: nose
  cone, forward and aft flaps, the black heat shield tiles on one side),
  about 124 m of stack.
- The launch tower (about 146 m, a lattice of girders between four
  columns) with its carriage, the two "chopstick" arms around the
  booster and the ship's quick disconnect arm.
- A concrete pad with hazard edges, a tank farm, a high bay building, a
  road, the beach and the sea, under a desert sky with its sun.

Play: two elevators in the tower (to the chopsticks deck, then to the
roof), jump pads onto the launch mount and up to the ship arm's level,
weapons, items and spawn points on every level. No logos or marks of any
company are drawn.

Brushes are convex solids given by their planes; a plane is written as
three points (p0, p1, p2) whose normal, (p0 - p1) x (p2 - p1), points out
of the brush, as Quake 3 maps have it.
"""

import math
import sys

M = 32  # units a metre

# Textures (the game's own, see `scripts/*.shader`).
STEEL = "cmp1-dm8/e8metal01"         # the stainless steel of the stack
TILES = "e7/e7brnmetal"              # the heat shield, engines, columns
GIRDER = "e8/e8xgirder"              # the tower's lattice (see-through)
GRATE = "e7/e7wgrate"                # the hot staging ring's vents
CONCRETE = "desertfactory_stone/concrete02"
CONCRETE_DARK = "desertfactory_stone/concrete03"
WARNING = "desertfactory_stone/concrete_warning"
SAND = "desertfactory_stone/sand01"
RUST = "desertfactory_metal/metal05"
ROOF = "desertfactory_metal/metal04"
WATER = "stralenex1/stralenex5_water"
SKY = "desertfactory_shaders/sky"
CAULK = "common/caulk"
TRIGGER = "common/trigger"


def sub(a, b):
    return [a[i] - b[i] for i in range(3)]


def add(a, b):
    return [a[i] + b[i] for i in range(3)]


def scale(a, s):
    return [x * s for x in a]


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def dot(a, b):
    return sum(a[i] * b[i] for i in range(3))


def unit(a):
    length = math.sqrt(dot(a, a))
    return [x / length for x in a]


def fmt(v):
    return " ".join(("%.3f" % x).rstrip("0").rstrip(".") for x in v)


class Plane:
    """A brush side: outward `normal`, a `point` on it, its texture."""

    def __init__(self, normal, point, texture):
        self.normal, self.point, self.texture = unit(normal), point, texture

    def text(self):
        n = self.normal
        # Two directions along the plane with u x v = n.
        helper = [0, 0, 1] if abs(n[2]) < 0.9 else [1, 0, 0]
        u = unit(cross(helper, n))
        v = cross(n, u)
        p1 = self.point
        p0 = add(p1, scale(u, 256))
        p2 = add(p1, scale(v, 256))
        assert dot(cross(sub(p0, p1), sub(p2, p1)), n) > 0
        return "( %s ) ( %s ) ( %s ) %s 0 0 0 0.5 0.5 0 0 0" % (fmt(p0), fmt(p1), fmt(p2), self.texture)


class Map:
    def __init__(self):
        self.world = []      # brushes: lists of planes
        self.entities = []   # (keys, brushes)

    def brush(self, planes, entity=None):
        (entity if entity is not None else self.world).append(planes)

    def box(self, lo, hi, texture, entity=None, top=None, sides=None, bottom=None):
        """An axis-aligned box; `top`, `sides` and `bottom` override the
        texture of those faces."""
        self.brush([
            Plane([0, 0, 1], [lo[0], lo[1], hi[2]], top or texture),
            Plane([0, 0, -1], [lo[0], lo[1], lo[2]], bottom or texture),
            Plane([1, 0, 0], [hi[0], lo[1], lo[2]], sides or texture),
            Plane([-1, 0, 0], [lo[0], lo[1], lo[2]], sides or texture),
            Plane([0, 1, 0], [lo[0], hi[1], lo[2]], sides or texture),
            Plane([0, -1, 0], [lo[0], lo[1], lo[2]], sides or texture),
        ], entity)

    def prism(self, centre, radius, z0, z1, texture, sides=24, radius_top=None, side_texture=None, cap=None):
        """A vertical prism of `sides` faces about `centre` (x, y), from z0
        to z1, its radius going from `radius` to `radius_top` (a frustum);
        `side_texture(angle)` may give a face its own texture."""
        radius_top = radius if radius_top is None else radius_top
        planes = [Plane([0, 0, 1], [centre[0], centre[1], z1], cap or texture), Plane([0, 0, -1], [centre[0], centre[1], z0], cap or texture)]
        # Faces touch the circle at their middle: a slope for a frustum.
        slope = (radius - radius_top) / (z1 - z0)
        for i in range(sides):
            a = 2 * math.pi * (i + 0.5) / sides
            direction = [math.cos(a), math.sin(a), 0]
            normal = [direction[0], direction[1], slope]
            point = [centre[0] + direction[0] * radius, centre[1] + direction[1] * radius, z0]
            planes.append(Plane(normal, point, side_texture(a) if side_texture else texture))
        self.brush(planes)

    def slab(self, lo, hi, z0, z1, holes, texture, top=None):
        """A horizontal slab over the rectangle lo-hi (x, y) less the
        rectangular `holes`, cut into boxes along the holes' edges."""
        xs = sorted({lo[0], hi[0]} | {v for h in holes for v in (h[0][0], h[1][0]) if lo[0] < v < hi[0]})
        ys = sorted({lo[1], hi[1]} | {v for h in holes for v in (h[0][1], h[1][1]) if lo[1] < v < hi[1]})
        for i in range(len(xs) - 1):
            for j in range(len(ys) - 1):
                cx, cy = (xs[i] + xs[i + 1]) / 2, (ys[j] + ys[j + 1]) / 2
                if not any(h[0][0] <= cx <= h[1][0] and h[0][1] <= cy <= h[1][1] for h in holes):
                    self.box([xs[i], ys[j], z0], [xs[i + 1], ys[j + 1], z1], texture, top=top)

    def entity(self, keys, brushes=None):
        self.entities.append((keys, brushes))
        return brushes

    def write(self, out):
        out.write("// Generated by tools/maps/bocachica.py: edit the script, not this file.\n")
        out.write("// entity 0\n{\n")
        for k, v in WORLDSPAWN.items():
            out.write('"%s" "%s"\n' % (k, v))
        for b in self.world:
            out.write("{\n" + "".join(p.text() + "\n" for p in b) + "}\n")
        out.write("}\n")
        for i, (keys, brushes) in enumerate(self.entities):
            out.write("// entity %d\n{\n" % (i + 1))
            for k, v in keys.items():
                out.write('"%s" "%s"\n' % (k, v))
            for b in brushes or []:
                out.write("{\n" + "".join(p.text() + "\n" for p in b) + "}\n")
            out.write("}\n")


WORLDSPAWN = {
    "classname": "worldspawn",
    "message": "Boca Chica",
    "author": "rexuiz-rs",
    # Large outdoor surfaces: coarser lightmaps.
    "_lightmapscale": "2",
    # The sun comes from the sky shader; this keeps the shaded sides of
    # the steel from going black.
    "_ambient": "40",
}

# Layout (units).
GROUND = 0
PAD_TOP = 8
SEA_X = 5600
WORLD_LO = [-5120, -5120, -512]
WORLD_HI = [9728, 5120, 5760]

TABLE_Z0, TABLE_Z1 = 20 * M - 64, 20 * M        # the launch mount's table
R = 4.5 * M                                     # the stack's radius
BOOSTER_Z0 = TABLE_Z1
BOOSTER_Z1 = BOOSTER_Z0 + 72 * M
RING_Z1 = BOOSTER_Z1 + 3 * M                    # the hot staging ring
SHIP_Z0 = RING_Z1
SHIP_BODY_Z1 = SHIP_Z0 + 37 * M
SHIP_Z1 = SHIP_Z0 + 52 * M

TOWER = (-1056, 0)                              # the tower's centre
TOWER_HALF = 8 * M                              # 16 m wide (12 m real: room for two shafts)
TOWER_TOP = 146 * M
COLUMN = 64
ARMS_Z1 = BOOSTER_Z1 - 4 * M                    # the chopsticks' top: their deck
ARMS_Z0 = ARMS_Z1 - 96
QD_Z1 = SHIP_Z0 + 12 * M                        # the ship arm's walkway
# The ship arm's deck starts here: east enough that the jump pad's arc
# (apex 200 over the landing) is above it when it gets there.
QD_DECK_X = -940
TOWER_EAST = TOWER[0] + TOWER_HALF


def ground(m):
    """Sand, the pad, the road, the beach and the sea; the sky around."""
    lo, hi = WORLD_LO, WORLD_HI
    # Sand to the beach, then a slope down to the sea bed.
    m.box([lo[0], lo[1], -64], [SEA_X - 800, hi[1], GROUND], SAND, bottom=CAULK)
    m.brush([
        Plane([0, 0, -1], [0, 0, -64], CAULK),
        Plane([-1, 0, 0], [SEA_X - 800, 0, 0], CAULK),
        Plane([0, 1, 0], [0, hi[1], 0], CAULK),
        Plane([0, -1, 0], [0, lo[1], 0], CAULK),
        Plane([1, 0, 0], [SEA_X + 400, 0, 0], CAULK),
        # The beach: down 320 units over 1200.
        Plane([320, 0, 1200], [SEA_X - 800, 0, GROUND], SAND),
    ])
    m.box([SEA_X + 400, lo[1], -384], [hi[0], hi[1], -320], SAND, bottom=CAULK)
    # The sea, swimmable, up to just under the beach's top.
    m.box([SEA_X - 400, lo[1], -320], [hi[0], hi[1], -96], WATER)
    # The pad and its hazard edge.
    m.box([-1600, -1600, GROUND], [1600, 1600, PAD_TOP], CONCRETE, bottom=CAULK)
    for lo2, hi2 in [([-1700, -1700], [1700, -1600]), ([-1700, 1600], [1700, 1700]), ([-1700, -1600], [-1600, 1600]), ([1600, -1600], [1700, 1600])]:
        m.box([lo2[0], lo2[1], GROUND], [hi2[0], hi2[1], PAD_TOP], WARNING, bottom=CAULK)
    # The road along the site.
    m.box([lo[0], 2600, GROUND], [SEA_X - 900, 3000, 4], CONCRETE_DARK, bottom=CAULK)
    # The sky: a hollow box.
    t = 64
    for a, b in [
        ([lo[0] - t, lo[1] - t, hi[2]], [hi[0] + t, hi[1] + t, hi[2] + t]),
        ([lo[0] - t, lo[1] - t, lo[2] - t], [hi[0] + t, hi[1] + t, lo[2]]),
        ([lo[0] - t, lo[1] - t, lo[2]], [lo[0], hi[1] + t, hi[2]]),
        ([hi[0], lo[1] - t, lo[2]], [hi[0] + t, hi[1] + t, hi[2]]),
        ([lo[0], lo[1] - t, lo[2]], [hi[0], lo[1], hi[2]]),
        ([lo[0], hi[1], lo[2]], [hi[0], hi[1] + t, hi[2]]),
    ]:
        m.box(a, b, SKY)


def launch_mount(m):
    """The table on six legs, the flame deflector, the engines under it."""
    half = 16 * M
    hole = R + 16
    # The table, around the booster's base.
    for a, b in [((-half, -half), (half, -hole)), ((-half, hole), (half, half)), ((-half, -hole), (-hole, hole)), ((hole, -hole), (half, hole))]:
        m.box([a[0], a[1], TABLE_Z0], [b[0], b[1], TABLE_Z1], TILES, top=CONCRETE_DARK)
    for i in range(6):
        a = 2 * math.pi * i / 6 + math.pi / 6
        x, y = math.cos(a) * (half - 96), math.sin(a) * (half - 96)
        m.box([x - 64, y - 64, PAD_TOP], [x + 64, y + 64, TABLE_Z0], CONCRETE_DARK)
    # The flame deflector: a steel plate under the engines.
    m.box([-12 * M, -12 * M, PAD_TOP], [12 * M, 12 * M, PAD_TOP + 24], RUST)
    # The engines: 33 under the booster, in rings of 3, 10 and 20.
    m.prism((0, 0), R - 8, BOOSTER_Z0 - 48, BOOSTER_Z0, TILES)
    rings = [(3, 0.9 * M), (10, 2.3 * M), (20, 3.8 * M)]
    for count, radius in rings:
        for i in range(count):
            a = 2 * math.pi * i / count
            x, y = math.cos(a) * radius, math.sin(a) * radius
            m.prism((x, y), 0.55 * M, BOOSTER_Z0 - 48 - 80, BOOSTER_Z0 - 48, TILES, sides=8, radius_top=0.35 * M)


def booster(m):
    m.prism((0, 0), R, BOOSTER_Z0, BOOSTER_Z1, STEEL)
    # The chines: two strakes along the lower half.
    for y in (-1, 1):
        m.box([-24, min(y * (R - 12), y * (R + 24)), BOOSTER_Z0 + 2 * M], [24, max(y * (R - 12), y * (R + 24)), BOOSTER_Z0 + 40 * M], STEEL)
    # Four grid fins near the top, just above the chopsticks, which catch
    # the booster under them.
    fin_z = ARMS_Z1 + 2 * M
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        out = [R - 12, R + 3 * M]
        if dx:
            xs = sorted(v * dx for v in out)
            m.box([xs[0], -64, fin_z], [xs[1], 64, fin_z + 16], GRATE)
        else:
            ys = sorted(v * dy for v in out)
            m.box([-64, ys[0], fin_z], [64, ys[1], fin_z + 16], GRATE)
    # The hot staging ring.
    m.prism((0, 0), R, BOOSTER_Z1, RING_Z1, GRATE)


def ship(m):
    # The heat shield faces the sea (+x): its tiles on that half.
    shield = lambda a: TILES if math.cos(a) > 0.05 else STEEL
    m.prism((0, 0), R, SHIP_Z0, SHIP_BODY_Z1, STEEL, side_texture=shield)
    # The nose: frustums to a rounded tip.
    steps = 6
    for i in range(steps):
        z0 = SHIP_BODY_Z1 + (SHIP_Z1 - SHIP_BODY_Z1) * i / steps
        z1 = SHIP_BODY_Z1 + (SHIP_Z1 - SHIP_BODY_Z1) * (i + 1) / steps
        r0 = R * math.cos(math.pi / 2 * i / steps) ** 0.6
        r1 = max(R * math.cos(math.pi / 2 * (i + 1) / steps) ** 0.6, 12)
        m.prism((0, 0), r0, z0, z1, STEEL, radius_top=r1, side_texture=shield)
    # Flaps at the shield's edges (+y and -y): forward on the nose, aft
    # at the base, black like the tiles.
    for y in (-1, 1):
        m.box([R * 0.15, min(y * (R - 20), y * (R + 4 * M)), SHIP_BODY_Z1 + 1 * M], [R * 0.15 + 24, max(y * (R - 20), y * (R + 4 * M)), SHIP_BODY_Z1 + 7 * M], TILES)
        m.box([R * 0.1, min(y * (R - 20), y * (R + 6 * M)), SHIP_Z0 + 1 * M], [R * 0.1 + 32, max(y * (R - 20), y * (R + 6 * M)), SHIP_Z0 + 11 * M], TILES)


def tower(m):
    x0, x1 = TOWER[0] - TOWER_HALF, TOWER[0] + TOWER_HALF
    y0, y1 = TOWER[1] - TOWER_HALF, TOWER[1] + TOWER_HALF
    # The four columns.
    for x in (x0, x1 - COLUMN):
        for y in (y0, y1 - COLUMN):
            m.box([x, y, PAD_TOP], [x + COLUMN, y + COLUMN, TOWER_TOP], TILES)
    # The lattice on each face, open at the bottom (the way in) and, on
    # the rocket's side, at the chopsticks' deck and the ship arm.
    thick = 16
    door = PAD_TOP + 256
    openings_east = [(ARMS_Z1, ARMS_Z1 + 256), (QD_Z1, QD_Z1 + 256)]
    def face(lo, hi, openings=()):
        z = door
        for a, b in sorted(openings) + [(TOWER_TOP, TOWER_TOP)]:
            if a > z:
                m.box([lo[0], lo[1], z], [hi[0], hi[1], a], GIRDER)
            z = b
    face([x0 + COLUMN, y0, 0], [x1 - COLUMN, y0 + thick, 0])
    face([x0 + COLUMN, y1 - thick, 0], [x1 - COLUMN, y1, 0])
    face([x0, y0 + COLUMN, 0], [x0 + thick, y1 - COLUMN, 0])
    face([x1 - thick, y0 + COLUMN, 0], [x1, y1 - COLUMN, 0], openings_east)
    # Decks: the chopsticks' (open over the first elevator's shaft and
    # where the second waits), the ship arm's (its east part, over the
    # jump pad's landing), the roof (open over the second shaft).
    size = 144
    shaft1 = ((x0 + COLUMN, y0 + COLUMN), (x0 + COLUMN + size, y0 + COLUMN + size))
    shaft2 = ((x0 + COLUMN, y1 - COLUMN - size), (x0 + COLUMN + size, y1 - COLUMN))
    deck = ARMS_Z1
    inside = ([x0 + thick, y0 + thick], [x1 - thick, y1 - thick])
    m.slab(inside[0], inside[1], deck - 16, deck, [shaft1, shaft2], TILES, top=GRATE)
    m.slab([QD_DECK_X, y0 + thick], inside[1], QD_Z1 - 16, QD_Z1, [], TILES, top=GRATE)
    m.slab([x0, y0], [x1, y1], TOWER_TOP, TOWER_TOP + 32, [shaft2], TILES, top=GRATE)
    # Railing on the roof and the lightning mast.
    m.box([TOWER[0] - 16, TOWER[1] - 16, TOWER_TOP + 32], [TOWER[0] + 16, TOWER[1] + 16, TOWER_TOP + 12 * M], TILES)
    # Elevators: plats drawn raised. A plat travels its own height less
    # 8 units (the game reads its "height" key only when the server sets
    # sv_gameplayfix_useheightforplat), so each is a column as tall as its
    # ride: down, its top is flush with the floor it waits at.
    for (lo, hi), z_low, z_high in [(shaft1, PAD_TOP, deck), (shaft2, deck, TOWER_TOP + 32)]:
        plat = m.entity({"classname": "func_plat", "speed": "500"}, [])
        m.box([lo[0] + 4, lo[1] + 4, z_low - 8], [hi[0] - 4, hi[1] - 4, z_high], TILES, entity=plat, top=GRATE)
    # The carriage around the tower, and the arms on its rocket side.
    c = 48
    m.box([x0 - c, y0 - c, ARMS_Z0], [x1 + c, y0, ARMS_Z1], TILES)
    m.box([x0 - c, y1, ARMS_Z0], [x1 + c, y1 + c, ARMS_Z1], TILES)
    m.box([x0 - c, y0, ARMS_Z0], [x0, y1, ARMS_Z1], TILES)
    m.box([x1, y0, ARMS_Z0 - 64], [x1 + c, y1, ARMS_Z1], TILES, top=GRATE)
    # The chopsticks: from the carriage's corners past the booster.
    for y in (-1, 1):
        inner = R + 48
        a = [x1 + c, y * inner]
        b = [R + 160, y * inner]
        m.box([a[0], min(y * inner, y * (inner + 64)), ARMS_Z0], [b[0], max(y * inner, y * (inner + 64)), ARMS_Z1], TILES, top=GRATE)
        # From the carriage to the arm's root.
        m.box([x1 + c - 8, min(y * (TOWER_HALF + c), y * inner), ARMS_Z0], [x1 + c + 160, max(y * (TOWER_HALF + c), y * inner), ARMS_Z1], TILES, top=GRATE)
        # Catch pins' rails, inside the arm.
        m.box([-R, min(y * (inner - 24), y * inner), ARMS_Z1 - 64], [R, max(y * (inner - 24), y * inner), ARMS_Z1 - 32], STEEL)
    # The ship arm: a walkway to a hood against the ship.
    m.box([x1, -64, QD_Z1 - 48], [-R - 24, 64, QD_Z1], TILES, top=GRATE)
    m.box([-R - 96, -128, QD_Z1], [-R - 8, 128, QD_Z1 + 160], RUST)


def tank_farm(m):
    for (x, y), r, h in [((1900, -1300), 160, 900), ((2300, -1300), 160, 900), ((2700, -1300), 160, 900), ((1900, -1800), 220, 1300), ((2500, -1900), 260, 1500)]:
        m.prism((x, y), r, GROUND, GROUND + h, STEEL, sides=16, cap=RUST)
    # Pipes to the mount.
    m.box([600, -1400, PAD_TOP], [1900, -1340, PAD_TOP + 60], RUST)
    m.box([540, -1400, PAD_TOP], [600, -560, PAD_TOP + 60], RUST)


def high_bay(m):
    """A tall assembly building north west: cover, and a roof to reach."""
    x0, y0, x1, y1, z = -4200, 1700, -2600, 2400, 70 * M
    m.box([x0, y0, GROUND], [x1, y0 + 32, z], ROOF)
    m.box([x0, y1 - 32, GROUND], [x1, y1, z], ROOF)
    m.box([x0, y0, GROUND], [x0 + 32, y1, z], ROOF)
    m.box([x1 - 32, y0, PAD_TOP + 960], [x1, y1, z], ROOF)  # its door
    m.box([x0, y0, z], [x1, y1, z + 32], ROOF)
    m.box([x0 + 32, y0 + 32, GROUND], [x1 - 32, y1 - 32, PAD_TOP], CONCRETE, bottom=CAULK)


def jump_pad(m, at, size, target, height=128):
    """A trigger_push on the ground at `at` landing at `target`."""
    name = "pad%d" % len(m.entities)
    pad = m.entity({"classname": "trigger_push", "target": name, "height": str(height)}, [])
    m.box([at[0] - size, at[1] - size, at[2]], [at[0] + size, at[1] + size, at[2] + 32], TRIGGER, entity=pad)
    m.box([at[0] - size, at[1] - size, at[2] - 8], [at[0] + size, at[1] + size, at[2] + 4], WARNING)
    m.entity({"classname": "target_position", "targetname": name, "origin": fmt(target)})


def gameplay(m):
    # Onto the launch mount's table from the pad, two sides.
    for y in (-1, 1):
        jump_pad(m, [700, y * 1100, PAD_TOP + 4], 64, [0, y * 420, TABLE_Z1 + 40])
    # From the chopsticks' deck up to the ship arm's deck.
    # (between the two elevator shafts, west of that deck).
    jump_pad(m, [-1050, 0, ARMS_Z1 + 4], 44, [-870, 0, QD_Z1 + 40], 200)
    # Spawns: the pad, the tank farm, the high bay, the tower's foot, the
    # mount, the beach.
    spawns = [(-600, -1300, 0), (-600, 1300, 90), (1300, 0, 180), (900, -900, 135), (2200, -800, 90), (-3400, 2050, 0), (-1056, -400, 90), (0, 600, 270), (4200, 0, 180), (-2400, -1600, 45)]
    for x, y, yaw in spawns:
        z = TABLE_Z1 + 40 if (x, y) == (0, 600) else PAD_TOP + 40
        m.entity({"classname": "info_player_deathmatch", "origin": fmt([x, y, z]), "angle": str(yaw)})
    items = [
        ("weapon_rocketlauncher", [0, -(R + 80), ARMS_Z1 + 32]),   # on a chopstick
        ("weapon_nex", [TOWER[0] + 100, -100, TOWER_TOP + 64]),    # the roof
        ("item_health_mega", [-880, 120, QD_Z1 + 32]),             # the ship arm's deck
        ("weapon_electro", [0, -420, TABLE_Z1 + 32]),
        ("weapon_crylink", [0, 420, TABLE_Z1 + 32]),
        ("weapon_grenadelauncher", [2300, -1050, PAD_TOP + 32]),
        ("weapon_hagar", [-3400, 2050, PAD_TOP + 32]),
        ("weapon_uzi", [-600, 0, PAD_TOP + 32]),
        ("item_armor_large", [-3400, 1850, PAD_TOP + 32]),
        ("item_armor_medium", [-900, -150, ARMS_Z1 + 32]),
        ("item_health_medium", [1200, 1200, PAD_TOP + 32]),
        ("item_health_medium", [1200, -1200, PAD_TOP + 32]),
        ("item_health_medium", [4300, 600, PAD_TOP + 32]),
        ("item_rockets", [R + 120, 200, ARMS_Z1 + 32]),
        ("item_rockets", [-800, 900, PAD_TOP + 32]),
        ("item_cells", [0, -600, TABLE_Z1 + 32]),
        ("item_cells", [2000, -700, PAD_TOP + 32]),
        ("item_bullets", [-800, -900, PAD_TOP + 32]),
        ("item_shells", [900, 900, PAD_TOP + 32]),
    ]
    for classname, origin in items:
        m.entity({"classname": classname, "origin": fmt(origin)})
    for x in range(-1400, 1600, 700):
        for y in (-1500, 1500):
            m.entity({"classname": "item_armor_small", "origin": fmt([x, y, PAD_TOP + 24])})
    # Pad lights for the night side of the tower and the mount.
    for origin, light in [([0, 0, TABLE_Z0 - 64], 900), ([TOWER[0], 0, 200], 600), ([TOWER[0], 0, ARMS_Z1 + 120], 700), ([TOWER[0] + 100, 0, QD_Z1 + 120], 600), ([TOWER[0], 0, TOWER_TOP + 120], 600), ([-3400, 2050, 400], 900)]:
        m.entity({"classname": "light", "origin": fmt(origin), "light": str(light), "_color": "1 0.95 0.85"})


def build():
    m = Map()
    ground(m)
    launch_mount(m)
    booster(m)
    ship(m)
    tower(m)
    tank_farm(m)
    high_bay(m)
    gameplay(m)
    return m


if __name__ == "__main__":
    with open(sys.argv[1] if len(sys.argv) > 1 else "bocachica.map", "w") as out:
        build().write(out)
