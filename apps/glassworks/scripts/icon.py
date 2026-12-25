"""Draws the icon of Glassworks: four panes, one of them lifted."""
import sys
from PIL import Image, ImageDraw
S = 1024
TOP, BOTTOM = (250, 251, 255), (176, 190, 224)
def tile(box, k):
    m = Image.new("L", (S, S), 0); ImageDraw.Draw(m).rounded_rectangle(box, 96, fill=255)
    g = Image.new("RGBA", (S, S)); d = ImageDraw.Draw(g)
    for y in range(box[1], box[3]):
        t = (y - box[1]) / (box[3] - box[1])
        d.line((0, y, S, y), fill=tuple(int((a + (b - a) * t) * k) for a, b in zip(TOP, BOTTOM)) + (255,))
    g.putalpha(m); return g
icon = Image.new("RGBA", (S, S))
for b, k in (((148, 148, 494, 494), 1.0), ((530, 148, 876, 494), 0.62), ((148, 530, 494, 876), 0.62), ((530, 530, 876, 876), 0.82)):
    icon.alpha_composite(tile(b, k))
out = sys.argv[1]
icon.resize((512, 512), Image.Resampling.LANCZOS).save(out + "/icon-512.png")
icon.resize((64, 64), Image.Resampling.LANCZOS).save(out + "/icon-64.png")
icon.resize((256, 256), Image.Resampling.LANCZOS).save(out + "/icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
