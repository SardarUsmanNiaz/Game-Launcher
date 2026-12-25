"""Draws everything that carries Arcglow's name: the symbol, the logo, the app icon, the installer pictures and the banner.

    python -m pip install fonttools uharfbuzz resvg-py pillow
    python tools/brand/brand.py

The symbol is an arc around a lit door. Upright it's an A, on its side it's Play. See docs/BRAND.md.
"""
import io, math, struct
from pathlib import Path

import resvg_py
import uharfbuzz as hb
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
ASSETS, OUT = ROOT / "assets", ROOT / "assets" / "brand"
EMBER, GLOW, NIGHT, INK = "#ff5120", "#fff0cf", "#1a0f13", "#fff6e6"


class Arch:
    """Two arcs meeting in a point. Every inset shares their centres, so the bands stay parallel."""

    def __init__(self, w, h, bulge):
        side = math.hypot(w / 2, h)
        self.r = (side * side / 4 + bulge * bulge) / (2 * bulge)
        self.cx = w / 4 - h / side * (self.r - bulge)
        self.cy = h / 2 - w / 2 / side * (self.r - bulge)

    def x(self, inset, y):
        return self.cx + math.sqrt((self.r - inset) ** 2 - (y - self.cy) ** 2)

    def top(self, inset):
        return self.cy + math.sqrt((self.r - inset) ** 2 - self.cx**2)


def symbol(w=72, h=66, bulge=6.5, band=14.2, gap=5.8, base=81.5, foot=2.1, tip=2.4):
    """Paths of the arc and of the door in a 100 by 100 square, standing on `base`."""
    a, p = Arch(w, h, bulge), lambda x, y: f"{50 + x:.2f} {base - y:.2f}"
    curve = lambda inset, sweep, x, y: f"A{a.r - inset:.2f} {a.r - inset:.2f} 0 0 {sweep} {p(x, y)}"

    def over(inset, r, t):
        """Up the left side, round the tip and down the right side."""
        x0, up = a.x(inset, 0), a.x(inset, r)
        yt = a.top(inset) - t
        xt = a.x(inset, yt)
        return (f"Q{p(-x0, 0)} {p(-up, r)}{curve(inset, 1, -xt, yt)}Q{p(0, a.top(inset))} {p(xt, yt)}"
                f"{curve(inset, 1, up, r)}Q{p(x0, 0)} {p(x0 - r, 0)}")

    xo, xi, ui = a.x(0, 0), a.x(band, 0), a.x(band, foot)
    arc = (f"M{p(-(xo - foot), 0)}{over(0, foot, tip)}L{p(xi + foot, 0)}Q{p(xi, 0)} {p(ui, foot)}"
           f"{curve(band, 0, 0, a.top(band))}{curve(band, 0, -ui, foot)}Q{p(-xi, 0)} {p(-(xi + foot), 0)}Z")
    d = band + gap
    door = f"M{p(-(a.x(d, 0) - foot * .9), 0)}{over(d, foot * .9, tip * .9)}Z"
    return arc, door


def word(text, size, weight="ExtraBold", track=-6, family="MonaSansDisplayExpanded"):
    """The text as outlines standing on y = 0. Returns the path and its width."""
    file = ASSETS / "fonts" / f"{family}-{weight}.ttf"
    font, buf = TTFont(file), hb.Buffer()
    glyphs, order, k = font.getGlyphSet(), font.getGlyphOrder(), size / font["head"].unitsPerEm
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(hb.Font(hb.Face(hb.Blob.from_file_path(str(file)))), buf, {"kern": True, "liga": False})
    x, out = 0, []
    for i, q in zip(buf.glyph_infos, buf.glyph_positions):
        pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.2f}".rstrip("0").rstrip("."))
        glyphs[order[i.codepoint]].draw(TransformPen(pen, (k, 0, 0, -k, x, 0)))
        out.append(pen.getCommands())
        x += (q.x_advance + track) * k
    return "".join(out), x - track * k


def svg(w, h, body, defs=""):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:g} {h:g}">{f"<defs>{defs}</defs>" if defs else ""}{body}</svg>\n'


def draw(text, width, height=None):
    return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_string=text, width=width, height=height)))).convert("RGBA")


def paths(arc, door, arc_fill, door_fill):
    return f'<path d="{arc}" fill="{arc_fill}"/><path d="{door}" fill="{door_fill}"/>'


def logo(arc_fill, door_fill, ink):
    """Symbol and name side by side, cropped to what's drawn."""
    text, width = word("arcglow", 100)
    s = 1.12  # the symbol stands a little taller than the l beside it
    body = f'<g transform="translate({-14 * s:.2f} {80 - 81.5 * s:.2f}) scale({s})">{paths(*symbol(), arc_fill, door_fill)}</g>'
    return svg(72 * s + 22 + width, 104, body + f'<path transform="translate({72 * s + 22:.2f} 80)" d="{text}" fill="{ink}"/>')


def lit(id, arc=("#ff8b3d", "#ff5722", "#f5330f"), base=81.5):
    """Gradients that make the door the source of the light."""
    return f"""<radialGradient id="{id}a" gradientUnits="userSpaceOnUse" cx="50" cy="{base - 10}" r="62"><stop offset=".3" stop-color="{arc[0]}"/><stop offset=".55" stop-color="{arc[1]}"/><stop offset="1" stop-color="{arc[2]}"/></radialGradient>
<radialGradient id="{id}d" gradientUnits="userSpaceOnUse" cx="50" cy="{base - 6}" r="36"><stop offset="0" stop-color="#fffdf6"/><stop offset="1" stop-color="#ffdca2"/></radialGradient>"""


def icon(n):
    """The app icon for n pixels: full of light when there's room, flat and aligned to the pixels when there isn't."""
    if n <= 40:
        px = 100 / n
        w, h = {16: (82, 75), 20: (80, 75), 24: (79, 75), 32: (76, 72), 40: (76, 70)}[n]
        base = round((49 + h / 2) / px) * px
        shape = symbol(w=w, h=h, band=14 if n == 16 else max(14.5, 2.04 * px), gap=max(6, px), base=base, foot=.6 * px, tip=.6 * px)
        edge = 0 if n <= 20 else px
        tile = f'<rect x="{edge}" y="{edge}" width="{100 - 2 * edge}" height="{100 - 2 * edge}" rx="{22 if n > 24 else 20}" fill="{NIGHT}"/>'
        return svg(100, 100, tile + paths(*shape, EMBER, GLOW))
    defs = f"""<linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2b171d"/><stop offset="1" stop-color="#12090c"/></linearGradient>
<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="50" cy="72" r="52"><stop offset="0" stop-color="#ff5a1f" stop-opacity=".62"/><stop offset=".45" stop-color="#ff3d17" stop-opacity=".2"/><stop offset="1" stop-color="#ff3d17" stop-opacity="0"/></radialGradient>
<radialGradient id="f"><stop offset="0" stop-color="#ffc98a" stop-opacity=".75"/><stop offset=".5" stop-color="#ff6a2a" stop-opacity=".28"/><stop offset="1" stop-color="#ff6a2a" stop-opacity="0"/></radialGradient>
<clipPath id="c"><rect x="3" y="3" width="94" height="94" rx="22"/></clipPath>{lit("s")}"""
    body = ('<rect x="3" y="3" width="94" height="94" rx="22" fill="url(#t)"/><g clip-path="url(#c)"><circle cx="50" cy="74" r="52" fill="url(#g)"/>'
            '<ellipse cx="50" cy="82" rx="40" ry="13" fill="url(#f)"/></g>')
    return svg(100, 100, body + paths(*symbol(), "url(#sa)", "url(#sd)"), defs)


def ico(file, sizes):
    """Every size as its own picture. Pillow would shrink one picture instead."""
    data = []
    for n in sizes:
        b = io.BytesIO()
        draw(icon(n), n).save(b, "PNG", optimize=True)
        data.append(b.getvalue())
    at, head = 6 + 16 * len(sizes), struct.pack("<HHH", 0, 1, len(sizes))
    for n, d in zip(sizes, data):
        head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(d), at)
        at += len(d)
    file.write_bytes(head + b"".join(data))


# One arch per game, each in the colours of its own art.
SHELF = [("#3b6cff", "#2447d6", "#152a8f"), ("#23c4a4", "#0f9a80", "#07604f"), ("#ffcb45", "#f2a313", "#b26a05"), ("#ff8b3d", "#ff5722", "#f5330f"),
         ("#ff5f9a", "#ec2f74", "#a11149"), ("#a677ff", "#7a45ea", "#4b22a3"), ("#8fd14f", "#5da62a", "#356b12")]


def arcade(middle, base, size, spread=1.0, alone=False):
    """A row of arches, the way arcades have always looked. One door is lit, the others wait further back in the dark."""
    defs = f'<filter id="soft" filterUnits="userSpaceOnUse" x="-500" y="-500" width="3000" height="2500"><feGaussianBlur stdDeviation="{size * .12:.1f}"/></filter>'
    parts, half = {}, len(SHELF) // 2
    for i, colours in enumerate(SHELF):
        far = abs(i - half)
        if alone and far:
            continue
        z, dim = size * (1, .72, .54, .41)[far], (1, .62, .4, .25)[far]
        x = middle + (0, .80, 1.37, 1.80)[far] * size * spread * (1 if i > half else -1) - z / 2
        y, k = base - size * (0, .045, .07, .085)[far], z / 100
        arc, door = symbol()
        fill = f"url(#n{i}d)" if not far else colours[2]
        defs += lit(f"n{i}", colours)
        pool = (f'<ellipse cx="{x + z / 2:.1f}" cy="{y:.1f}" rx="{z * .5:.1f}" ry="{z * .07:.1f}" fill="{colours[1]}" filter="url(#soft)" opacity="{.95 if not far else .5}"/>')
        halo = f'<path transform="translate({x:.1f} {y - 81.5 * k:.1f}) scale({k:.4f})" d="{arc}{door}" fill="{colours[1]}"/>'
        parts[far, i] = pool + (f'<g filter="url(#soft)" opacity=".75">{halo}</g>' if not far else "") + (
            f'<g opacity="{dim}" transform="translate({x:.1f} {y - 81.5 * k:.1f}) scale({k:.4f})">{paths(arc, door, f"url(#n{i}a)", fill)}</g>')
    return defs, "".join(parts[k] for k in sorted(parts, reverse=True))


def banner(w=1600, h=640):
    d, b = arcade(w / 2, h - 86, 340, 1.12)
    text, width = word("arcglow", 128)
    line, line_w = word("Every game on your PC, lit up.", 27, "Bold", 0)
    defs = d + '<linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0c0709"/><stop offset="1" stop-color="#1c1014"/></linearGradient>'
    return svg(w, h, f'<rect width="{w}" height="{h}" fill="url(#bg)"/>{b}<path transform="translate({(w - width) / 2:.1f} 178)" d="{text}" fill="{INK}"/>'
                     f'<path transform="translate({(w - line_w) / 2:.1f} 244)" d="{line}" fill="{INK}" opacity=".72"/>', defs)


def side(w, h):
    """The tall picture beside the installer's first and last page."""
    d, b = arcade(w / 2, h * .74, w * .92, alone=True)
    text, width = word("arcglow", w * .155)
    return svg(w, h, f'<rect width="{w}" height="{h}" fill="{NIGHT}"/>{b}<path transform="translate({(w - width) / 2:.1f} {h * .3:.1f})" d="{text}" fill="{INK}"/>', d)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    arc, door = symbol()
    files = {
        "symbol": svg(100, 100, paths(arc, door, EMBER, GLOW)), "symbol-one-colour": svg(100, 100, paths(arc, door, "#000", "#000")),
        "arc": svg(100, 100, f'<path d="{arc}"/>'), "door": svg(100, 100, f'<path d="{door}"/>'),
        "logo-on-dark": logo(EMBER, GLOW, INK), "logo-on-light": logo(EMBER, NIGHT, NIGHT), "logo-on-ember": logo(NIGHT, GLOW, NIGHT),
        "logo-one-colour": logo("#000", "#000", "#000"), "icon": icon(1024),
    }
    for name, text in files.items():
        (OUT / f"{name}.svg").write_text(text, encoding="utf8", newline="\n")
    draw(icon(1024), 1024).save(ASSETS / "arcglow-1024.png", optimize=True)
    draw(icon(256), 256).save(ASSETS / "arcglow-256.png", optimize=True)
    ico(ASSETS / "arcglow.ico", [16, 20, 24, 32, 40, 48, 64, 128, 256])
    pictures = ROOT / "docs" / "images"
    pictures.mkdir(parents=True, exist_ok=True)
    draw(banner(), 1600).convert("RGB").save(pictures / "banner.png", optimize=True)
    draw(banner(1600, 800), 1280).convert("RGB").save(OUT / "social.png", optimize=True)
    for scale in (100, 150, 200):
        w, h, n = 164 * scale // 100, 314 * scale // 100, 58 * scale // 100
        draw(side(w, h), w).convert("RGB").save(ROOT / "installer" / f"side-{scale}.bmp")
        small = Image.new("RGB", (n, n), "#2b2b2b")
        art = draw(icon(max(n, 48)), n)
        small.paste(art, (0, 0), art)
        small.save(ROOT / "installer" / f"corner-{scale}.bmp")


if __name__ == "__main__":
    main()
