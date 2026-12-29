#!/usr/bin/env python3
"""Makes the icon files of the installers from the drawings that the programs show themselves.

Needs cairosvg and Pillow. Writes tools/installers/icons/<program>.{ico,icns,png}:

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
WINDOWS = [16, 20, 24, 32, 40, 48, 64, 128, 256]
MACOS = [16, 32, 64, 128, 256, 512, 1024]


def draw(file, size):
    """Each size is drawn on its own, because a shrunk picture is less sharp."""
    data = cairosvg.svg2png(url=str(ROOT / file), output_width=size, output_height=size)
    return Image.open(io.BytesIO(data)).convert("RGBA")


OUT.mkdir(exist_ok=True)
for name, file in DRAWINGS.items():
    pictures = {size: draw(file, size) for size in {*WINDOWS, *MACOS}}
    pictures[256].save(OUT / f"{name}.png", optimize=True)
    pictures[256].save(
        OUT / f"{name}.ico",
        sizes=[(size, size) for size in WINDOWS],
        append_images=[pictures[size] for size in WINDOWS[:-1]],
    )
    pictures[1024].save(OUT / f"{name}.icns", append_images=[pictures[size] for size in MACOS[:-1]])
