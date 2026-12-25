"""Makes every size of the app icon from assets/icon.png (1024 px).

Writes assets/icon.ico (Windows), site/public/img/icon.png, app/src/ui/assets/mark-192.rgba and, on
macOS, assets/icon.icns. Run from anywhere: `python3 scripts/make-icon.py` (needs Pillow).

After editing assets/icon.svg, add `--render` to redraw assets/icon.png from it first (also needs
resvg-py): `uv run --with pillow --with resvg-py==0.5.0 scripts/make-icon.py --render`.
"""

import argparse
import io
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
MARK = ROOT / "app/src/ui/assets/mark-192.rgba"


def render():
    import resvg_py

    png = bytes(resvg_py.svg_to_bytes(svg_string=(ASSETS / "icon.svg").read_text()))
    Image.open(io.BytesIO(png)).save(ASSETS / "icon.png")


def main():
    parser = argparse.ArgumentParser(description="Makes every size of the app icon.")
    parser.add_argument("--render", action="store_true", help="redraw icon.png from icon.svg first")
    if parser.parse_args().render:
        render()

    icon = Image.open(ASSETS / "icon.png").convert("RGBA")
    if icon.size != (1024, 1024):
        sys.exit(f"assets/icon.png must be 1024x1024, not {icon.width}x{icon.height}")
    # Windows icons fill their square, so the .ico drops most of the macOS margin.
    icon.crop((84, 84, 940, 940)).save(ASSETS / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    mark = icon.crop((97, 97, 927, 927))
    MARK.write_bytes(mark.resize((192, 192), Image.LANCZOS).tobytes())
    mark.resize((256, 256), Image.LANCZOS).save(ROOT / "site/public/img/icon.png")
    if sys.platform == "darwin":
        with tempfile.TemporaryDirectory() as tmp:
            iconset = Path(tmp) / "icon.iconset"
            iconset.mkdir()
            for size in (16, 32, 128, 256, 512):
                icon.resize((size, size), Image.LANCZOS).save(iconset / f"icon_{size}x{size}.png")
                icon.resize((size * 2, size * 2), Image.LANCZOS).save(iconset / f"icon_{size}x{size}@2x.png")
            subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(ASSETS / "icon.icns")], check=True)
    print("wrote", *sorted(p.name for p in ASSETS.glob("icon.*")), MARK.name)


if __name__ == "__main__":
    main()
