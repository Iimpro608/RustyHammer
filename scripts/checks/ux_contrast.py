"""Text over the 3D view stays readable over white snow and over dark grass, through real input.

On a new snow map and then a new grass map: the label of the ground under the pointer and the size read-out
of a block being drawn. From each window shot the label's backing (the most common colour inside it) and
its text (the pixels farthest from the backing) are measured: the WCAG contrast must be at least 4.5:1,
and the backing must stay dark whatever ground lies under it.

usage: ux_contrast.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until
from PIL import Image

e = Ed()
e.wait_loaded()


def lum(c):
    def ch(v):
        v /= 255.0
        return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4
    return 0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def scale():
    """Window pixels per interface point: marks are in points, the shot in pixels. The runner ends the tag
    with the WF_SCALE it started the editor with."""
    try:
        return float(os.environ.get('WF_TAG', '').rsplit('_', 1)[-1])
    except ValueError:
        return 1.0


def measure(path, rect, ground_box):
    """Backing colour, text colour and their contrast inside rect; the ground's mean colour in ground_box."""
    im = Image.open(path).convert('RGB')
    k = scale()
    rect = [v * k for v in rect]
    ground_box = [v * k for v in ground_box]
    x0, y0, x1, y1 = [int(round(v)) for v in rect]
    # the border is a line of its own; the inside is backing and text
    crop = im.crop((x0 + 3, y0 + 3, x1 - 3, y1 - 3))
    px = list(crop.get_flattened_data())
    counts = {}
    for p in px:
        q = (p[0] // 4 * 4, p[1] // 4 * 4, p[2] // 4 * 4)
        counts[q] = counts.get(q, 0) + 1
    bg = max(counts, key=counts.get)
    far = sorted(px, key=lambda p: -abs(lum(p) - lum(bg)))
    # the core of the glyphs, not their anti-aliased rims
    core = far[:max(3, len(far) // 50)]
    txt = core[len(core) // 2]
    g = im.crop(tuple(int(v) for v in ground_box))
    gp = list(g.get_flattened_data())
    ground = tuple(sum(p[i] for p in gp) // max(1, len(gp)) for i in range(3))
    return bg, txt, ratio(bg, txt), ground


def view():
    return e.ui().get('view_rect') or [78, 38, 1228, 874]


for ground in ('snow', 'grass'):
    d = os.path.join(os.path.dirname(os.path.abspath(os.environ.get('WF_SHOTS', '.'))), 'maps', f'contrast_{ground}').replace(os.sep, '/')
    e.call(cmd='new_map', name=f'contrast_{ground}', size='small', ground=ground, time='day', dir=d, force=True)
    until(lambda: e.call(cmd='status').get('loaded') or e.call(cmd='status').get('state') == 'ready', 300)
    e.settle(10)
    # looking down at the ground so that it fills the view
    e.call(cmd='camera', pos=[0, -300, 400], ang=[60, 90])
    e.settle(30)
    v = view()
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]

    # the label of the ground under the pointer
    e.call(cmd='tool', name='select')
    e.settle(4)
    e.inp({'move': [mid[0] - 120, mid[1] - 60]}, {'wait': 3}, {'move': [mid[0] - 100, mid[1] - 50]}, frames=6)
    r = until(lambda: e.mark('surface_label'), 5)
    p = e.shot(f'{ground}_surface_label')
    if e.check(r is not None, f'{ground}: the ground label is shown over the view ({r})'):
        gb = (r[0], r[3] + 10, r[2], r[3] + 40)
        bg, txt, cr, gm = measure(p, r, gb)
        print(f'  {ground} label: backing {bg}, text {txt}, ground {gm}')
        e.check(cr >= 4.5, f'{ground}: ground label contrast {cr:.1f}:1 (>= 4.5)')
        e.check(lum(bg) < 0.03, f'{ground}: its backing stays dark over the ground ({bg}, ground {gm})')
    e.call(cmd='tool', name='select')
    e.inp({'key': 'Escape'}, frames=3)

    # the size of a block being drawn
    e.call(cmd='tool', name='block')
    e.settle(4)
    a, b = [mid[0] - 80, mid[1] + 40], [mid[0] + 60, mid[1] + 120]
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': b, 'frames': 10}}, {'wait': 3}, frames=4)
    r = e.mark('block:size')
    p = e.shot(f'{ground}_block_size')
    n0 = len(e.call(cmd='history')['undo'])
    e.inp({'release': 'left'}, frames=6)
    if e.check(r is not None, f'{ground}: the block size read-out is shown ({r})'):
        gb = (r[0], r[1] - 40, r[2], r[1] - 12)
        bg, txt, cr, gm = measure(p, r, gb)
        print(f'  {ground} block size: backing {bg}, text {txt}, ground {gm}')
        e.check(cr >= 4.5, f'{ground}: block size contrast {cr:.1f}:1 (>= 4.5)')
        e.check(lum(bg) < 0.03, f'{ground}: its backing stays dark ({bg}, ground {gm})')
    if len(e.call(cmd='history')['undo']) > n0:
        e.call(cmd='undo')
    e.call(cmd='tool', name='select')
    e.inp({'key': 'Escape'}, frames=3)

sys.exit(1 if e.done() else 0)
