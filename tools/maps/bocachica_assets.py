#!/usr/bin/env python3
"""Textures, sky and shaders of the Boca Chica map.

    python3 tools/maps/bocachica_assets.py GAME_DIR [CACHE_DIR]

Writes into GAME_DIR (a game folder: the one that will become the pk3):

- textures/bocachica/*.jpg, with *_norm.jpg normal maps for DarkPlaces;
- env/bocachica_{rt,bk,lf,ft,up,dn}.jpg, the sky box;
- scripts/bocachica.shader: the sky (its sun matches the picture), and
  every texture drawn over its lightmap.

Sources, all CC0 (public domain), downloaded once into CACHE_DIR (default
~/.cache/rexuiz-maps):

- ambientCG (https://ambientcg.com): Metal009, Concrete034, Ground054,
  Asphalt031, Metal011, Metal051A, CorrugatedSteel005, MetalPlates006,
  Metal027 (Metal051A and CorrugatedSteel005 also painted: the crane's
  yellow, the containers' colours);
- Poly Haven (https://polyhaven.com): the sky "kloofendal_43d_clear_puresky"
  by Greg Zaal.

The heat shield tiles, the weld seams of the steel and the floodlights'
lamps are drawn here.
Needs python3 with Pillow and numpy, and curl.
"""

import io
import math
import os
import subprocess
import sys
import zipfile

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

AGENT = "rexuiz-map-build/1.0"
SKY = "kloofendal_43d_clear_puresky"
SKY_URL = "https://dl.polyhaven.org/file/ph-assets/HDRIs/extra/Tonemapped%20JPG/" + SKY + ".jpg"
SKY_HDR_URL = "https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/1k/" + SKY + "_1k.hdr"
# Where the sun is put: its yaw in the map (degrees, 0 = east, the sea,
# 90 = north). Its elevation is the picture's.
SUN_YAW = 235.0
SKY_FACE = 1024

# name: (ambientCG asset, size, colour multiplier)
MATERIALS = {
    "steel": ("Metal009", 1024, (1.0, 1.0, 1.02)),
    "concrete": ("Concrete034", 1024, (0.78, 0.77, 0.74)),
    "sand": ("Ground054", 1024, (1.0, 1.0, 1.0)),
    "asphalt": ("Asphalt031", 512, (1.0, 1.0, 1.0)),
    "tower": ("Metal011", 512, (0.55, 0.56, 0.58)),
    "tank": ("Metal051A", 512, (0.92, 0.92, 0.92)),
    "cladding": ("CorrugatedSteel005", 512, (1.15, 1.15, 1.15)),
    "deck": ("MetalPlates006", 512, (1.0, 1.0, 1.0)),
    "dark": ("Metal027", 512, (0.6, 0.6, 0.6)),
    # Painted: the crawler crane, the shipping containers.
    "yellow": ("Metal051A", 512, (1.0, 0.78, 0.12)),
    "container_red": ("CorrugatedSteel005", 512, (0.95, 0.32, 0.25)),
    "container_blue": ("CorrugatedSteel005", 512, (0.3, 0.45, 0.8)),
    "container_white": ("CorrugatedSteel005", 512, (1.2, 1.2, 1.2)),
}


def fetch(url, path):
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        subprocess.run(["curl", "-sfL", "-A", AGENT, "-o", path + ".part", url], check=True)
        os.replace(path + ".part", path)
    return path


def ambientcg(cache, asset):
    """The asset's colour and OpenGL normal map, 1K."""
    path = fetch("https://ambientcg.com/get?file=%s_1K-JPG.zip" % asset, os.path.join(cache, asset + "_1K-JPG.zip"))
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        colour = next(n for n in names if n.endswith("_Color.jpg"))
        normal = next((n for n in names if n.endswith("_NormalGL.jpg")), None)
        load = lambda n: Image.open(io.BytesIO(z.read(n))).convert("RGB")
        return load(colour), load(normal) if normal else None


def save(image, path, quality=88):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    image.save(path, quality=quality, optimize=True)


def tint(image, factors):
    a = np.asarray(image, dtype=np.float32) * np.array(factors, dtype=np.float32)
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))


def weld_seams(image):
    """Stainless rings: a weld every half texture (about 2 m on the stack),
    and a vertical seam where the sheets meet."""
    a = np.asarray(image, dtype=np.float32).copy()
    h, w = a.shape[:2]
    for y in (h // 4, 3 * h // 4):
        for dy, k in ((-2, 0.9), (-1, 0.75), (0, 0.65), (1, 0.75), (2, 0.9), (3, 1.06), (4, 1.03)):
            a[(y + dy) % h] *= k
    for x in (w // 3,):
        for dx, k in ((-1, 0.85), (0, 0.75), (1, 0.85)):
            a[:, (x + dx) % w] *= k
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))


def heat_tiles(size=1024, tiles=12, seed=7):
    """Black hexagonal heat shield tiles: thin grout, each tile a little
    different, a few lighter replacements. Tiles both ways."""
    rng = np.random.default_rng(seed)
    image = Image.new("RGB", (size, size), (34, 34, 36))
    draw = ImageDraw.Draw(image)
    # Pointy hexagons; `tiles` across, rows spaced so the pattern repeats.
    w = size / tiles
    r = w / math.sqrt(3)
    rows = int(round(size / (1.5 * r)))
    rows += rows % 2
    dy = size / rows
    r = dy / 1.5
    for row in range(-1, rows + 1):
        for col in range(-1, tiles + 1):
            cx = col * w + (w / 2 if row % 2 else 0)
            cy = row * dy
            shade = rng.normal(22, 3)
            if rng.random() < 0.02:
                shade = 70  # a replaced tile, lighter
            g = int(np.clip(shade, 8, 90))
            points = [(cx + (r - 1.6) * math.cos(math.pi / 6 + k * math.pi / 3), cy + (r - 1.6) * math.sin(math.pi / 6 + k * math.pi / 3)) for k in range(6)]
            draw.polygon(points, fill=(g, g, g + 2))
    a = np.asarray(image, dtype=np.float32)
    a += rng.normal(0, 3, a.shape[:2])[..., None]
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(0.6))


def flat_normal(size=64):
    return Image.new("RGB", (size, size), (128, 128, 255))


def read_hdr(path):
    """A Radiance .hdr picture as float RGB (rows from the top)."""
    data = open(path, "rb").read()
    head, _, rest = data.partition(b"\n\n")
    line, _, body = rest.partition(b"\n")
    parts = line.split()
    height, width = int(parts[1]), int(parts[3])
    out = np.zeros((height, width, 4), dtype=np.uint8)
    pos = 0
    for y in range(height):
        if body[pos] != 2 or body[pos + 1] != 2:
            raise ValueError("only RLE pictures are read")
        pos += 4
        for c in range(4):
            x = 0
            row = out[y, :, c]
            while x < width:
                n = body[pos]
                pos += 1
                if n > 128:
                    row[x:x + n - 128] = body[pos]
                    pos += 1
                    x += n - 128
                else:
                    row[x:x + n] = np.frombuffer(body, np.uint8, n, pos)
                    pos += n
                    x += n
    e = out[..., 3].astype(np.int32)
    scale = np.where(e > 0, np.ldexp(1.0, e - 136), 0.0)
    return out[..., :3].astype(np.float32) * scale[..., None]


def sun_in_picture(cache):
    """Where the sun is in the sky picture: (u, v) from its brightest spot."""
    hdr = read_hdr(fetch(SKY_HDR_URL, os.path.join(cache, SKY + "_1k.hdr")))
    lum = hdr @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    y, x = np.unravel_index(np.argmax(lum), lum.shape)
    # The centre of the bright spot, not one pixel.
    mask = lum > lum[y, x] * 0.5
    ys, xs = np.nonzero(mask)
    w = lum[mask]
    return (float((xs * w).sum() / w.sum()) + 0.5) / lum.shape[1], (float((ys * w).sum() / w.sum()) + 0.5) / lum.shape[0]


# Faces of the sky box: a pixel's (s, t) in -1..1 (s rightwards, t up) to
# a direction, as the viewer's SKY_AXES and DarkPlaces draw them.
FACES = {
    "rt": lambda s, t: (np.ones_like(s), -s, t),
    "bk": lambda s, t: (-np.ones_like(s), s, t),
    "lf": lambda s, t: (s, np.ones_like(s), t),
    "ft": lambda s, t: (-s, -np.ones_like(s), t),
    "up": lambda s, t: (-t, -s, np.ones_like(s)),
    "dn": lambda s, t: (t, -s, -np.ones_like(s)),
}


def sky_box(cache, out):
    """Cut the picture into the six faces, turned so the sun is at
    SUN_YAW; returns the sun's elevation in degrees."""
    picture = np.asarray(Image.open(fetch(SKY_URL, os.path.join(cache, SKY + ".jpg"))).convert("RGB"), dtype=np.float32)
    height, width = picture.shape[:2]
    sun_u, sun_v = sun_in_picture(cache)
    # Picture: u = 0.5 - yaw / 360 - offset, v = 0.5 - elevation / 180.
    offset = 0.5 - SUN_YAW / 360.0 - sun_u
    elevation = (0.5 - sun_v) * 180.0
    n = SKY_FACE
    s = (np.arange(n) + 0.5) / n * 2 - 1
    s, t = np.meshgrid(s, -s)
    for name, axes in FACES.items():
        x, y, z = axes(s, t)
        yaw = np.arctan2(y, x)
        pitch = np.arctan2(z, np.hypot(x, y))
        u = (0.5 - yaw / (2 * np.pi) - offset) % 1.0
        v = np.clip(0.5 - pitch / np.pi, 0, 1)
        # Bilinear sampling.
        fx, fy = u * width - 0.5, v * (height - 1)
        x0, y0 = np.floor(fx).astype(int), np.floor(fy).astype(int)
        ax, ay = (fx - x0)[..., None], (fy - y0)[..., None]
        x0, x1 = x0 % width, (x0 + 1) % width
        y0, y1 = np.clip(y0, 0, height - 1), np.clip(y0 + 1, 0, height - 1)
        face = (picture[y0, x0] * (1 - ax) + picture[y0, x1] * ax) * (1 - ay) + (picture[y1, x0] * (1 - ax) + picture[y1, x1] * ax) * ay
        save(Image.fromarray(np.clip(face, 0, 255).astype(np.uint8)), os.path.join(out, "env", "bocachica_%s.jpg" % name), 90)
    return elevation


SHADER_HEAD = """// Generated by tools/maps/bocachica_assets.py.
// Textures: ambientCG (CC0); sky: Poly Haven, Greg Zaal (CC0).

textures/bocachica/sky
{
\tqer_editorimage env/bocachica_ft.jpg
\tsurfaceparm sky
\tsurfaceparm noimpact
\tsurfaceparm nolightmap
\tsurfaceparm nomarks
\tskyparms env/bocachica - -
\t// The sun of the picture, and light from the whole sky.
\tq3map_sunExt 1 0.96 0.9 %(sun).0f %(yaw).1f %(elevation).1f 2 16
\tq3map_skyLight 55 3
}
"""

SHADER = """
textures/bocachica/%(name)s
{
\tqer_editorimage textures/bocachica/%(name)s.jpg
%(extra)s\t{
\t\tmap textures/bocachica/%(name)s.jpg
\t\trgbGen identity
\t}
\t{
\t\tmap $lightmap
\t\tblendFunc GL_DST_COLOR GL_ZERO
\t\trgbGen identity
\t}
}
"""

# Smooth light over the round hulls and tanks.
EXTRA = {
    "steel": "\tq3map_shadeAngle 120\n",
    "tiles": "\tq3map_shadeAngle 120\n",
    "tank": "\tq3map_shadeAngle 120\n",
}

# A floodlight's lamp: drawn full bright and lighting the map around it
# (q3map2 makes its light from the surface).
LAMP_SHADER = """
textures/bocachica/lamp
{
\tqer_editorimage textures/bocachica/lamp.jpg
\tsurfaceparm nomarks
\tq3map_surfacelight 6000
\tq3map_lightRGB 1 0.95 0.85
\t{
\t\tmap textures/bocachica/lamp.jpg
\t\trgbGen identity
\t}
}
"""


def main():
    out = sys.argv[1]
    cache = sys.argv[2] if len(sys.argv) > 2 else os.path.expanduser("~/.cache/rexuiz-maps")
    names = []
    for name, (asset, size, factors) in MATERIALS.items():
        colour, normal = ambientcg(cache, asset)
        colour = tint(colour.resize((size, size), Image.LANCZOS), factors)
        if name == "steel":
            colour = weld_seams(colour)
        save(colour, os.path.join(out, "textures/bocachica/%s.jpg" % name))
        if normal is not None:
            save(normal.resize((size // 2, size // 2), Image.LANCZOS), os.path.join(out, "textures/bocachica/%s_norm.jpg" % name), 85)
        names.append(name)
    save(heat_tiles(), os.path.join(out, "textures/bocachica/tiles.jpg"))
    names.append("tiles")
    # The lamp: warm white with a faint grid of LEDs.
    lamp = np.full((64, 64, 3), (255, 246, 222), dtype=np.uint8)
    lamp[::8, :] = (215, 205, 185)
    lamp[:, ::8] = (215, 205, 185)
    save(Image.fromarray(lamp), os.path.join(out, "textures/bocachica/lamp.jpg"))
    elevation = sky_box(cache, out)
    shader = SHADER_HEAD % {"sun": 170, "yaw": SUN_YAW, "elevation": elevation}
    for name in names:
        shader += SHADER % {"name": name, "extra": EXTRA.get(name, "")}
    shader += LAMP_SHADER
    os.makedirs(os.path.join(out, "scripts"), exist_ok=True)
    with open(os.path.join(out, "scripts/bocachica.shader"), "w") as f:
        f.write(shader)
    print("sun at yaw %.0f, elevation %.1f" % (SUN_YAW, elevation))


if __name__ == "__main__":
    main()
