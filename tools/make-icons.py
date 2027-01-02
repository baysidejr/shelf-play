#!/usr/bin/env python3
"""Makes the icon files of the installers from the drawings that the programs show themselves.

Needs cairosvg and Pillow. Writes tools/installers/icons/<program>.png:

    tools/make-icons.py
"""

import io
import pathlib

import cairosvg
from PIL import Image

ROOT = pathlib.Path(__file__).parent.parent
OUT = ROOT / "tools/installers/icons"
DRAWINGS = {
    "media-center": "godot/tv/icon.svg",
    "theme-studio": "godot/addons/theme_studio/icon.svg",
}

OUT.mkdir(exist_ok=True)
for name, file in DRAWINGS.items():
    data = cairosvg.svg2png(url=str(ROOT / file), output_width=256, output_height=256)
    Image.open(io.BytesIO(data)).convert("RGBA").save(OUT / f"{name}.png", optimize=True)
