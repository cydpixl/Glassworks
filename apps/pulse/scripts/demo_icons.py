"""Icons for the made-up programs of PULSE_DEMO=1. Run from the pulse folder."""
from PIL import Image, ImageDraw
import math, sys, os
N = 384
def grad(a, b):
    g = Image.new('RGB', (1, N))
    for y in range(N): g.putpixel((0, y), tuple(int(p + (q - p) * y / N) for p, q in zip(a, b)))
    return g.resize((N, N))
def tile(name, a, b, draw):
    im = grad(a, b).convert('RGBA'); m = Image.new('L', (N, N)); ImageDraw.Draw(m).rounded_rectangle((16, 16, N - 16, N - 16), 88, fill=255)
    top = Image.new('RGBA', (N, N)); draw(ImageDraw.Draw(top)); im.alpha_composite(top); im.putalpha(m)
    im.resize((64, 64), Image.LANCZOS).save(f'scripts/demo-icons/{name}.png')
W = (255, 255, 255, 255)
def meadow(d):
    d.ellipse((230, 70, 310, 150), fill=(255, 240, 180, 255)); d.polygon([(0, 384), (0, 280), (130, 150), (260, 300), (384, 384)], fill=(255, 255, 255, 235)); d.polygon([(140, 384), (270, 200), (384, 310), (384, 384)], fill=(255, 255, 255, 150))
def atelier(d):
    d.line((110, 280, 260, 110), fill=W, width=44); d.ellipse((76, 236, 156, 316), fill=(255, 225, 120, 255)); d.ellipse((238, 88, 282, 132), fill=W)
def courier(d):
    d.rounded_rectangle((84, 100, 300, 250), 56, fill=W); d.polygon([(130, 235), (130, 312), (206, 240)], fill=W)
def backup(d):
    d.arc((92, 92, 292, 292), -60, 220, fill=W, width=36); d.polygon([(200, 60), (290, 118), (200, 170)], fill=W); d.rectangle((174, 150, 210, 210), fill=W); d.rectangle((174, 190, 246, 222), fill=W)
def lamp(d):
    d.ellipse((112, 80, 272, 240), fill=W); d.rounded_rectangle((152, 230, 232, 306), 20, fill=(255, 255, 255, 190))
def edge(d):
    d.ellipse((82, 82, 302, 302), outline=W, width=24); d.ellipse((142, 82, 242, 302), outline=W, width=20); d.line((86, 192, 298, 192), fill=W, width=20)
tile('meadow', (90, 200, 140), (20, 110, 110), meadow); tile('atelier', (240, 110, 130), (150, 50, 150), atelier)
tile('courier', (110, 130, 250), (70, 70, 200), courier); tile('backupbuddy', (245, 160, 70), (210, 90, 50), backup)
tile('lamplight', (250, 200, 80), (230, 130, 40), lamp); tile('msedge', (70, 170, 230), (30, 90, 190), edge)
for n, p in (('pulse', 'assets/icon-512.png'), ('stow', sys.argv[1] + '/assets/icon-512.png'), ('reel', sys.argv[2] + '/assets/icon-512.png'), ('cut', '../cut/assets/icon.png')):
    Image.open(p).convert('RGBA').resize((64, 64), Image.LANCZOS).save(f'scripts/demo-icons/{n}.png')
