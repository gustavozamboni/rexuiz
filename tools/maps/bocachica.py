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
- Details: raceways along the stack, the booster's skirt and quick
  disconnect, braced legs and a staircase on the mount, the hoist house
  and railings on the tower, propellant lines on sleepers, floodlights
  that light the pad, lightning masts, a crawler crane, containers and
  road barriers.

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

# Textures: the map's own (tools/maps/bocachica_assets.py makes them from
# CC0 photographs) and a few of the game's.
STEEL = "bocachica/steel"            # the stainless steel of the stack
TILES = "bocachica/tiles"            # the ship's heat shield
DARK = "bocachica/dark"              # engines, the launch mount's steel
TOWER_STEEL = "bocachica/tower"      # the tower's beams and arms
DECK = "bocachica/deck"              # walkways and decks
CONCRETE = "bocachica/concrete"
SAND = "bocachica/sand"
ASPHALT = "bocachica/asphalt"
TANK = "bocachica/tank"
CLADDING = "bocachica/cladding"      # the high bay's walls
SKY = "bocachica/sky"
YELLOW = "bocachica/yellow"          # the crawler crane's paint
LAMP = "bocachica/lamp"              # floodlights: they light the map
CONTAINERS = ["bocachica/container_red", "bocachica/container_blue", "bocachica/container_white"]
WARNING = "desertfactory_stone/concrete_warning"
WATER = "stralenex1/stralenex5_water"
CAULK = "common/caulk"
CLIP = "common/clip"
TRIGGER = "common/trigger"

# Texture scale (units a texel): sizes as in life, at 32 units a metre.
# 1024 texels of steel cover 4 m: a weld ring every 2 m; a heat shield
# tile is about 33 cm.
SCALES = {YELLOW: 0.25, LAMP: 1.0, **{c: 0.25 for c in CONTAINERS}, STEEL: 0.125, TILES: 0.125, CONCRETE: 0.25, SAND: 0.25, ASPHALT: 0.25, TOWER_STEEL: 0.125, TANK: 0.25, CLADDING: 0.125, DECK: 0.125, DARK: 0.125}

# Brush contents: detail brushes do not cut the world into the BSP's
# visibility cells (q3map2's C_DETAIL).
DETAIL = 0x8000000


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

    def __init__(self, normal, point, texture, contents=0):
        self.normal, self.point, self.texture, self.contents = unit(normal), point, texture, contents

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
        s = SCALES.get(self.texture, 0.5)
        return "( %s ) ( %s ) ( %s ) %s 0 0 0 %g %g %d 0 0" % (fmt(p0), fmt(p1), fmt(p2), self.texture, s, s, self.contents)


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

    def cylinder(self, p0, p1, radius, texture, sides=16, cap=None, detail=True, phase=0.5):
        """A cylinder of `sides` faces along any axis, from p0 to p1."""
        d = unit(sub(p1, p0))
        helper = [0, 0, 1] if abs(d[2]) < 0.9 else [1, 0, 0]
        u = unit(cross(helper, d))
        v = cross(d, u)
        c = DETAIL if detail else 0
        planes = [Plane(d, p1, cap or texture, c), Plane(scale(d, -1), p0, cap or texture, c)]
        for i in range(sides):
            a = 2 * math.pi * (i + phase) / sides
            n = add(scale(u, math.cos(a)), scale(v, math.sin(a)))
            planes.append(Plane(n, add(p0, scale(n, radius)), texture, c))
        self.brush(planes)

    def beam(self, p0, p1, size, texture, detail=True):
        """A square beam `size` thick from p0 to p1, its sides facing the
        horizontal and the most vertical directions across it."""
        self.cylinder(p0, p1, size / 2, texture, sides=4, detail=detail, phase=0)

    def plate(self, x0, x1, outline, texture):
        """A flat convex plate from x0 to x1, its outline the points (y, z)
        in order around it, either way."""
        cy = sum(p[0] for p in outline) / len(outline)
        cz = sum(p[1] for p in outline) / len(outline)
        planes = [Plane([1, 0, 0], [x1, cy, cz], texture, DETAIL), Plane([-1, 0, 0], [x0, cy, cz], texture, DETAIL)]
        for a, b in zip(outline, outline[1:] + outline[:1]):
            n = [0, b[1] - a[1], a[0] - b[0]]
            if n[1] * (a[0] - cy) + n[2] * (a[1] - cz) < 0:
                n = scale(n, -1)
            planes.append(Plane(n, [x0, a[0], a[1]], texture, DETAIL))
        self.brush(planes)

    def prism(self, centre, radius, z0, z1, texture, sides=48, radius_top=None, side_texture=None, cap=None):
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
    # Drawn for the Rust client: the Rust server sends other clients away
    # with a message saying where to get it.
    "rust_client_only": "1",
    # Large outdoor surfaces: coarser lightmaps.
    "_lightmapscale": "2",
    # The sun and the sky's light come from the sky shader; a little
    # ambient keeps the deepest shade from being black.
    "_ambient": "6",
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
    # Low dunes along the beach and inland.
    for x, y, w, h in [(4300, -3600, 900, 48), (4500, 3400, 700, 40), (-4200, -3800, 1200, 56), (3600, 1800, 500, 32)]:
        m.brush([
            Plane([0, 0, -1], [x, y, GROUND - 1], CAULK),
            Plane([h, 0, w], [x + w, y, GROUND], SAND), Plane([-h, 0, w], [x - w, y, GROUND], SAND),
            Plane([0, h, w], [x, y + w, GROUND], SAND), Plane([0, -h, w], [x, y - w, GROUND], SAND),
        ])
    # The pad and its hazard edge.
    m.box([-1600, -1600, GROUND], [1600, 1600, PAD_TOP], CONCRETE, bottom=CAULK)
    for lo2, hi2 in [([-1700, -1700], [1700, -1600]), ([-1700, 1600], [1700, 1700]), ([-1700, -1600], [-1600, 1600]), ([1600, -1600], [1700, 1600])]:
        m.box([lo2[0], lo2[1], GROUND], [hi2[0], hi2[1], PAD_TOP], WARNING, bottom=CAULK)
    # The road along the site, and the way in to the pad.
    m.box([lo[0], 2600, GROUND], [SEA_X - 900, 3000, 4], ASPHALT, bottom=CAULK)
    m.box([-400, 1700, GROUND], [400, 2600, 4], ASPHALT, bottom=CAULK)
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
    """The table on six legs, the water cooled steel plate, the engines."""
    half = 16 * M
    hole = R + 16
    # The table around the booster's base, a ring of clamps inside.
    for a, b in [((-half, -half), (half, -hole)), ((-half, hole), (half, half)), ((-half, -hole), (-hole, hole)), ((hole, -hole), (half, hole))]:
        m.box([a[0], a[1], TABLE_Z0], [b[0], b[1], TABLE_Z1], DARK, top=DECK)
    for i in range(20):
        a = 2 * math.pi * (i + 0.5) / 20
        c = [math.cos(a) * (R + 40), math.sin(a) * (R + 40)]
        m.box([c[0] - 14, c[1] - 14, TABLE_Z1], [c[0] + 14, c[1] + 14, TABLE_Z1 + 40], DARK)
    # Six legs of concrete, braced.
    for i in range(6):
        a = 2 * math.pi * i / 6 + math.pi / 6
        x, y = math.cos(a) * (half - 96), math.sin(a) * (half - 96)
        m.box([x - 64, y - 64, PAD_TOP], [x + 64, y + 64, TABLE_Z0], CONCRETE)
    # The steel plate under the engines.
    m.box([-12 * M, -12 * M, PAD_TOP], [12 * M, 12 * M, PAD_TOP + 24], DARK)
    # The engines: 33 under the booster, in rings of 3, 10 and 20, their
    # bells under a thrust plate.
    m.prism((0, 0), R - 8, BOOSTER_Z0 - 48, BOOSTER_Z0, DARK, sides=32)
    rings = [(3, 0.9 * M), (10, 2.3 * M), (20, 3.8 * M)]
    for count, radius in rings:
        for i in range(count):
            a = 2 * math.pi * i / count
            x, y = math.cos(a) * radius, math.sin(a) * radius
            m.prism((x, y), 0.6 * M, BOOSTER_Z0 - 48 - 96, BOOSTER_Z0 - 48, DARK, sides=12, radius_top=0.3 * M)


def booster(m):
    m.prism((0, 0), R, BOOSTER_Z0, BOOSTER_Z1, STEEL)
    # The chines: two strakes along the lower half.
    for y in (-1, 1):
        m.box([-24, min(y * (R - 12), y * (R + 24)), BOOSTER_Z0 + 2 * M], [24, max(y * (R - 12), y * (R + 24)), BOOSTER_Z0 + 40 * M], STEEL)
    # Four grid fins, just above the chopsticks that catch the booster
    # under them: each a frame of bars.
    fin_z = ARMS_Z1 + 2 * M
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        side = [-dy, dx]
        for k in range(-2, 3):
            # Bars out from the hull, and across.
            o = [side[0] * k * 30, side[1] * k * 30]
            m.beam([dx * (R - 8) + o[0], dy * (R - 8) + o[1], fin_z], [dx * (R + 4 * M) + o[0], dy * (R + 4 * M) + o[1], fin_z], 8, TOWER_STEEL)
        for k in range(0, 5):
            r = R + k * M
            m.beam([dx * r - side[0] * 64, dy * r - side[1] * 64, fin_z], [dx * r + side[0] * 64, dy * r + side[1] * 64, fin_z], 8, TOWER_STEEL)
    # The hot staging ring: vents between posts.
    m.prism((0, 0), R - 24, BOOSTER_Z1, RING_Z1, DARK, sides=32)
    for i in range(24):
        a = 2 * math.pi * i / 24
        m.beam([math.cos(a) * (R - 8), math.sin(a) * (R - 8), BOOSTER_Z1], [math.cos(a) * (R - 8), math.sin(a) * (R - 8), RING_Z1], 16, STEEL)


def ship(m):
    # The heat shield faces the sea (+x): its tiles on that half, and over
    # the nose's sea side.
    shield = lambda a: TILES if math.cos(a) > -0.05 else STEEL
    m.prism((0, 0), R, SHIP_Z0, SHIP_BODY_Z1, STEEL, side_texture=shield)
    # The nose: an ogive of frustums to a rounded tip.
    steps = 10
    for i in range(steps):
        z0 = SHIP_BODY_Z1 + (SHIP_Z1 - SHIP_BODY_Z1) * i / steps
        z1 = SHIP_BODY_Z1 + (SHIP_Z1 - SHIP_BODY_Z1) * (i + 1) / steps
        r0 = R * math.cos(math.pi / 2 * i / steps) ** 0.5
        r1 = max(R * math.cos(math.pi / 2 * (i + 1) / steps) ** 0.5, 16)
        m.prism((0, 0), r0, z0, z1, STEEL, radius_top=r1, side_texture=shield, sides=32)
    # Flaps at the shield's edges (+y and -y), tiled: hinged along the
    # hull, their leading edge swept back to a shorter tip, its corner cut.
    # The forward ones follow the nose as it narrows.
    for y in (-1, 1):
        z = SHIP_BODY_Z1
        fwd = [(R * 0.55, z + 7 * M), (R - 40, z + 0.5 * M), (R + 3 * M, z + 1 * M), (R + 3 * M, z + 3 * M), (R + 2.3 * M, z + 4 * M)]
        z = SHIP_Z0
        aft = [(R - 20, z + 11 * M), (R - 20, z + 1 * M), (R + 5 * M, z + 1 * M), (R + 5 * M, z + 5.5 * M), (R + 4 * M, z + 6.5 * M)]
        for outline, thick in ((fwd, 20), (aft, 28)):
            m.plate(R * 0.1, R * 0.1 + thick, [(y * a, b) for a, b in outline], TILES)


def tower(m):
    x0, x1 = TOWER[0] - TOWER_HALF, TOWER[0] + TOWER_HALF
    y0, y1 = TOWER[1] - TOWER_HALF, TOWER[1] + TOWER_HALF
    # The four columns.
    for x in (x0, x1 - COLUMN):
        for y in (y0, y1 - COLUMN):
            m.box([x, y, PAD_TOP], [x + COLUMN, y + COLUMN, TOWER_TOP], TOWER_STEEL)
    # A truss on each face: a beam across every 6 m and an X in each bay.
    # Player clip in its plane keeps players in (and bots), not shots;
    # it is open at the bottom (the way in) and, on the rocket's side, at
    # the chopsticks' deck and the ship arm.
    bay = 6 * M
    door = PAD_TOP + 256
    openings_east = [(ARMS_Z1, ARMS_Z1 + 256), (QD_Z1, QD_Z1 + 256)]
    c = COLUMN / 2
    corners = [(x0 + c, y0 + c), (x1 - c, y0 + c), (x1 - c, y1 - c), (x0 + c, y1 - c)]
    faces = [(corners[0], corners[1], ()), (corners[1], corners[2], openings_east), (corners[2], corners[3], ()), (corners[3], corners[0], ())]
    for a, b, openings in faces:
        z = door
        while z + bay <= TOWER_TOP:
            blocked = any(o0 - bay < z < o1 for o0, o1 in openings)
            m.beam([a[0], a[1], z], [b[0], b[1], z], 24, TOWER_STEEL)
            if not blocked:
                m.beam([a[0], a[1], z], [b[0], b[1], z + bay], 16, TOWER_STEEL)
                m.beam([b[0], b[1], z], [a[0], a[1], z + bay], 16, TOWER_STEEL)
            z += bay
        # The clip, 8 units thick in the face's plane.
        n = unit([b[1] - a[1], a[0] - b[0], 0])
        lo_xy = [min(a[0], b[0]) - abs(n[0]) * 4, min(a[1], b[1]) - abs(n[1]) * 4]
        hi_xy = [max(a[0], b[0]) + abs(n[0]) * 4, max(a[1], b[1]) + abs(n[1]) * 4]
        z = door
        for o0, o1 in sorted(openings) + [(TOWER_TOP, TOWER_TOP)]:
            if o0 > z:
                m.box([lo_xy[0], lo_xy[1], z], [hi_xy[0], hi_xy[1], o0], CLIP)
            z = o1
    # Decks: the chopsticks' (open over the first elevator's shaft and
    # where the second waits), the ship arm's (its east part, over the
    # jump pad's landing), the roof (open over the second shaft).
    thick = 16
    size = 144
    shaft1 = ((x0 + COLUMN, y0 + COLUMN), (x0 + COLUMN + size, y0 + COLUMN + size))
    shaft2 = ((x0 + COLUMN, y1 - COLUMN - size), (x0 + COLUMN + size, y1 - COLUMN))
    deck = ARMS_Z1
    inside = ([x0 + thick, y0 + thick], [x1 - thick, y1 - thick])
    m.slab(inside[0], inside[1], deck - 16, deck, [shaft1, shaft2], TOWER_STEEL, top=DECK)
    m.slab([QD_DECK_X, y0 + thick], inside[1], QD_Z1 - 16, QD_Z1, [], TOWER_STEEL, top=DECK)
    m.slab([x0, y0], [x1, y1], TOWER_TOP, TOWER_TOP + 32, [shaft2], TOWER_STEEL, top=DECK)
    # The lightning mast on the roof.
    m.beam([TOWER[0] + 120, TOWER[1] - 120, TOWER_TOP + 32], [TOWER[0] + 120, TOWER[1] - 120, TOWER_TOP + 14 * M], 20, TOWER_STEEL)
    # Elevators: plats drawn raised. A plat travels its own height less
    # 8 units (the game reads its "height" key only when the server sets
    # sv_gameplayfix_useheightforplat), so each is a column as tall as its
    # ride: down, its top is flush with the floor it waits at.
    for (lo, hi), z_low, z_high in [(shaft1, PAD_TOP, deck), (shaft2, deck, TOWER_TOP + 32)]:
        plat = m.entity({"classname": "func_plat", "speed": "500"}, [])
        m.box([lo[0] + 4, lo[1] + 4, z_low - 8], [hi[0] - 4, hi[1] - 4, z_high], TOWER_STEEL, entity=plat, top=DECK)
    # The carriage around the tower, and the arms on its rocket side.
    c = 48
    m.box([x0 - c, y0 - c, ARMS_Z0], [x1 + c, y0, ARMS_Z1], TOWER_STEEL)
    m.box([x0 - c, y1, ARMS_Z0], [x1 + c, y1 + c, ARMS_Z1], TOWER_STEEL)
    m.box([x0 - c, y0, ARMS_Z0], [x0, y1, ARMS_Z1], TOWER_STEEL)
    m.box([x1, y0, ARMS_Z0 - 64], [x1 + c, y1, ARMS_Z1], TOWER_STEEL, top=DECK)
    # The chopsticks: trusses from the carriage's corners past the
    # booster, a walkway on top.
    for y in (-1, 1):
        inner = R + 48
        ya, yb = sorted([y * inner, y * (inner + 64)])
        m.box([x1 + c, ya, ARMS_Z1 - 16], [R + 160, yb, ARMS_Z1], TOWER_STEEL, top=DECK)
        m.box([x1 + c, ya, ARMS_Z0], [R + 160, yb, ARMS_Z0 + 16], TOWER_STEEL)
        x = x1 + c
        while x + 64 <= R + 160:
            for yy in (ya + 6, yb - 6):
                m.beam([x, yy, ARMS_Z0 + 16], [x + 64, yy, ARMS_Z1 - 16], 10, TOWER_STEEL)
            x += 64
        # From the carriage to the arm's root.
        m.box([x1 + c - 8, min(y * (TOWER_HALF + c), y * inner), ARMS_Z0], [x1 + c + 160, max(y * (TOWER_HALF + c), y * inner), ARMS_Z1], TOWER_STEEL, top=DECK)
        # The catch rails, inside the arm.
        m.box([-R, min(y * (inner - 24), y * inner), ARMS_Z1 - 64], [R, max(y * (inner - 24), y * inner), ARMS_Z1 - 32], STEEL)
    # The ship arm: a walkway to a hood against the ship.
    m.box([x1, -64, QD_Z1 - 48], [-R - 24, 64, QD_Z1], TOWER_STEEL, top=DECK)
    m.box([-R - 96, -128, QD_Z1], [-R - 8, 128, QD_Z1 + 160], DARK)


def tank_farm(m):
    """Upright tanks, and horizontal ones on saddles."""
    for (x, y), r, h in [((1900, -1300), 160, 900), ((2300, -1300), 160, 900), ((2700, -1300), 160, 900), ((1900, -1800), 220, 1300), ((2500, -1900), 260, 1500)]:
        m.prism((x, y), r, GROUND, GROUND + h, TANK, sides=24)
    for y in (-2400, -2700, -3000):
        m.cylinder([1700, y, 140], [2900, y, 140], 110, TANK, sides=20)
        for x in (1800, 2800):
            m.box([x - 40, y - 90, GROUND], [x + 40, y + 90, 80], CONCRETE)


def high_bay(m):
    """A tall assembly building north west: cover, and a roof to reach."""
    x0, y0, x1, y1, z = -4200, 1700, -2600, 2400, 70 * M
    m.box([x0, y0, GROUND], [x1, y0 + 32, z], CLADDING)
    m.box([x0, y1 - 32, GROUND], [x1, y1, z], CLADDING)
    m.box([x0, y0, GROUND], [x0 + 32, y1, z], CLADDING)
    m.box([x1 - 32, y0, PAD_TOP + 960], [x1, y1, z], CLADDING)  # its door
    m.box([x0, y0, z], [x1, y1, z + 32], CLADDING)
    m.box([x0 + 32, y0 + 32, GROUND], [x1 - 32, y1 - 32, PAD_TOP], CONCRETE, bottom=CAULK)


def stack_details(m):
    """Raceways (the cable and pipe conduits along the hull), the
    booster's aft skirt, its quick disconnect on the launch mount."""
    # The booster's raceway, on the tower's side.
    m.box([-R - 18, -22, BOOSTER_Z0 + 96], [-R + 4, 22, BOOSTER_Z1 - 96], STEEL)
    # The aft skirt, a little wider, over the engines.
    m.prism((0, 0), R + 6, BOOSTER_Z0, BOOSTER_Z0 + 96, STEEL, radius_top=R)
    # The ship's two raceways, either side of the heat shield's edge.
    for y in (-1, 1):
        a = math.radians(180 - y * 60)
        c = [math.cos(a) * (R + 4), math.sin(a) * (R + 4)]
        m.box([c[0] - 10, c[1] - 10, SHIP_Z0 + 64], [c[0] + 10, c[1] + 10, SHIP_BODY_Z1 + 2 * M], STEEL)
    # The booster quick disconnect: a hood on the table, against the
    # skirt on the tower's side.
    m.box([-R - 140, -64, TABLE_Z1], [-R - 12, 64, TABLE_Z1 + 112], DARK)
    m.box([-R - 220, -40, TABLE_Z1], [-R - 140, 40, TABLE_Z1 + 64], DARK)


def mount_details(m):
    """The launch mount's legs braced, and a staircase up from the pad."""
    half = 16 * M
    legs = []
    for i in range(6):
        a = 2 * math.pi * i / 6 + math.pi / 6
        legs.append([math.cos(a) * (half - 96), math.sin(a) * (half - 96)])
    for i in range(6):
        p, q = legs[i], legs[(i + 1) % 6]
        # A ring beam half way up.
        m.beam([p[0], p[1], 320], [q[0], q[1], 320], 24, TOWER_STEEL)
        # X braces on the faces away from the sea (no jump pad goes
        # through them).
        if p[0] + q[0] < -100:
            m.beam([p[0], p[1], PAD_TOP + 40], [q[0], q[1], TABLE_Z0 - 20], 16, TOWER_STEEL)
            m.beam([q[0], q[1], PAD_TOP + 40], [p[0], p[1], TABLE_Z0 - 20], 16, TOWER_STEEL)
    # The staircase: 39 steps of 16 by 25 from the pad, north to the
    # table's south edge, a rail either side.
    x0, x1 = -300, -204
    steps = 39
    for i in range(steps):
        y = -half - (steps - i) * 25
        m.box([x0, y, PAD_TOP + 16 * i], [x1, y + 25, PAD_TOP + 16 * (i + 1)], TOWER_STEEL, top=DECK)
    # The stringers under the steps.
    for x in (x0, x1 - 8):
        m.brush([Plane([1, 0, 0], [x + 8, 0, 0], TOWER_STEEL, DETAIL), Plane([-1, 0, 0], [x, 0, 0], TOWER_STEEL, DETAIL),
                 Plane([0, -16, 25], [x, -half - steps * 25, PAD_TOP], TOWER_STEEL, DETAIL),
                 Plane([0, 16, -25], [x, -half - steps * 25 + 25, PAD_TOP - 24], TOWER_STEEL, DETAIL),
                 Plane([0, 0, -1], [x, 0, PAD_TOP], TOWER_STEEL, DETAIL), Plane([0, 1, 0], [x, -half, 0], TOWER_STEEL, DETAIL)])
    for x in (x0 - 6, x1 + 6):
        m.beam([x, -half - steps * 25, PAD_TOP + 56], [x, -half, PAD_TOP + 16 * steps + 48], 6, TOWER_STEEL)
        for k in range(0, steps, 6):
            y = -half - (steps - k) * 25 + 12
            m.beam([x, y, PAD_TOP + 16 * k], [x, y, PAD_TOP + 16 * (k + 1) + 48], 6, TOWER_STEEL)


def tower_details(m):
    """The hoist house and cables of the carriage, railings."""
    x0, x1 = TOWER[0] - TOWER_HALF, TOWER[0] + TOWER_HALF
    y0, y1 = TOWER[1] - TOWER_HALF, TOWER[1] + TOWER_HALF
    roof = TOWER_TOP + 32
    # The hoist house, its two cable drums inside under an open side.
    m.box([x0 + 24, y0 + 24, roof], [x0 + 320, y0 + 40, roof + 192], DARK)
    m.box([x0 + 24, y0 + 216, roof], [x0 + 320, y0 + 232, roof + 192], DARK)
    m.box([x0 + 24, y0 + 24, roof + 192], [x0 + 320, y0 + 232, roof + 208], DARK)
    for y in (y0 + 80, y0 + 176):
        m.cylinder([x0 + 60, y, roof + 70], [x0 + 300, y, roof + 70], 40, YELLOW, sides=12)
    # The cables down to the carriage, on the rocket's side.
    for y in (-150, 150):
        m.beam([x1 + 24, y, ARMS_Z1], [x1 + 24, y, roof], 6, DARK)
    # Railings round the roof and along the chopsticks' outer edges.
    rail = 44
    for a, b in [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))]:
        m.beam([a[0], a[1], roof + rail], [b[0], b[1], roof + rail], 6, TOWER_STEEL)
        for t in range(0, 5):
            px, py = a[0] + (b[0] - a[0]) * t / 4, a[1] + (b[1] - a[1]) * t / 4
            m.beam([px, py, roof], [px, py, roof + rail], 6, TOWER_STEEL)
    for y in (-1, 1):
        yy = y * (R + 48 + 64 - 3)
        m.beam([x1 + 48, yy, ARMS_Z1 + rail], [R + 160, yy, ARMS_Z1 + rail], 6, TOWER_STEEL)
        for x in range(int(x1 + 48), int(R + 160) + 1, 160):
            m.beam([x, yy, ARMS_Z1], [x, yy, ARMS_Z1 + rail], 6, TOWER_STEEL)
    # The ship arm's truss under its walkway.
    for y in (-56, 56):
        m.beam([x1, y, QD_Z1 - 200], [-R - 40, y, QD_Z1 - 60], 12, TOWER_STEEL)
        x = x1
        while x + 96 <= -R - 40:
            z = QD_Z1 - 200 + 140 * (x - x1) / (-R - 40 - x1)
            m.beam([x, y, z], [x + 96, y, QD_Z1 - 48], 8, TOWER_STEEL)
            x += 96


def site(m):
    """Pipes on sleepers, floodlights, lightning masts, the crawler
    crane, containers, barriers along the road."""
    # The propellant lines from the tank farm to the mount, on sleepers.
    for a, b in [([600, -1370], [1900, -1370]), ([570, -1400], [570, -560])]:
        for dy in (-34, 34):
            off = [0, dy] if a[1] == b[1] else [dy, 0]
            m.cylinder([a[0] + off[0], a[1] + off[1], PAD_TOP + 40], [b[0] + off[0], b[1] + off[1], PAD_TOP + 40], 24, TANK)
        n = int(math.hypot(b[0] - a[0], b[1] - a[1]) // 192)
        for k in range(n + 1):
            px, py = a[0] + (b[0] - a[0]) * k / n, a[1] + (b[1] - a[1]) * k / n
            m.box([px - 16, py - 72, PAD_TOP], [px + 16, py + 72, PAD_TOP + 16], CONCRETE) if a[1] == b[1] else m.box([px - 72, py - 16, PAD_TOP], [px + 72, py + 16, PAD_TOP + 16], CONCRETE)
    m.cylinder([570, -560, PAD_TOP + 12], [570, -560, TABLE_Z0], 28, TANK)
    # Floodlight poles round the pad, their lamps aimed at the stack.
    for x, y in [(-1900, -1900), (-1900, 1900), (1900, 1900), (1250, -2350)]:
        top = 30 * M
        m.beam([x, y, GROUND], [x, y, top], 32, TOWER_STEEL)
        d = unit([-x, -y, 0])
        for k in (-1, 1):
            side = [-d[1] * k * 70, d[0] * k * 70]
            c = [x + side[0] + d[0] * 30, y + side[1] + d[1] * 30, top - 40]
            m.cylinder(c, [c[0] + d[0] * 24, c[1] + d[1] * 24, c[2] - 6], 46, DARK, sides=4, cap=LAMP, phase=0)
    # Lightning masts: tall three-legged trusses.
    for x, y in [(-2700, 900), (1500, 2150), (2600, 600)]:
        h, w = 70 * M, 40
        legs = [[x + w * math.cos(a), y + w * math.sin(a)] for a in (0, 2.094, 4.189)]
        for p in legs:
            m.beam([p[0], p[1], GROUND], [p[0], p[1], h], 8, TOWER_STEEL)
        for z in range(96, h, 160):
            for i in range(3):
                p, q = legs[i], legs[(i + 1) % 3]
                m.beam([p[0], p[1], z], [q[0], q[1], z], 6, TOWER_STEEL)
        m.beam([x, y, h], [x, y, h + 8 * M], 6, TOWER_STEEL)
    crane(m, (-2300, -1000))
    # Shipping containers south of the high bay, two stacked.
    for (x, y, z, k) in [(-4050, 1300, 0, 0), (-3800, 1300, 0, 1), (-3800, 1300, 83, 2), (-3550, 1300, 0, 2), (-4050, 1050, 0, 1)]:
        m.box([x - 96, y - 39, GROUND + z], [x + 96, y + 39, GROUND + z + 83], CONTAINERS[k])
    # Concrete barriers along the road, gaps to cross.
    for x in range(-3800, 4400, 400):
        if abs(x) < 500:
            continue
        m.box([x, 2556, GROUND], [x + 300, 2588, GROUND + 32], CONCRETE)


def crane(m, at):
    """A crawler crane: tracks, the turntable and its cab, a counterweight,
    a lattice boom leaning towards the tower and its hook."""
    x, y = at
    for dy in (-120, 120):
        m.box([x - 220, y + dy - 40, GROUND], [x + 220, y + dy + 40, GROUND + 80], DARK)
    m.box([x - 120, y - 110, GROUND + 80], [x + 130, y + 110, GROUND + 230], YELLOW)
    m.box([x + 90, y - 120, GROUND + 110], [x + 150, y - 50, GROUND + 250], DARK)
    m.box([x - 200, y - 100, GROUND + 100], [x - 110, y + 100, GROUND + 300], DARK)
    base = [x + 100, y, GROUND + 240]
    target = [TOWER[0] - 250, TOWER[1] - 300, 4300]
    d = unit(sub(target, base))
    length = 2600
    helper = [0, 0, 1]
    u = unit(cross(helper, d))
    v = cross(d, u)
    corners = [add(scale(u, a * 28), scale(v, b * 28)) for a, b in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    for c in corners:
        m.beam(add(base, c), add(add(base, scale(d, length)), c), 10, YELLOW)
    for t in range(96, length, 128):
        p = add(base, scale(d, t))
        for i in range(4):
            m.beam(add(p, corners[i]), add(p, corners[(i + 1) % 4]), 6, YELLOW)
        q = add(base, scale(d, t + 128 if t + 128 < length else t))
        m.beam(add(p, corners[0]), add(q, corners[2]), 5, YELLOW)
    tip = add(base, scale(d, length))
    m.box([tip[0] - 40, tip[1] - 40, tip[2] - 40], [tip[0] + 40, tip[1] + 40, tip[2] + 30], YELLOW)
    m.beam([tip[0], tip[1], tip[2] - 40], [tip[0], tip[1], 900], 4, DARK)
    m.box([tip[0] - 24, tip[1] - 24, 840], [tip[0] + 24, tip[1] + 24, 900], YELLOW)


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
    # Cars to drive (`vehicle_car`, models from tools/maps/vehicles.py):
    # on the road and the way in, clear of walls by their 180 unit box.
    for model, origin, yaw in [("pickup", [-150, 2250, PAD_TOP + 16], 270), ("crossover", [250, 2800, PAD_TOP + 16], 0), ("pickup", [-2300, 2800, PAD_TOP + 16], 180), ("crossover", [-2400, 1300, PAD_TOP + 16], 90)]:
        m.entity({"classname": "vehicle_car", "model": "models/bocachica/%s.md3" % model, "weaponmodel": "models/bocachica/wheel.md3", "origin": fmt(origin), "angle": str(yaw)})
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
    stack_details(m)
    mount_details(m)
    tower_details(m)
    site(m)
    gameplay(m)
    return m


if __name__ == "__main__":
    with open(sys.argv[1] if len(sys.argv) > 1 else "bocachica.map", "w") as out:
        build().write(out)
