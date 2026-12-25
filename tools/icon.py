"""Draws the Arcglow icon: a lit sign, a play mark cut into it, and its light on the wall below."""
from PIL import Image, ImageDraw, ImageFilter, ImageChops
import sys, os
N = 1024
S = 4  # drawn large, then scaled down for smooth edges

def lerp(a, b, t): return tuple(int(x + (y - x) * t) for x, y in zip(a, b))
def grad(size, top, bottom):
    g = Image.new("RGB", (1, size[1]))
    for y in range(size[1]): g.putpixel((0, y), lerp(top, bottom, y / (size[1] - 1)))
    return g.resize(size)
def mask(draw):
    m = Image.new("L", (N * S // 2, N * S // 2), 0)
    draw(ImageDraw.Draw(m), S / 2)
    return m.resize((N, N), Image.LANCZOS)

def icon(small=False):
    out = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    wall = mask(lambda d, k: d.rounded_rectangle([40*k, 40*k, 984*k, 984*k], 216*k, fill=255))
    base = grad((N, N), (46, 40, 58), (17, 16, 24)).convert("RGB")
    # Light falling from the sign onto the wall.
    x0, y0, x1, y1 = (128, 176, 896, 660) if not small else (104, 190, 920, 720)
    spill = Image.new("L", (N, N), 0)
    ImageDraw.Draw(spill).polygon([(x0 + 30, y1 - 60), (x1 - 30, y1 - 60), (x1 + 130, 1100), (x0 - 130, 1100)], fill=170)
    spill = spill.filter(ImageFilter.GaussianBlur(70))
    fall = Image.new("L", (1, N))
    for y in range(N): fall.putpixel((0, y), max(0, min(255, int(255 * (1 - (y - y1 + 60) / 430)))))
    spill = ImageChops.multiply(spill, fall.resize((N, N)))
    base.paste(Image.new("RGB", (N, N), (255, 150, 84)), mask=spill)
    glow = mask(lambda d, k: d.rounded_rectangle([(x0-6)*k, (y0-6)*k, (x1+6)*k, (y1+6)*k], 100*k, fill=230)).filter(ImageFilter.GaussianBlur(46))
    base.paste(Image.new("RGB", (N, N), (255, 138, 76)), mask=glow)
    sign = mask(lambda d, k: d.rounded_rectangle([x0*k, y0*k, x1*k, y1*k], 92*k, fill=255))
    base.paste(grad((N, N), (255, 252, 240), (255, 205, 140)), mask=sign)
    cx, cy, r = (x0 + x1) / 2 + 18, (y0 + y1) / 2, 142 if not small else 170
    def play(d, k):
        pts = [(cx - r * 0.72, cy - r), (cx + r * 0.98, cy), (cx - r * 0.72, cy + r)]
        w = 44
        inner = [(cx - r * 0.72 + w * .6, cy - r + w * 1.05), (cx + r * 0.98 - w * 1.2, cy), (cx - r * 0.72 + w * .6, cy + r - w * 1.05)]
        d.polygon([(x * k, y * k) for x, y in inner], fill=255)
        for i in range(3):
            a, b = inner[i], inner[(i + 1) % 3]
            d.line([a[0] * k, a[1] * k, b[0] * k, b[1] * k], fill=255, width=int(w * k))
            d.ellipse([(a[0] - w / 2) * k, (a[1] - w / 2) * k, (a[0] + w / 2) * k, (a[1] + w / 2) * k], fill=255)
    base.paste(Image.new("RGB", (N, N), (38, 25, 30)), mask=mask(play))
    out.paste(base, mask=wall)
    return out

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets")
big, little = icon(), icon(True)
big.resize((256, 256), Image.LANCZOS).save(os.path.join(here, "arcglow-256.png"))
big.save(os.path.join(here, "arcglow-1024.png"))
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
frames = [(little if s <= 40 else big).resize((s, s), Image.LANCZOS) for s in sizes]
frames[-1].save(os.path.join(here, "arcglow.ico"), sizes=[(s, s) for s in sizes], append_images=frames[:-1])
if len(sys.argv) > 1:
    sheet = Image.new("RGB", (620, 280), (240, 240, 240)); sheet.paste((32, 32, 36), (310, 0, 620, 280)); x = 10
    sheet.paste(big.resize((256, 256), Image.LANCZOS), (10, 12), big.resize((256, 256), Image.LANCZOS)); x = 330
    for s in (16, 24, 32, 48, 64): f = (little if s <= 40 else big).resize((s, s), Image.LANCZOS); sheet.paste(f, (x, 100), f); x += s + 14
    sheet.save(sys.argv[1])
