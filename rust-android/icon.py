"""Draw the Android launcher icon: the Rexuiz logo with a small green
badge in the bottom-right corner (a rounded square with a white phone
outline), at each launcher density, in res/mipmap-*/ic_launcher.png.

Usage: python3 -I icon.py (needs Pillow). The PNGs are kept in Git;
build-apk.sh compiles them into the APK.
"""
import os
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
LOGO = os.path.join(HERE, "..", "rust-viewer", "assets", "rexuiz_icon.png")
# Launcher icon sizes by density (pixels).
SIZES = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
GREEN = (61, 220, 132, 255)
DARK = (20, 60, 35, 255)
WHITE = (255, 255, 255, 255)


def draw(size):
    big = 4 * size  # drawn large, then reduced: smooth edges
    icon = Image.open(LOGO).convert("RGBA").resize((big, big), Image.LANCZOS)
    d = ImageDraw.Draw(icon)
    # The badge: 40% of the icon, in the corner, with a dark outline.
    side = int(big * 0.40)
    x0, y0 = big - side - big // 64, big - side - big // 64
    d.rounded_rectangle([x0, y0, x0 + side, y0 + side], radius=side // 4, fill=GREEN, outline=DARK, width=max(2, side // 14))
    # A phone: a tall rounded outline, a screen line and a button dot.
    pw, ph = int(side * 0.38), int(side * 0.62)
    px, py = x0 + (side - pw) // 2, y0 + (side - ph) // 2
    stroke = max(2, side // 14)
    d.rounded_rectangle([px, py, px + pw, py + ph], radius=pw // 4, outline=WHITE, width=stroke)
    d.line([px + stroke, py + ph * 0.78, px + pw - stroke, py + ph * 0.78], fill=WHITE, width=max(1, stroke // 2))
    r = max(2, stroke * 0.6)
    cx, cy = px + pw / 2, py + ph * 0.89
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=WHITE)
    return icon.resize((size, size), Image.LANCZOS)


for density, size in SIZES.items():
    out = os.path.join(HERE, "res", f"mipmap-{density}", "ic_launcher.png")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    draw(size).save(out, optimize=True)
    print(out)
