"""Draws the README's pictures: the banner whose light moves, the download buttons, and the app in its frames.

    python tools/brand/readme.py C:/path/to/captures

The folder holds pictures of the app with the demo library: library-*.png, game.png, recap.png, couch.png,
quick-launch.png, phone.png, covers/*.jpg, and film/ with frames named number_milliseconds.png.
Without a folder only the banner and the buttons are drawn. Needs the same packages as brand.py.
"""
import io, sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

from brand import EMBER, GLOW, INK, NIGHT, ROOT, SHELF, draw, lit, paths, svg, symbol, word

OUT = ROOT / "docs" / "images"


def hero(w=1600, h=640, size=340):
    """The arcade. One door is lit at a time, and the room takes its colour, just like the app does."""
    arc, door = symbol()
    half, base, middle = len(SHELF) // 2, h - 86, w / 2
    # Which door is lit, and for how long. The first one is split over the end and the start.
    order = [(3, 1.6)] + [(i, 1.05) for i in (4, 5, 6, 5, 4)] + [(3, 3.2)] + [(i, 1.05) for i in (2, 1, 0, 1, 2)] + [(3, 1.6)]
    total, at, when = sum(t for _, t in order), 0, {i: [] for i in range(len(SHELF))}
    for i, t in order:
        when[i].append((at, at + t))
        at += t
    defs, room, back, css, fade = "", "", "", "", .3
    for i in sorted(range(len(SHELF)), key=lambda i: -abs(i - half)):
        light, mid, deep = SHELF[i]
        far = abs(i - half)
        z = size * (1, .72, .54, .41)[far]
        x = middle + (0, .80, 1.37, 1.80)[far] * size * 1.12 * (1 if i > half else -1)
        y, k = base - size * (0, .045, .07, .085)[far], z / 100
        place = f'transform="translate({x - z / 2:.1f} {y - 81.5 * k:.1f}) scale({k:.3f})"'
        steps = []
        for a, b in when[i]:
            steps += ([(0, 1)] if a == 0 else [(a - fade, 0), (a + fade, 1)]) + ([(total, 1)] if b >= total - .01 else [(b - fade, 1), (b + fade, 0)])
        steps = ([] if steps[0][0] == 0 else [(0, 0)]) + steps + ([] if steps[-1][0] == total else [(total, 0)])
        css += f"@keyframes k{i}{{" + "".join(f"{100 * t / total:.2f}%{{opacity:{o}}}" for t, o in steps) + f"}}.k{i}{{opacity:{int(i == half)};animation:k{i} {total:.2f}s ease-in-out infinite}}"
        defs += lit(f"n{i}", SHELF[i])
        defs += (f'<radialGradient id="h{i}"><stop offset="0" stop-color="{mid}" stop-opacity=".85"/><stop offset=".45" stop-color="{mid}" stop-opacity=".32"/><stop offset="1" stop-color="{mid}" stop-opacity="0"/></radialGradient>'
                 f'<radialGradient id="r{i}"><stop offset="0" stop-color="{mid}" stop-opacity=".34"/><stop offset="1" stop-color="{mid}" stop-opacity="0"/></radialGradient>')
        room += f'<ellipse class="k{i}" cx="{x:.0f}" cy="{base - 60}" rx="980" ry="560" fill="url(#r{i})"/>'
        back += (f'<g opacity="{(.42, .55, .42, .28)[far]}" {place}><path d="{arc}" fill="{deep}"/><path d="{door}" fill="{deep}" opacity=".6"/></g>'
                 f'<g class="k{i}"><ellipse cx="{x:.1f}" cy="{y - z * .28:.1f}" rx="{z * .78:.1f}" ry="{z * .74:.1f}" fill="url(#h{i})"/><ellipse cx="{x:.1f}" cy="{y + z * .015:.1f}" rx="{z * .8:.1f}" ry="{z * .15:.1f}" fill="url(#h{i})"/>'
                 f'<g {place}>{paths(arc, door, f"url(#n{i}a)", f"url(#n{i}d)")}</g></g>')
    defs += (f'<linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0c0709"/><stop offset="1" stop-color="#1c1014"/></linearGradient><clipPath id="c"><rect width="{w}" height="{h}" rx="32"/></clipPath>'
             f"<style>{css}@media(prefers-reduced-motion:reduce){{*{{animation:none!important}}}}</style>")
    name, name_w = word("arcglow", 128)
    line, line_w = word("Every game on your PC, lit up.", 27, "Bold", 0)
    return svg(w, h, f'<g clip-path="url(#c)"><rect width="{w}" height="{h}" fill="url(#bg)"/>{room}{back}<path transform="translate({(w - name_w) / 2:.1f} 178)" d="{name}" fill="{INK}"/>'
                     f'<path transform="translate({(w - line_w) / 2:.1f} 244)" d="{line}" fill="{INK}" opacity=".78"/></g>', defs)


def button(text, main):
    """A pill. The main one glows, the other one waits."""
    label, label_w = word(text, 23, "Bold", 0)
    pad, h, w = 26, 72, label_w + 118
    ink, x, y = NIGHT if main else INK, pad + 34, pad + h / 2
    arrow = f'<path d="M{x + 11} {y - 14}v20m-8.5-8.5l8.5 8.5 8.5-8.5M{x} {y + 14}h22" fill="none" stroke="{ink}" stroke-width="3.6" stroke-linecap="round" stroke-linejoin="round"/>'
    pill = f'<rect x="{pad}" y="{pad}" width="{w:.1f}" height="{h}" rx="{h / 2}"'
    if main:
        defs = '<linearGradient id="f" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff8347"/><stop offset="1" stop-color="#ff5120"/></linearGradient><filter id="b" x="-20%" y="-60%" width="140%" height="220%"><feGaussianBlur stdDeviation="10"/></filter>'
        body = f'{pill} transform="translate(0 5)" fill="{EMBER}" opacity=".5" filter="url(#b)"/>{pill} fill="url(#f)"/>'
    else:
        defs, body = "", f'{pill} fill="{NIGHT}" stroke="#6b4a48" stroke-width="2"/>'
    return svg(w + 2 * pad, h + 2 * pad, f'{body}{arrow}<path transform="translate({x + 38:.1f} {y + 8:.1f})" d="{label}" fill="{ink}"/>', defs)


def rounded(size, r):
    m = Image.new("L", (size[0] * 2, size[1] * 2))
    ImageDraw.Draw(m).rounded_rectangle((0, 0, size[0] * 2 - 1, size[1] * 2 - 1), r * 2, fill=255)
    return m.resize(size, Image.LANCZOS)


def put(canvas, picture, at, r, glow, reach=46, strength=.62):
    """Hang a picture on the canvas with its own light behind it."""
    mask = rounded(picture.size, r)
    halo = Image.new("L", canvas.size)
    halo.paste(mask, (at[0], at[1] + reach // 4))
    halo = halo.filter(ImageFilter.GaussianBlur(reach)).point(lambda v: int(v * strength))
    light = Image.new("RGBA", canvas.size, glow)
    light.putalpha(halo)
    canvas.alpha_composite(light)
    layer = picture.convert("RGBA")
    layer.putalpha(mask)
    canvas.alpha_composite(layer, at)
    edge = Image.new("RGBA", (picture.width * 2, picture.height * 2))
    ImageDraw.Draw(edge).rounded_rectangle((1, 1, picture.width * 2 - 2, picture.height * 2 - 2), r * 2, outline=(255, 255, 255, 46), width=3)
    canvas.alpha_composite(edge.resize(picture.size, Image.LANCZOS), at)


def keep(picture, name, quality=88):
    if sys.argv[2:] and name not in sys.argv[2:]:
        return
    picture.save(OUT / f"{name}.webp", quality=quality, method=6)
    print(f"{name}.webp {picture.width}x{picture.height} {(OUT / f'{name}.webp').stat().st_size // 1024} KB")


def window(picture, glow, margin=70, strength=.5):
    c = Image.new("RGBA", (picture.width + 2 * margin, picture.height + 2 * margin))
    put(c, picture, (margin, margin - 10), 18, glow, 46, strength)
    return c


def slices(pictures, gap=7, lean=150):
    """One window, lit by several games at once."""
    w, h = pictures[0].size
    out, n = Image.new("RGBA", (w, h)), len(pictures)
    for i, p in enumerate(pictures):
        cut = lambda j: -lean if j == 0 else w + lean if j == n else w * j / n
        a, b = cut(i), cut(i + 1)
        m = Image.new("L", (w * 2, h * 2))
        ImageDraw.Draw(m).polygon([(2 * (a + lean / 2 + gap / 2), 0), (2 * (b + lean / 2 - gap / 2), 0), (2 * (b - lean / 2 - gap / 2), 2 * h), (2 * (a - lean / 2 + gap / 2), 2 * h)], fill=255)
        out.paste(p.convert("RGBA"), (0, 0), m.resize((w, h), Image.LANCZOS))
    c = Image.new("RGBA", (w + 60, h + 60))
    out.putalpha(ImageChops.multiply(out.getchannel("A"), rounded((w, h), 18)))
    c.alpha_composite(out, (30, 30))
    return c


def found(covers, w=1600, h=520):
    """Folders as people really name them go in, games come out."""
    arc, door = symbol()
    names = ["elden-ring", "ObraDinn", "TUNIC (2022)", "Outer_Wilds_v1.1.15", "sea_of_stars"]
    k, x, base = 2.7, 634, 372
    body, defs = "", lit("s") + ('<radialGradient id="g"><stop offset="0" stop-color="#ff5a1f" stop-opacity=".6"/><stop offset=".5" stop-color="#ff4a18" stop-opacity=".17"/><stop offset="1" stop-color="#ff4a18" stop-opacity="0"/></radialGradient>'
                                 '<linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#120a0d"/><stop offset="1" stop-color="#1c1014"/></linearGradient>')
    for i, n in enumerate(names):
        y = 82 + i * 80
        text, _ = word(n, 30, "Medium", 0, "MonaSans")
        body += (f'<g opacity="{(.62, .8, .92, .8, .62)[i]}"><path transform="translate(76 {y - 2})" d="M0 5a5 5 0 0 1 5-5h12l6 7h20a5 5 0 0 1 5 5v22a5 5 0 0 1-5 5H5a5 5 0 0 1-5-5Z" fill="#8c6f68"/>'
                 f'<path transform="translate(146 {y + 29})" d="{text}" fill="{INK}"/></g>')
    body += (f'<ellipse cx="{x}" cy="{base - 80}" rx="430" ry="330" fill="url(#g)"/><ellipse cx="{x}" cy="{base + 4}" rx="210" ry="40" fill="url(#g)"/>'
             f'<g transform="translate({x - 50 * k} {base - 81.5 * k}) scale({k})">{paths(arc, door, "url(#sa)", "url(#sd)")}</g>')
    c = draw(svg(w, h, f'<rect width="{w}" height="{h}" rx="32" fill="url(#bg)"/>{body}', defs), w)
    for i, p in enumerate(covers):
        put(c, p.convert("RGB").resize((140, 210), Image.LANCZOS), (806 + i * 150, 155), 9, "#000000", 14, .8)
    return c


def sofa(couch, phone):
    c = Image.new("RGBA", (1760, 1090))
    put(c, couch.resize((1540, 915), Image.LANCZOS), (60, 60), 18, "#c9b500", 46, .36)
    s = phone.resize((390, 800), Image.LANCZOS)
    body = Image.new("RGB", (s.width + 28, s.height + 28), "#0b0708")
    inner = s.convert("RGBA")
    inner.putalpha(rounded(s.size, 44))
    body.paste(inner, (14, 14), inner)
    put(c, body, (1282, 212), 56, "#000000", 40, .95)
    return c


def desk(quick, size):
    """Quick launch where it opens: over whatever you were doing."""
    w, h = size
    defs = ('<radialGradient id="a" cx=".5" cy=".45" r=".7"><stop offset="0" stop-color="#4d7a3d"/><stop offset=".55" stop-color="#1c3325"/><stop offset="1" stop-color="#0d1712"/></radialGradient>')
    c = draw(svg(w, h, f'<rect width="{w}" height="{h}" fill="url(#a)"/>', defs), w)
    quick = quick.resize((1120, round(1120 * quick.height / quick.width)), Image.LANCZOS)
    put(c, quick, ((w - quick.width) // 2, (h - quick.height) // 2), 20, "#000000", 40, .9)
    return c.convert("RGB")


def film(folder, width=1200):
    """The frames as they were taken, each shown for as long as it lasted."""
    files = sorted(folder.glob("*.png"))
    times, out, last = [int(f.stem.split("_")[1]) for f in files], [], None
    for f, t, t2 in zip(files, times, times[1:] + [times[-1] + 1100]):
        p = Image.open(f).convert("RGB")
        if last is not None and ImageChops.difference(p, last).getbbox() is None:
            out[-1][1] += t2 - t
            continue
        last = p
        small = p.resize((width, round(p.height * width / p.width)), Image.LANCZOS).convert("RGBA")
        small.putalpha(rounded(small.size, 14))
        out.append([small, t2 - t])
    out[0][0].save(OUT / "demo.webp", save_all=True, append_images=[p for p, _ in out[1:]], duration=[d for _, d in out], loop=0, quality=74, method=4, minimize_size=False)
    print(f"demo.webp {len(out)} frames, {sum(d for _, d in out) / 1000:.1f} s, {(OUT / 'demo.webp').stat().st_size // 1024} KB")


def main():
    for name, text in {"hero": hero(), "download": button("Download for Windows", True), "portable": button("Portable zip", False)}.items():
        (OUT / f"{name}.svg").write_text(text, encoding="utf8", newline="\n")
    if len(sys.argv) < 2:
        return
    only = sys.argv[2:]  # names of single pictures, to redraw just those
    src = Path(sys.argv[1])
    get = lambda n: Image.open(src / f"{n}.png").convert("RGB")
    keep(slices([get(f"library-{n}") for n in ("balatro", "hades", "elden", "cyberpunk", "horizon")]), "colours")
    keep(found([Image.open(src / "covers" / f"{n}.jpg") for n in ("elden", "obra", "tunic", "outer", "stars")]), "found")
    keep(window(get("game"), "#c9b500", strength=.36), "game")
    keep(sofa(get("couch"), get("phone")), "sofa")
    recap = get("recap")
    keep(window(recap, "#7d7a3a"), "recap")
    keep(window(desk(get("quick-launch"), recap.size), "#4d7a3d"), "quick-launch")
    if not only or "demo" in only:
        film(src / "film")


if __name__ == "__main__":
    main()
