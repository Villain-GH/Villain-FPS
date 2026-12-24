#!/usr/bin/env python3
"""Draws the release download count as a rolling odometer badge (SVG).

Usage: download_odometer.py COUNT OUTPUT.svg
The digits are the mod's own overlay font, from src/dial/font.rs.
"""

import re
import sys
from pathlib import Path

FONT = Path(__file__).resolve().parents[2] / "src/dial/font.rs"
WHEELS = 6
HEIGHT = 28
LABEL_W = 102.25  # the label box of the other README badges
CELL = 17
PX = 2  # one font pixel
ROW = 24  # from one digit to the next on a wheel


def digit_paths():
    source = FONT.read_text(encoding="utf-8")
    table = re.search(r"const GLYPHS: \[&str; 95\] = \[(.*?)\n\];", source, re.S)
    glyphs = re.findall(r'"([.#]+(?:/[.#]+)*)"', table[1]) if table else []
    if len(glyphs) != 95:
        sys.exit(f"expected 95 glyphs in {FONT}, found {len(glyphs)}")
    paths = []
    for glyph in glyphs[16:26]:
        path = ""
        for y, row in enumerate(glyph.split("/")):
            for run in re.finditer("#+", row):
                width = len(run[0]) * PX
                path += f"M{run.start() * PX} {y * PX}h{width}v{PX}h-{width}z"
        paths.append(path)
    return paths


def svg(count):
    digits = f"{count:0{WHEELS}d}"
    width = LABEL_W + CELL * len(digits) + 3
    left = (CELL - 1 - 5 * PX) / 2
    top = (HEIGHT - 7 * PX) / 2
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{HEIGHT}" '
        f'role="img" aria-label="Downloads: {count:,}"><title>Downloads: {count:,}</title>',
        "<defs>",
    ]
    out += [f'<path id="d{n}" d="{path}"/>' for n, path in enumerate(digit_paths())]
    out.append(
        '<linearGradient id="s" x2="0" y2="1">'
        '<stop offset="0" stop-opacity=".75"/><stop offset=".3" stop-opacity="0"/>'
        '<stop offset=".7" stop-opacity="0"/><stop offset="1" stop-opacity=".75"/>'
        "</linearGradient></defs>"
    )
    style = ["g.w{animation-timing-function:cubic-bezier(.2,.7,.2,1);animation-fill-mode:backwards}"]
    wheels = []
    for n, digit in enumerate(digits):
        turns = 1 + n // 2 if int(digits[: n + 1]) else 0
        stop = turns * 10 + int(digit)
        last = n == len(digits) - 1
        x = LABEL_W + 2 + CELL * n
        drum, ink = ("#e0e2e8", "#14171c") if last else ("#171a1f", "#eef0f5")
        strip = "".join(
            f'<use href="#d{k % 10}" y="{(k - stop) * ROW}"/>' for k in range(stop + 1)
        )
        moving = ""
        if stop:
            style.append(f"@keyframes w{n}{{from{{transform:translateY({stop * ROW}px)}}}}")
            moving = f' class="w" style="animation-name:w{n};animation-duration:{1.6 + 0.3 * n:.1f}s"'
        wheels.append(
            f'<svg x="{x}" y="2" width="{CELL - 1}" height="{HEIGHT - 4}">'
            f'<rect width="100%" height="100%" fill="{drum}"/>'
            f'<g transform="translate({left} {top - 2})" fill="{ink}"><g{moving}>{strip}</g></g>'
            f'<rect width="100%" height="100%" fill="url(#s)"/></svg>'
        )
    style.append("@media(prefers-reduced-motion:reduce){g.w{animation:none}}")
    out.append(f"<style>{''.join(style)}</style>")
    out.append(
        f'<rect width="{width}" height="{HEIGHT}" fill="#000"/>'
        f'<rect width="{LABEL_W}" height="{HEIGHT}" fill="#555"/>'
        '<text x="51.1" y="17.5" fill="#fff" text-anchor="middle" font-size="10" textLength="78.25" '
        'font-family="Verdana,Geneva,DejaVu Sans,sans-serif">DOWNLOADS</text>'
    )
    return "".join(out + wheels) + "</svg>\n"


if __name__ == "__main__":
    Path(sys.argv[2]).write_text(svg(int(sys.argv[1])), encoding="utf-8")
