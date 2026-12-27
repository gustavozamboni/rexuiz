#!/usr/bin/env python3
"""Drivable cars for the Boca Chica map: MD3 models for `vehicle_car`.

    python3 tools/maps/vehicles.py GAME_DIR

Writes into GAME_DIR:

- models/bocachica/pickup.md3: an angular electric pickup in bare
  stainless steel, a single slanted roof line from the nose to the tail;
- models/bocachica/crossover.md3: a rounded white electric crossover;
- models/bocachica/wheel.md3: their wheel (a tyre with rounded
  shoulders, the rim set in, five spokes);
- on both: wheel arches with dark wells, door gaps and handles, wing
  mirrors, sills and bumpers in black trim;
- textures/bocachica/car_*.jpg: paint, glass, lights, tyre and cover,
  drawn here.

No logo or name of a maker is drawn.

The game's car (`vehicle_car`, qcsrc/server/vehicle/car.qc) draws the
body's model, and a wheel model at each of the tags `wheel_f_l`,
`wheel_f_r`, `wheel_b_l` and `wheel_b_r`. It turns a wheel about its own y
axis (pitch) to roll it and about z to steer. Its collision box is
(-90 -90 5) to (90 90 105) whatever the model. Models face +x; their origin
is on the ground. The tags' axes copy the stock car's, whose right wheels
are turned over.

Needs python3 with Pillow and numpy.
"""

import math
import os
import struct
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

# About 0.9 m across at 36 units a metre; its centre at its radius, so
# it stands on the ground.
WHEEL_RADIUS = 17.0
WHEEL_HALF_WIDTH = 8.0
WHEEL_Z = 17.0

# The stock car's tag axes (rows: forward, left, up of the tag).
TAG_AXES = {
    "wheel_f_l": ((-1, 0, 0), (0, 1, 0), (0, 0, -1)),
    "wheel_f_r": ((-1, 0, 0), (0, -1, 0), (0, 0, 1)),
    "wheel_b_r": ((0, 0, 1), (0, -1, 0), (1, 0, 0)),
    "wheel_b_l": ((0, 0, 1), (0, 1, 0), (-1, 0, 0)),
}


class Mesh:
    """Triangles grouped by shader, each corner with its own normal and
    texture coordinates."""

    def __init__(self):
        self.surfaces = {}  # shader -> list of (xyz, normal, st)

    def triangle(self, shader, corners):
        self.surfaces.setdefault(shader, []).extend(corners)

    def quad(self, shader, a, b, c, d, uv=None, normal=None):
        """A flat facet a-b-c-d, counter-clockwise seen from outside;
        texture coordinates projected along its main axis unless given."""
        a, b, c, d = (np.array(p, dtype=float) for p in (a, b, c, d))
        n = normal if normal is not None else np.cross(b - a, c - a) + np.cross(c - a, d - a)
        length = np.linalg.norm(n)
        if length < 1e-9:
            return
        n = n / length
        if uv is None:
            uv = [project(p, n) for p in (a, b, c, d)]
        corners = list(zip((a, b, c, d), [n] * 4, uv))
        self.triangle(shader, [corners[0], corners[1], corners[2]])
        self.triangle(shader, [corners[0], corners[2], corners[3]])


def project(p, n, size=64.0):
    """Texture coordinates of a point on a facet: the axial projection
    Quake 3 uses for brushes, `size` units a texture."""
    axis = int(np.argmax(np.abs(n)))
    if axis == 0:
        return (p[1] / size, -p[2] / size)
    if axis == 1:
        return (p[0] / size, -p[2] / size)
    return (p[0] / size, -p[1] / size)


def lofted_body(mesh, stations, shader_for):
    """A body lofted through cross-sections. `stations`: (x, [(y, z)...])
    with the same number of points each, a closed loop from the bottom
    centre going up the left side (+y) and down the right side; the
    sections are joined facet by facet, and the ends capped.
    `shader_for(x, y, z, normal)` picks each facet's shader."""
    for (xa, sa), (xb, sb) in zip(stations, stations[1:]):
        n = len(sa)
        for i in range(n):
            j = (i + 1) % n
            # From the front (xa > xb) to the back: outward winding.
            a = (xa, *sa[i])
            b = (xb, *sb[i])
            c = (xb, *sb[j])
            d = (xa, *sa[j])
            centre = np.mean([a, b, c, d], axis=0)
            normal = np.cross(np.array(b) - a, np.array(c) - a) + np.cross(np.array(c) - a, np.array(d) - a)
            if np.linalg.norm(normal) < 1e-9:
                continue
            mesh.quad(shader_for(*centre, normal / np.linalg.norm(normal)), a, b, c, d)
    for x, section, front in ((stations[0][0], stations[0][1], True), (stations[-1][0], stations[-1][1], False)):
        centre = np.mean(section, axis=0)
        n = len(section)
        for i in range(n):
            j = (i + 1) % n
            p = [(x, *section[i]), (x, *section[j]), (x, *centre)]
            if not front:
                p = p[::-1]
            normal = np.array([1.0 if front else -1.0, 0, 0])
            shader = shader_for(x, centre[0], centre[1], normal)
            corners = [(np.array(q, dtype=float), normal, project(np.array(q, dtype=float), normal)) for q in p]
            mesh.triangle(shader, corners)


def section(half_bottom, z_bottom, half_belt, z_belt, half_top, z_top):
    """A cross-section: a flat floor, sides up to the belt line, then in
    to the roof. Closed loop starting at the bottom centre."""
    return [
        (0, z_bottom),
        (half_bottom, z_bottom),
        (half_belt, z_belt),
        (half_top, z_top),
        (0, z_top),
        (-half_top, z_top),
        (-half_belt, z_belt),
        (-half_bottom, z_bottom),
    ]


def rounded_section(half_bottom, z_bottom, half_belt, z_belt, half_top, z_top):
    """[`section`] with its corners rounded: the sill, a bulge along the
    side, the shoulder at the roof."""
    left = [
        (half_bottom - 5, z_bottom),
        (half_bottom, z_bottom + 4),
        ((half_bottom + half_belt) / 2 + 1, (z_bottom + z_belt) / 2),
        (half_belt, z_belt),
        (half_top + 3, z_top - 4),
        (half_top - 4, z_top),
    ]
    return [(0, z_bottom)] + left + [(0, z_top)] + [(-y, z) for y, z in reversed(left)]


T = "textures/bocachica/"


def box(mesh, shader, lo, hi):
    """A closed box."""
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    mesh.quad(shader, (x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1))
    mesh.quad(shader, (x0, y1, z0), (x0, y0, z0), (x0, y0, z1), (x0, y1, z1))
    mesh.quad(shader, (x0, y1, z0), (x0, y1, z1), (x1, y1, z1), (x1, y1, z0))
    mesh.quad(shader, (x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1))
    mesh.quad(shader, (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1))
    mesh.quad(shader, (x0, y0, z0), (x0, y1, z0), (x1, y1, z0), (x1, y0, z0))


def arch(mesh, x, y, outward, radius, segments=10, flare=3.0, band=5.0):
    """A wheel arch on the side at `y` (`outward` +1 left, -1 right), round
    the wheel centred at x, WHEEL_Z: a dark well behind the wheel and a
    trim band round it, standing out `flare`."""
    yo = y + outward * flare
    for i in range(segments):
        a0, a1 = math.pi * i / segments, math.pi * (i + 1) / segments
        p = lambda a, r, yy: (x + r * math.cos(a), yy, WHEEL_Z + r * math.sin(a))
        # The well: a half disc on the body's side.
        tri = [p(a0, radius, y + outward * 0.5), p(a1, radius, y + outward * 0.5), (x, y + outward * 0.5, WHEEL_Z)]
        if outward < 0:
            tri = tri[::-1]
        n = np.array((0, outward, 0.0))
        mesh.triangle(T + "car_black", [(np.array(q, float), n, project(np.array(q, float), n)) for q in tri])
        # The trim: its face, and its outer edge back to the body.
        q = [p(a0, radius, yo), p(a1, radius, yo), p(a1, radius + band, yo), p(a0, radius + band, yo)]
        mesh.quad(T + "car_trim", *(q if outward > 0 else q[::-1]))
        e = [p(a0, radius + band, yo), p(a1, radius + band, yo), p(a1, radius + band, y - outward * 2), p(a0, radius + band, y - outward * 2)]
        mesh.quad(T + "car_trim", *(e if outward > 0 else e[::-1]))
        e = [p(a1, radius, yo), p(a0, radius, yo), p(a0, radius, y - outward * 2), p(a1, radius, y - outward * 2)]
        mesh.quad(T + "car_trim", *(e if outward > 0 else e[::-1]))


def seam(mesh, x, y_of_z, z0, z1, outward):
    """A door's gap: a dark line down the side at x, following the side's
    `y_of_z`, just off the paint."""
    for za, zb in zip(np.linspace(z0, z1, 4)[:-1], np.linspace(z0, z1, 4)[1:]):
        ya, yb = y_of_z(za) + outward * 0.3, y_of_z(zb) + outward * 0.3
        q = [(x - 0.6, ya, za), (x + 0.6, ya, za), (x + 0.6, yb, zb), (x - 0.6, yb, zb)]
        mesh.quad(T + "car_black", *(q if outward < 0 else q[::-1]))


def mirror(mesh, x, y, z, outward, shader):
    """A wing mirror on its arm."""
    box(mesh, T + "car_trim", (x - 2, min(y, y + outward * 5), z - 1), (x + 2, max(y, y + outward * 5), z + 1))
    yy = y + outward * 5
    box(mesh, shader, (x - 3, min(yy, yy + outward * 8), z - 3), (x + 2, max(yy, yy + outward * 8), z + 3))
    mesh.quad(T + "car_glass", *[(x - 3.1, yy + outward * a, z + b) for a, b in ((1, -2.5), (7, -2.5), (7, 2.5), (1, 2.5))][:: (1 if outward < 0 else -1)])


def side_details(mesh, front, back, side_y, sill, belt, half_bottom, half_belt, doors, handle_z, paint, bumper_half, nose_x, tail_x, mirror_at):
    """What both cars have: arches, door gaps and handles, mirrors, a
    dark sill, bumpers."""
    y_of_z = lambda z: half_bottom + (half_belt - half_bottom) * (z - sill) / (belt - sill)
    for outward in (1, -1):
        for x in (front, back):
            arch(mesh, x, outward * side_y, outward, WHEEL_RADIUS + 2, band=3.5)
        for x in doors:
            seam(mesh, x, lambda z: outward * y_of_z(z), sill + 6, belt - 1, outward)
        for x in doors[1:]:
            hx, hy = x + 10, outward * (y_of_z(handle_z) + 0.5)
            box(mesh, T + "car_trim", (hx - 5, min(hy, hy + outward), handle_z - 1), (hx + 5, max(hy, hy + outward), handle_z + 1))
        mirror(mesh, mirror_at[0], outward * mirror_at[1], mirror_at[2], outward, paint)
    # Black sill and bumpers.
    box(mesh, T + "car_trim", (back + 30, -half_bottom - 1, sill - 2), (front - 30, half_bottom + 1, sill + 3))
    box(mesh, T + "car_trim", (nose_x - 6, -bumper_half, sill - 2), (nose_x + 1.5, bumper_half, sill + 8))
    box(mesh, T + "car_trim", (tail_x - 1.5, -bumper_half, sill - 2), (tail_x + 6, bumper_half, sill + 8))


def pickup():
    """The angular pickup: about 5.9 m by 2.4 m at 36 units a metre, a
    roof line rising straight from the nose to the top of the windscreen
    and falling straight to the tailgate."""
    mesh = Mesh()
    nose, apex, tail = (106, 40), (-4, 74), (-106, 50)

    def top(x):
        (xa, za), (xb, zb) = (nose, apex) if x >= apex[0] else (apex, tail)
        return za + (zb - za) * (x - xa) / (xb - xa)

    stations = []
    for x in (106, 70, 40, 12, -4, -30, -60, -106):
        half_top = 30 if -40 < x < 50 else 36
        belt = min(top(x) - 4, 46)
        stations.append((x, section(36, 12, 40, belt, half_top, top(x))))

    def shader(x, y, z, n):
        # Windscreen and side windows: the facets above the belt line
        # along the cabin; the rest is steel.
        if -44 < x < 56 and z > 50 and abs(n[0]) < 0.99:
            return "textures/bocachica/car_glass"
        return "textures/bocachica/car_steel"

    lofted_body(mesh, stations, shader)
    # A light bar across the nose, a red one across the tailgate.
    mesh.quad("textures/bocachica/car_light", (106.4, -36, 38), (106.4, 36, 38), (106.4, 36, 34), (106.4, -36, 34), uv=[(0, 0), (1, 0), (1, 1), (0, 1)], normal=(1, 0, 0))
    mesh.quad("textures/bocachica/car_tail", (-106.4, 36, 48), (-106.4, -36, 48), (-106.4, -36, 44), (-106.4, 36, 44), uv=[(0, 0), (1, 0), (1, 1), (0, 1)], normal=(-1, 0, 0))
    side_details(mesh, 68, -66, 40, 12, 46, 36, 40, (56, 8, -44), 42, T + "car_steel", 36, 106, -106, (50, 38, 52))
    # The bed's cover: its seams across, and a step in the tailgate.
    for x in (-62, -84):
        z = top(x) + 0.3
        mesh.quad(T + "car_black", (x - 0.6, -34, z), (x + 0.6, -34, z), (x + 0.6, 34, z), (x - 0.6, 34, z))
    # The windscreen's wiper.
    box(mesh, T + "car_trim", (40, -24, top(40) + 0.2), (42, 20, top(40) + 1.4))
    return mesh, 68, -66


def crossover():
    """The rounded crossover: about 4.75 m by 1.95 m, a curved roof,
    glass from the windscreen to the tailgate."""
    mesh = Mesh()
    length = 172
    stations = []
    for k in range(13):
        t = k / 12
        x = length / 2 - t * length
        # Bonnet low at the front, the roof's arc, a short tail.
        roof = 30 + 32 * math.sin(math.pi * min(1, max(0, (t - 0.05) / 0.9))) ** 0.7
        roof = max(roof, 36)
        nose_round = math.sin(math.pi * min(t, 1 - t) / 0.12 / 2) if min(t, 1 - t) < 0.12 else 1
        half = 34 * (0.85 + 0.15 * nose_round)
        belt = min(roof - 2, 40)
        stations.append((x, rounded_section(half - 2, 10, half, belt, half - 8, roof)))

    def shader(x, y, z, n):
        if -70 < x < 50 and z > 41 and abs(n[0]) < 0.99:
            return "textures/bocachica/car_glass"
        return "textures/bocachica/car_white"

    lofted_body(mesh, stations, shader)
    # Two slim headlights at the nose's corners, a red bar across the
    # tail, wrapping round.
    for y in (-1, 1):
        q = [(86.4, y * 14, 35), (86.4, y * 26, 35), (85, y * 29, 33), (86.4, y * 14, 32)]
        mesh.quad(T + "car_light", *(q if y < 0 else q[::-1]), uv=[(0, 0), (1, 0), (1, 1), (0, 1)], normal=(1, 0, 0))
    mesh.quad("textures/bocachica/car_tail", (-86.4, 30, 40), (-86.4, -30, 40), (-86.4, -30, 37), (-86.4, 30, 37), uv=[(0, 0), (1, 0), (1, 1), (0, 1)], normal=(-1, 0, 0))
    # A dark panel low on the nose (no grille), the rear's diffuser.
    mesh.quad(T + "car_black", (86.5, -18, 18), (86.5, 18, 18), (86.5, 18, 26), (86.5, -18, 26), normal=(1, 0, 0))
    side_details(mesh, 56, -54, 34, 10, 40, 32, 34, (50, 2, -42), 36, T + "car_white", 32, 86, -86, (44, 31, 44))
    return mesh, 56, -54


def wheel():
    """A tyre along the y axis, centred on the origin: its tread, rounded
    shoulders, sidewalls, and the rim set in, its five spokes standing
    out of a dark hub."""
    mesh = Mesh()
    sides = 24
    r, w = WHEEL_RADIUS, WHEEL_HALF_WIDTH
    rim = r - 5
    p = lambda a, rr, y: (rr * math.cos(a), y, rr * math.sin(a))
    for i in range(sides):
        a0, a1 = 2 * math.pi * i / sides, 2 * math.pi * (i + 1) / sides
        u0, u1 = i / sides * 4, (i + 1) / sides * 4
        # The tread, then the shoulders rounding into the sidewalls.
        mesh.quad(T + "car_tread", p(a0, r, -w + 2), p(a1, r, -w + 2), p(a1, r, w - 2), p(a0, r, w - 2), uv=[(u0, 1), (u1, 1), (u1, 0), (u0, 0)])
        for sign in (1, -1):
            ring = [(r, w - 2), (r - 1.5, w - 0.3), (r - 3, w), (rim, w - 0.5), (rim, w - 2.5)]
            for (ra, ya), (rb, yb) in zip(ring, ring[1:]):
                q = [p(a0, ra, sign * ya), p(a1, ra, sign * ya), p(a1, rb, sign * yb), p(a0, rb, sign * yb)]
                mesh.quad(T + ("car_tread" if rb > rim else "car_hub"), *(q if sign > 0 else q[::-1]))
            # The rim's face, set in: the cover's picture mapped round.
            y = sign * (w - 2.5)
            st = lambda a: (0.5 + 0.5 * math.cos(a), 0.5 - 0.5 * math.sin(a))
            n = np.array((0, sign, 0.0))
            corners = [(np.array((0, y, 0), float), n, (0.5, 0.5)), (np.array(p(a0, rim, y), float), n, st(a0)), (np.array(p(a1, rim, y), float), n, st(a1))]
            if sign > 0:
                corners = corners[::-1]
            mesh.triangle(T + "car_rim", corners)
    # Five spokes from the hub to the rim, standing out of its face.
    for sign in (1, -1):
        y0, y1 = sign * (w - 2.5), sign * (w - 1)
        for k in range(5):
            a = 2 * math.pi * k / 5 + 0.3
            d = np.array((math.cos(a), 0, math.sin(a)))
            t = np.array((-math.sin(a), 0, math.cos(a)))
            pts = lambda rr, half, y: tuple(d * rr + t * half + np.array((0, y, 0)))
            top = [pts(4, 2.2, y1), pts(rim - 1, 1.4, y1), pts(rim - 1, -1.4, y1), pts(4, -2.2, y1)]
            mesh.quad(T + "car_spoke", *(top if sign > 0 else top[::-1]))
            for h in (1, -1):
                q = [pts(4, h * 2.2, y0), pts(rim - 1, h * 1.4, y0), pts(rim - 1, h * 1.4, y1), pts(4, h * 2.2, y1)]
                mesh.quad(T + "car_spoke", *(q if (h * sign) < 0 else q[::-1]))
    return mesh


def encode_normal(n):
    """MD3's latitude and longitude byte pair."""
    x, y, z = n
    if abs(x) < 1e-6 and abs(y) < 1e-6:
        return 0 if z > 0 else 128
    lng = int(round(math.atan2(y, x) * 255 / (2 * math.pi))) & 255
    lat = int(round(math.acos(max(-1, min(1, z))) * 255 / (2 * math.pi))) & 255
    return (lat << 8) | lng


def write_md3(path, mesh, tags=()):
    """One frame; `tags`: (name, origin, axes)."""
    surfaces = []
    lo = np.full(3, 1e9)
    hi = np.full(3, -1e9)
    for shader, corners in mesh.surfaces.items():
        verts, index = [], {}
        triangles = []
        for k in range(0, len(corners), 3):
            tri = []
            for p, n, st in corners[k:k + 3]:
                key = (tuple(np.round(p, 3)), tuple(np.round(n, 3)), tuple(np.round(st, 4)))
                if key not in index:
                    index[key] = len(verts)
                    verts.append((p, n, st))
                tri.append(index[key])
            # MD3 triangles are wound the other way from ours.
            triangles.append((tri[0], tri[2], tri[1]))
        for p, _, _ in verts:
            lo, hi = np.minimum(lo, p), np.maximum(hi, p)
        name = shader.rsplit("/", 1)[-1].encode()
        head_size = 108
        tri_bytes = b"".join(struct.pack("<3i", *t) for t in triangles)
        shader_bytes = struct.pack("<64si", shader.encode(), 0)
        st_bytes = b"".join(struct.pack("<2f", *st) for _, _, st in verts)
        xyz_bytes = b"".join(struct.pack("<3hH", *(int(round(c * 64)) for c in p), encode_normal(n)) for p, n, _ in verts)
        o_tri = head_size
        o_shader = o_tri + len(tri_bytes)
        o_st = o_shader + len(shader_bytes)
        o_xyz = o_st + len(st_bytes)
        o_end = o_xyz + len(xyz_bytes)
        head = struct.pack("<4s64s10i", b"IDP3", name, 0, 1, 1, len(verts), len(triangles), o_tri, o_shader, o_st, o_xyz, o_end)
        surfaces.append(head + tri_bytes + shader_bytes + st_bytes + xyz_bytes)
    radius = float(np.linalg.norm(np.maximum(np.abs(lo), np.abs(hi))))
    frame = struct.pack("<3f3f3ff16s", *lo, *hi, 0, 0, 0, radius, b"frame0")
    tag_bytes = b"".join(struct.pack("<64s3f9f", name.encode(), *origin, *[c for row in axes for c in row]) for name, origin, axes in tags)
    o_frames = 108
    o_tags = o_frames + len(frame)
    o_surfaces = o_tags + len(tag_bytes)
    body = b"".join(surfaces)
    header = struct.pack("<4si64siiiiiiiii", b"IDP3", 15, os.path.basename(path).encode(), 0, 1, len(tags), len(surfaces), 0, o_frames, o_tags, o_surfaces, o_surfaces + len(body))
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(header + frame + tag_bytes + body)


def textures(out):
    rng = np.random.default_rng(3)
    folder = os.path.join(out, "textures/bocachica")
    os.makedirs(folder, exist_ok=True)

    def noise(size, base, amount, streak=False):
        a = rng.normal(0, amount, (size, size))
        if streak:
            # Brushed: streaks along the rows.
            a = np.cumsum(a, axis=1) / np.sqrt(np.arange(1, size + 1))[None, :] * 0.6 + rng.normal(0, amount * 0.4, (size, size))
        img = np.clip(np.array(base, float)[None, None, :] + a[..., None], 0, 255)
        return Image.fromarray(img.astype(np.uint8))

    noise(256, (178, 180, 184), 6, streak=True).filter(ImageFilter.GaussianBlur(0.5)).save(os.path.join(folder, "car_steel.jpg"), quality=90)
    noise(256, (232, 233, 235), 2).save(os.path.join(folder, "car_white.jpg"), quality=90)
    # Glass: dark, a little sky reflected towards the top.
    g = np.linspace(1, 0, 128)[:, None, None] * np.array([40, 48, 60])[None, None, :] + np.array([14, 16, 20])[None, None, :]
    Image.fromarray(np.repeat(g, 128, axis=1).astype(np.uint8)).save(os.path.join(folder, "car_glass.jpg"), quality=90)
    Image.new("RGB", (32, 8), (255, 250, 235)).save(os.path.join(folder, "car_light.jpg"), quality=90)
    Image.new("RGB", (32, 8), (200, 14, 18)).save(os.path.join(folder, "car_tail.jpg"), quality=90)
    # Tread: dark rubber with grooves across.
    tread = np.full((64, 256), 30.0)
    tread[:, ::16] = 16
    tread[::21, :] = 18
    Image.fromarray(np.clip(tread + rng.normal(0, 3, tread.shape), 0, 255).astype(np.uint8)).convert("RGB").save(os.path.join(folder, "car_tread.jpg"), quality=90)
    # The side: tyre wall, then a grey aero cover with a few spokes.
    size = 256
    rim = Image.new("RGB", (size, size), (26, 26, 28))
    d = ImageDraw.Draw(rim)
    c = size / 2
    d.ellipse([c - 0.72 * c, c - 0.72 * c, c + 0.72 * c, c + 0.72 * c], fill=(120, 122, 126))
    for k in range(5):
        a = 2 * math.pi * k / 5
        d.line([(c, c), (c + 0.7 * c * math.cos(a), c + 0.7 * c * math.sin(a))], fill=(70, 72, 76), width=10)
    d.ellipse([c - 0.16 * c, c - 0.16 * c, c + 0.16 * c, c + 0.16 * c], fill=(60, 60, 64))
    rim.filter(ImageFilter.GaussianBlur(1)).save(os.path.join(folder, "car_rim.jpg"), quality=90)
    # Trim: textured black plastic; the wells and gaps: near black; the
    # hub's lip and the spokes: machined grey.
    noise(64, (34, 35, 37), 4).save(os.path.join(folder, "car_trim.jpg"), quality=90)
    Image.new("RGB", (8, 8), (10, 10, 11)).save(os.path.join(folder, "car_black.jpg"), quality=90)
    noise(64, (96, 98, 102), 3).save(os.path.join(folder, "car_hub.jpg"), quality=90)
    noise(64, (150, 152, 156), 5, streak=True).save(os.path.join(folder, "car_spoke.jpg"), quality=90)


def main():
    out = sys.argv[1]
    for name, build in (("pickup", pickup), ("crossover", crossover)):
        mesh, front, back = build()
        tags = []
        for tag, axes in TAG_AXES.items():
            x = front if "_f_" in tag else back
            # Wheels' centres just outside the body's sides.
            y = (42 if name == "pickup" else 36) * (1 if tag.endswith("_l") else -1)
            tags.append((tag, (x, y, WHEEL_Z), axes))
        write_md3(os.path.join(out, "models/bocachica/%s.md3" % name), mesh, tags)
    write_md3(os.path.join(out, "models/bocachica/wheel.md3"), wheel())
    textures(out)


if __name__ == "__main__":
    main()
