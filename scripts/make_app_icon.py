"""Builds the program icons from the owner's emblem (assets/brand/emblem.png).

Writes assets/app/rusty_hammer.ico (16..256, embedded into the exe by build.rs),
assets/app/rusty_hammer.png (256, the window icon and the logo in the program) and
assets/app/rusty_hammer_small.png (64, without the plate, for the top bar).
At 32 px and below the plate with the letters is only a dark smudge, so those sizes
use a simplified drawing: the hammer on the gear without the plate.
Optional second argument: a folder for preview renders of every size.
"""
import sys
from pathlib import Path
from PIL import Image, ImageFilter

root = Path(__file__).resolve().parent.parent
src = Image.open(root / "assets/brand/emblem.png").convert("RGBA")
preview = Path(sys.argv[1]) if len(sys.argv) > 1 else None

# The source has a few faint pixels far from the gear; crop by solid alpha.
mask = src.split()[3].point(lambda a: 255 if a > 40 else 0)
x0, y0, x1, y1 = mask.getbbox()
side = max(x1 - x0, y1 - y0)
cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
pad = side * 0.01
full = src.crop((int(cx - side / 2 - pad), int(cy - side / 2 - pad), int(cx + side / 2 + pad), int(cy + side / 2 + pad)))


def simplified() -> Image.Image:
    """The plate is replaced by the gear rim: copy the rim from the top (the gear is symmetric)."""
    im = full.copy()
    w, h = im.size
    # the plate occupies the bottom middle; the gear tooth at the top is its mirror
    box = (int(w * 0.36), int(h * 0.80), int(w * 0.64), int(h * 0.97))
    top = im.transpose(Image.FLIP_TOP_BOTTOM).crop(box)
    im.paste(top, box[:2])
    return im


def shrink(im: Image.Image, s: int) -> Image.Image:
    # premultiplied alpha, so transparent black does not darken the edges
    out = im.convert("RGBa").resize((s, s), Image.LANCZOS, reducing_gap=3.0).convert("RGBA")
    if s <= 48:
        out = out.filter(ImageFilter.UnsharpMask(radius=0.6, percent=60, threshold=1))
    return out


small = simplified()
# at 16-20 px the teeth tips eat a quarter of the width; crop them so the hammer is bigger
w = small.size[0]
tiny = small.crop((int(w * 0.07), int(w * 0.07), int(w * 0.93), int(w * 0.93)))
sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
frames = {s: shrink(tiny if s <= 20 else small if s <= 32 else full, s) for s in sizes}

out = root / "assets/app"
frames[256].save(out / "rusty_hammer.png", optimize=True)
shrink(small, 64).save(out / "rusty_hammer_small.png", optimize=True)
frames[256].save(out / "rusty_hammer.ico", sizes=[(s, s) for s in sizes], append_images=[frames[s] for s in sizes if s != 256])

if preview:
    preview.mkdir(parents=True, exist_ok=True)
    for s, im in frames.items():
        im.save(preview / f"icon_{s}.png")
        bg = Image.new("RGBA", (s * 8, s * 8), (40, 40, 44, 255))
        big = im.resize((s * 8, s * 8), Image.NEAREST)
        bg.alpha_composite(big)
        bg.save(preview / f"icon_{s}_x8.png")
print("ok")
