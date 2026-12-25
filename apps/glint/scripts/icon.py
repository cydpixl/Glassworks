"""Draws Glint's icon: a light rounded tile with a lens cut out of it, and a glint in the lens."""
import sys
from PIL import Image, ImageChops, ImageDraw

S, K = 1024, 2
TOP, BOTTOM = (250, 251, 255), (176, 190, 224)
def shape(draw):
    m = Image.new("L", (S * K, S * K), 0)
    draw(ImageDraw.Draw(m), lambda *v: tuple(x * K for x in v))
    return m.resize((S, S), Image.Resampling.LANCZOS)
tile = shape(lambda d, k: d.rounded_rectangle(k(132, 132, S - 132, S - 132), 210 * K, fill=255))
def lens(d, k):
    d.ellipse(k(262, 262, 762, 762), fill=255)
    d.ellipse(k(338, 338, 686, 686), fill=0)
def star(d, k):
    # four soft points
    c, r = (512, 512), 138
    p = []
    import math
    for i in range(720):
        a = math.radians(i / 2)
        q = r * (abs(math.cos(a)) ** 0.62 + abs(math.sin(a)) ** 0.62) ** (-1 / 0.62)
        p.append((K * (c[0] + q * math.cos(a)), K * (c[1] + q * math.sin(a))))
    d.polygon(p, fill=255)
ring, glint = shape(lens), shape(star)
fill = Image.new("RGBA", (S, S))
d = ImageDraw.Draw(fill)
for y in range(S):
    k = y / S
    d.line((0, y, S, y), fill=tuple(int(a + (b - a) * k) for a, b in zip(TOP, BOTTOM)) + (255,))
fill.putalpha(ImageChops.multiply(tile, ImageChops.invert(ring)))
# the inside of the lens sits a shade deeper, as in the other icons
low = shape(lambda d, k: d.ellipse(k(300, 300, 724, 724), fill=255))
dark = Image.merge("RGBA", [c.point(lambda v: int(v * 0.62)) for c in fill.split()[:3]] + [fill.getchannel("A")])
icon = Image.composite(dark, fill, low)
icon.paste((255, 255, 255, 255), (0, 0), glint)
out = sys.argv[1]
icon.resize((512, 512), Image.Resampling.LANCZOS).save(out + "/icon-512.png")
icon.resize((64, 64), Image.Resampling.LANCZOS).save(out + "/icon-64.png")
icon.resize((256, 256), Image.Resampling.LANCZOS).save(out + "/icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
# phones round the corners themselves
def solid(n, name):
    b = Image.new("RGB", (S, S), (9, 10, 14))
    i = icon.resize((820, 820), Image.Resampling.LANCZOS)
    b.paste(i, (102, 102), i)
    b.resize((n, n), Image.Resampling.LANCZOS).save(f"{sys.argv[2]}/{name}.png")
solid(180, "icon-180"); solid(192, "icon-192"); solid(512, "icon-512")
