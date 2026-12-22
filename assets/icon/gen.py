#!/usr/bin/env python3
"""Writes GridPlanner's icon as SVG: a drawer plan on a blueprint sheet (colours from
crates/render3d/src/style.rs and crates/app/src/theme.rs).

  gridplanner.svg              full art on the rounded tile (128 px and up)
  gridplanner-small.svg        simplified art for 32 and 16 px
  gridplanner-macos.svg        full art on Apple's 1024 grid (824 tile, drop shadow)
  gridplanner-small-macos.svg  small art on the same grid
  gridplanner-square.svg       full art, square sheet (apple-touch-icon: iOS rounds it)
  gridplanner-maskable.svg     art inside the maskable safe zone, square sheet

    python3 assets/icon/gen.py [OUT_DIR]     (default: this folder)
"""
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.abspath(__file__))
os.makedirs(OUT, exist_ok=True)

SHEET = ("#1A5EA4", "#145394", "#0E3E73")
INK = "#07162E"
LINE = "#F0F8FF"
MUSTARD = "#A0741A"
CORAL, TEAL, GREEN, VIOLET, ORANGE = "#FF5E57", "#22D6B0", "#5BD46A", "#A98BFF", "#FF8A3D"
# (column, row, columns, rows, colour) on the 3x3 baseplate
BINS = [(0, 0, 2, 1, CORAL), (2, 0, 1, 2, TEAL), (0, 1, 1, 2, VIOLET), (1, 1, 1, 1, ORANGE), (1, 2, 2, 1, GREEN)]
SELECTED = (1, 1)
R_TILE = 230  # 22.5% corners, as macOS draws app icons


def shade(hexc, f):
    r, g, b = (int(hexc[i:i + 2], 16) for i in (1, 3, 5))
    if f < 0:
        r, g, b = (round(c * (1 + f)) for c in (r, g, b))
    else:
        r, g, b = (round(c + (255 - c) * f) for c in (r, g, b))
    return "#%02X%02X%02X" % (r, g, b)


def rr(x, y, w, h, r, fill, stroke=None, sw=0, extra=""):
    st = f' stroke="{stroke}" stroke-width="{sw:g}" stroke-linejoin="round"' if stroke else ""
    return f'<rect x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="{r:g}" fill="{fill}"{st}{extra}/>'


def defs(radius):
    return f'''<defs>
  <linearGradient id="sheet" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="{SHEET[0]}"/><stop offset=".55" stop-color="{SHEET[1]}"/><stop offset="1" stop-color="{SHEET[2]}"/>
  </linearGradient>
  <radialGradient id="glow" cx=".3" cy=".22" r=".9">
    <stop offset="0" stop-color="#DCECFF" stop-opacity=".16"/><stop offset="1" stop-color="#DCECFF" stop-opacity="0"/>
  </radialGradient>
  <clipPath id="tile"><rect width="1024" height="1024" rx="{radius}"/></clipPath>
</defs>'''


def sheet(radius, grid):
    s = [rr(0, 0, 1024, 1024, radius, "url(#sheet)"), rr(0, 0, 1024, 1024, radius, "url(#glow)")]
    if grid:
        minor = "".join(f"M{x} 0V1024M0 {x}H1024" for x in range(32, 1024, 32) if x % 128)
        major = "".join(f"M{x} 0V1024M0 {x}H1024" for x in range(128, 1024, 128))
        s.append(f'<path d="{minor}" stroke="#DCECFF" stroke-opacity=".09" stroke-width="2" fill="none"/>')
        s.append(f'<path d="{major}" stroke="#DCECFF" stroke-opacity=".2" stroke-width="3" fill="none"/>')
    return s


def full_art():
    # The drawer sits a little right of and below centre so that, with its dimension lines
    # hanging off the top and left, the whole drawing balances on the tile.
    cell = 212
    w = 3 * cell
    x0 = y0 = 526 - w / 2
    gap, lip = 13, 28
    dim = 58  # dimension lines' distance from the drawer
    out = []
    a = f'stroke="{LINE}" stroke-width="7" stroke-linecap="round" stroke-linejoin="round" fill="none" opacity=".9"'
    dy, dx = y0 - dim, x0 - dim
    out.append(f'<path d="M{x0:g} {dy:g}H{x0 + w:g}M{x0:g} {dy - 26:g}V{dy + 26:g}M{x0 + w:g} {dy - 26:g}V{dy + 26:g}'
               f'M{x0 + 32:g} {dy - 15:g}L{x0:g} {dy:g}L{x0 + 32:g} {dy + 15:g}M{x0 + w - 32:g} {dy - 15:g}L{x0 + w:g} {dy:g}L{x0 + w - 32:g} {dy + 15:g}" {a}/>')
    out.append(f'<path d="M{dx:g} {y0:g}V{y0 + w:g}M{dx - 26:g} {y0:g}H{dx + 26:g}M{dx - 26:g} {y0 + w:g}H{dx + 26:g}'
               f'M{dx - 15:g} {y0 + 32:g}L{dx:g} {y0:g}L{dx + 15:g} {y0 + 32:g}M{dx - 15:g} {y0 + w - 32:g}L{dx:g} {y0 + w:g}L{dx + 15:g} {y0 + w - 32:g}" {a}/>')
    # the baseplate: white frame and dashed seams
    out.append(rr(x0 - 20, y0 - 20, w + 40, w + 40, 38, "none", LINE, 9))
    seams = "".join(f"M{x0 + i * cell:g} {y0 - 20:g}V{y0 + w + 20:g}M{x0 - 20:g} {y0 + i * cell:g}H{x0 + w + 20:g}" for i in (1, 2))
    out.append(f'<path d="{seams}" stroke="{LINE}" stroke-width="4" stroke-opacity=".55" stroke-dasharray="15 11"/>')
    for c, r, cw, ch, col in BINS:
        x, y = x0 + c * cell + gap, y0 + r * cell + gap
        bw, bh = cw * cell - 2 * gap, ch * cell - 2 * gap
        out.append(rr(x, y, bw, bh, 32, col, INK, 11))
        out.append(rr(x + lip, y + lip, bw - 2 * lip, bh - 2 * lip, 15, shade(col, -0.16)))
        out.append(rr(x + lip, y + lip, bw - 2 * lip, bh - 2 * lip, 15, "none", shade(col, 0.35), 4.5, ' stroke-opacity=".9"'))
    # the selection: the app's double outline, its one mustard accent
    c, r = SELECTED
    x, y, s = x0 + c * cell + gap, y0 + r * cell + gap, cell - 2 * gap
    out.append(rr(x - 13, y - 13, s + 26, s + 26, 42, "none", LINE, 6.5))
    out.append(rr(x - 24, y - 24, s + 48, s + 48, 51, "none", MUSTARD, 6.5))
    return out


def small_art():
    cell = 244
    w = 3 * cell
    x0 = y0 = (1024 - w) / 2
    gap = 18
    out = [rr(x0 - 26, y0 - 26, w + 52, w + 52, 50, "none", LINE, 24)]
    for c, r, cw, ch, col in BINS:
        x, y = x0 + c * cell + gap, y0 + r * cell + gap
        out.append(rr(x, y, cw * cell - 2 * gap, ch * cell - 2 * gap, 38, col, INK, 16))
    return out


def svg(content, radius=R_TILE, grid=True, scale=1.0):
    art = "\n".join(content)
    if scale != 1.0:
        art = f'<g transform="translate({512 * (1 - scale):g} {512 * (1 - scale):g}) scale({scale:g})">\n{art}\n</g>'
    body = "\n".join(sheet(radius, grid)) + "\n" + art
    return body, defs(radius)


def write(name, text):
    with open(os.path.join(OUT, name), "w") as f:
        f.write(text)


def head():
    return '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">\n'


def tile(name, content, grid, radius=R_TILE, scale=1.0):
    body, d = svg(content, radius, grid, scale)
    write(name, f'{head()}{d}\n<g clip-path="url(#tile)">\n{body}\n</g>\n</svg>\n')
    return body


def macos(name, body):
    k = 824 / 1024
    write(name, f'''{head()}{defs(R_TILE)}
<defs><filter id="shadow" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="14"/></filter></defs>
<rect x="100" y="112" width="824" height="824" rx="{R_TILE * k:.1f}" fill="#000" fill-opacity=".32" filter="url(#shadow)"/>
<g transform="translate(100 100) scale({k:.5f})"><g clip-path="url(#tile)">
{body}
</g><rect x="1" y="1" width="1022" height="1022" rx="{R_TILE - 1}" fill="none" stroke="#fff" stroke-opacity=".14" stroke-width="2"/></g>
</svg>
''')


macos("gridplanner-macos.svg", tile("gridplanner.svg", full_art(), True))
macos("gridplanner-small-macos.svg", tile("gridplanner-small.svg", small_art(), False))
tile("gridplanner-square.svg", full_art(), True, radius=0)
tile("gridplanner-maskable.svg", full_art(), True, radius=0, scale=0.78)
