"""Draw the client's icon files from the two SVGs beside this script.

Run it after changing either SVG, and commit what it writes:

    python3 -m pip install pillow resvg_py
    python3 contrib/icon/make.py
"""

import io
from pathlib import Path

import resvg_py
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# At these sizes the sword is only noise, so the plain letter is drawn.
SMALL = (16, 20, 24)
LARGE = (32, 40, 48, 64, 256)


def draw(size: int) -> Image.Image:
    name = "eq-client-small.svg" if size in SMALL else "eq-client.svg"
    svg = (HERE / name).read_text()
    png = bytes(resvg_py.svg_to_bytes(svg_string=svg, width=size, height=size))
    return Image.open(io.BytesIO(png)).convert("RGBA")


# Windows: the program's file, its title bar and its taskbar button.
frames = [draw(size) for size in (*SMALL, *LARGE)]
frames[-1].save(
    ROOT / "apps/eq-client/icon.ico",
    sizes=[frame.size for frame in frames],
    append_images=frames[:-1],
)
# Linux: the window's icon.
draw(128).save(ROOT / "crates/eq-client-render/src/window_icon.png", optimize=True)
