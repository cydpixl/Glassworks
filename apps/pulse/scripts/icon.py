"""Draws Pulse's icon: a light rounded tile with a heartbeat cut through it."""
import sys
from PIL import Image, ImageChops, ImageDraw

S = 1024
TOP, BOTTOM = (250, 251, 255), (176, 190, 224)
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((132, 132, S - 132, S - 132), 210, fill=255)
beat = [(60, 540), (330, 540), (408, 420), (500, 742), (610, 280), (690, 540), (964, 540)]
line = Image.new("L", (S * 2, S * 2), 0)
d = ImageDraw.Draw(line)
pts = [(x * 2, y * 2) for x, y in beat]
d.line(pts, fill=255, width=116, joint="curve")
for x, y in pts:
    d.ellipse((x - 58, y - 58, x + 58, y + 58), fill=255)
line = line.resize((S, S), Image.Resampling.LANCZOS)
fill = Image.new("RGBA", (S, S))
d = ImageDraw.Draw(fill)
for y in range(S):
    k = y / S
    d.line((0, y, S, y), fill=tuple(int(a + (b - a) * k) for a, b in zip(TOP, BOTTOM)) + (255,))
fill.putalpha(ImageChops.multiply(mask, ImageChops.invert(line)))
# the lower half sits a shade deeper, as in the other icons
low = Image.new("L", (S, S), 0)
ImageDraw.Draw(low).polygon([(60, 540), *beat[1:], (S, S), (0, S)], fill=255)
dark = Image.merge("RGBA", [c.point(lambda v: int(v * 0.80)) for c in fill.split()[:3]] + [fill.getchannel("A")])
icon = Image.composite(dark, fill, low)
out = sys.argv[1]
icon.resize((512, 512), Image.Resampling.LANCZOS).save(out + "/icon-512.png")
icon.resize((64, 64), Image.Resampling.LANCZOS).save(out + "/icon-64.png")
icon.resize((256, 256), Image.Resampling.LANCZOS).save(out + "/icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
