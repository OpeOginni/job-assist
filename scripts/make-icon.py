"""Draws the placeholder app icon: a white briefcase with a magnifying glass on a teal tile.

Writes assets/icon.png (1024 px), assets/icon.ico (Windows) and, on macOS, assets/icon.icns.
Run from anywhere: `python3 scripts/make-icon.py` (needs Pillow).
"""

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

ASSETS = Path(__file__).resolve().parent.parent / "assets"
S = 4  # draw at 4x and scale down, for smooth edges
N = 1024 * S


def px(v):
    return int(v * S)


def draw():
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    # Tile: Apple's grid puts the body at 824 px inside a 1024 canvas, with a vertical gradient.
    tile = Image.new("RGBA", (N, N))
    top, bottom = (20, 150, 140), (12, 92, 110)
    grad = ImageDraw.Draw(tile)
    for y in range(N):
        t = y / N
        grad.line([(0, y), (N, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(top, bottom)) + (255,))
    mask = Image.new("L", (N, N), 0)
    ImageDraw.Draw(mask).rounded_rectangle([px(100), px(100), px(924), px(924)], radius=px(185), fill=255)
    img.paste(tile, (0, 0), mask)

    d = ImageDraw.Draw(img)
    white = (255, 255, 255, 255)
    # Briefcase: handle, body, and a band across it in the tile colour.
    d.rounded_rectangle([px(400), px(285), px(624), px(405)], radius=px(40), outline=white, width=px(38))
    d.rounded_rectangle([px(230), px(370), px(794), px(740)], radius=px(60), fill=white)
    d.rectangle([px(230), px(500), px(794), px(520)], fill=(16, 120, 125, 255))
    # Magnifying glass over the lower right corner: a ring with a tile-coloured centre and a handle.
    cx, cy, r = 660, 640, 112
    d.ellipse([px(cx - r - 26), px(cy - r - 26), px(cx + r + 26), px(cy + r + 26)], fill=(14, 100, 112, 255))
    d.ellipse([px(cx - r), px(cy - r), px(cx + r), px(cy + r)], outline=white, width=px(40))
    d.line([px(cx + 82), px(cy + 82), px(cx + 175), px(cy + 175)], fill=white, width=px(52))
    d.ellipse([px(cx + 175 - 26), px(cy + 175 - 26), px(cx + 175 + 26), px(cy + 175 + 26)], fill=white)
    return img.resize((1024, 1024), Image.LANCZOS)


def main():
    icon = draw()
    ASSETS.mkdir(exist_ok=True)
    icon.save(ASSETS / "icon.png")
    # Windows icons fill their square, so the .ico drops most of the macOS margin.
    icon.crop((84, 84, 940, 940)).save(ASSETS / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    if sys.platform == "darwin":
        with tempfile.TemporaryDirectory() as tmp:
            iconset = Path(tmp) / "icon.iconset"
            iconset.mkdir()
            for size in (16, 32, 128, 256, 512):
                icon.resize((size, size), Image.LANCZOS).save(iconset / f"icon_{size}x{size}.png")
                icon.resize((size * 2, size * 2), Image.LANCZOS).save(iconset / f"icon_{size}x{size}@2x.png")
            subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(ASSETS / "icon.icns")], check=True)
    print("wrote", *sorted(p.name for p in ASSETS.glob("icon.*")))


if __name__ == "__main__":
    main()
