"""Draws the Rusty Hammer app icon: a rusty hammer on the editor's dark tile."""
import sys
from PIL import Image, ImageDraw

out_dir = sys.argv[1]
S = 1024


def rot(pts, cx, cy, deg):
    import math
    a = math.radians(deg)
    c, s = math.cos(a), math.sin(a)
    return [(cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c) for x, y in pts]


img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
# tile
d.rounded_rectangle([40, 40, S - 40, S - 40], radius=200, fill=(29, 31, 34, 255), outline=(68, 56, 36, 255), width=24)

cx, cy = S / 2 + 20, S / 2 + 70
ang = -40
# handle
handle = [(cx - 52, cy - 130), (cx + 52, cy - 130), (cx + 60, cy + 380), (cx - 60, cy + 380)]
d.polygon(rot(handle, cx, cy, ang), fill=(150, 98, 58, 255))
grain = [(cx - 14, cy - 80), (cx + 4, cy - 80), (cx + 6, cy + 340), (cx - 12, cy + 340)]
d.polygon(rot(grain, cx, cy, ang), fill=(120, 76, 44, 255))
grip = [(cx - 64, cy + 250), (cx + 64, cy + 250), (cx + 66, cy + 390), (cx - 66, cy + 390)]
d.polygon(rot(grip, cx, cy, ang), fill=(74, 50, 34, 255))
# head: a long block with a striking face on one side and a peen on the other
head = [(cx - 210, cy - 330), (cx + 190, cy - 330), (cx + 190, cy - 110), (cx - 210, cy - 110)]
d.polygon(rot(head, cx, cy, ang), fill=(176, 72, 40, 255))
face = [(cx + 190, cy - 360), (cx + 280, cy - 360), (cx + 280, cy - 80), (cx + 190, cy - 80)]
d.polygon(rot(face, cx, cy, ang), fill=(196, 92, 52, 255))
peen = [(cx - 210, cy - 310), (cx - 210, cy - 130), (cx - 330, cy - 180), (cx - 330, cy - 260)]
d.polygon(rot(peen, cx, cy, ang), fill=(150, 60, 34, 255))
# worn bright edge where it strikes (the editor's accent colour)
edge = [(cx + 258, cy - 360), (cx + 280, cy - 360), (cx + 280, cy - 80), (cx + 258, cy - 80)]
d.polygon(rot(edge, cx, cy, ang), fill=(226, 176, 92, 255))
top = [(cx - 210, cy - 330), (cx + 190, cy - 330), (cx + 190, cy - 296), (cx - 210, cy - 296)]
d.polygon(rot(top, cx, cy, ang), fill=(214, 112, 64, 255))
# rust spots
for (x, y, r) in [(-120, -250, 36), (60, -170, 26), (120, -270, 18), (-160, -150, 20)]:
    p = rot([(cx + x, cy + y)], cx, cy, ang)[0]
    d.ellipse([p[0] - r, p[1] - r, p[0] + r, p[1] + r], fill=(122, 46, 26, 255))

sizes = [256, 128, 64, 48, 32, 24, 16]
big = img.resize((256, 256), Image.LANCZOS)
big.save(f"{out_dir}/rusty_hammer.png")
img.resize((256, 256), Image.LANCZOS).save(f"{out_dir}/rusty_hammer.ico", sizes=[(s, s) for s in sizes])
print("ok")

