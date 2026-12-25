"""Draws Cut's icon: a light rounded tile, sliced corner to corner, with the halves slipping apart."""
import sys
from PIL import Image, ImageChops, ImageDraw

S = 1024
TOP, BOTTOM = (250, 251, 255), (176, 190, 224)


def tile():
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle((132, 132, S - 132, S - 132), 210, fill=255)
    fill = Image.new("RGBA", (S, S))
    d = ImageDraw.Draw(fill)
    for y in range(S):
        k = y / S
        d.line((0, y, S, y), fill=tuple(int(a + (b - a) * k) for a, b in zip(TOP, BOTTOM)) + (255,))
    fill.putalpha(mask)
    return fill


def half(upper):
    # the slice runs from low left to high right; each half keeps its own side of it
    cut = Image.new("L", (S, S), 0)
    a, b, gap = (-200, 880), (S + 200, 144), 27
    s = -1 if upper else 1
    far = -2000 if upper else 3000
    ImageDraw.Draw(cut).polygon([(a[0], a[1] + s * gap), (b[0], b[1] + s * gap), (b[0], far), (a[0], far)], fill=255)
    t = tile()
    t.putalpha(ImageChops.multiply(t.getchannel("A"), cut))
    out = Image.new("RGBA", (S, S))
    # slipped along the slice
    out.alpha_composite(t.transform((S, S), Image.Transform.AFFINE, (1, 0, -46 * s, 0, 1, 24 * s)))
    return out


icon = Image.new("RGBA", (S, S))
low = half(False)
r, g, b, a = low.split()
low = Image.merge("RGBA", [c.point(lambda v: int(v * 0.80)) for c in (r, g, b)] + [a])
icon.alpha_composite(low)
icon.alpha_composite(half(True))
out = sys.argv[1]
icon.resize((256, 256), Image.Resampling.LANCZOS).save(out + "/icon.png")
icon.resize((256, 256), Image.Resampling.LANCZOS).save(out + "/icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
