"""Thin flat models set down on a surface stay fully above it, through real input.

A model with a face looking up at its very bottom (a rug, a sheet of cardboard, a clipboard, a floor ornament)
used to be set with that face exactly in the floor's plane, where the floor hid it or it flickered. It now rests
FLAT_LIFT (0.5 unit) above the surface; an ordinary model still rests on it.

For several thin base-game models and a crate for comparison, on flat ground, on the slope of a hill, on top of a
block and on a roof slab over open ground:
- «На землю» by the End key: the model's bottom against the highest surface under its footprint (heights measured
  before the model was there);
- placing from the catalogue by a click in the view: the same rule;
- dragging it along the ground with «скользить по поверхности» on: the same rule at its new place.
Frames from a low camera are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python thin_ground.py
"""
import math, time

import fixlib as F
from fixlib import check

LIFT = 0.5
THIN = ['models/props_junk/garbage_carboard002a.mdl', 'models/props_lab/clipboard.mdl', 'models/props_junk/garbage_newspaper001a.mdl']
THICK = 'models/props_junk/wood_crate001a.mdl'
# each has a face looking up within 1 unit of its bottom (the newspaper's crumpled sheet too)
FLAT = set(THIN)


def ground_z(e, x, y, top=4000):
    r = e.call(cmd='raycast', **{'from': [x, y, top], 'dir': [0, 0, -1]})
    return r['point'][2] if r.get('hit') and not r.get('entity') else None


def foot(box, flat=True):
    (x0, y0, _), (x1, y1, _) = box
    cx, cy, hx, hy = (x0 + x1) / 2, (y0 + y1) / 2, (x1 - x0) / 2, (y1 - y0) / 2
    pts = [(cx, cy)]
    for sx, sy in ((1, 1), (-1, 1), (1, -1), (-1, -1)):
        pts.append((cx + sx * hx * 0.6, cy + sy * hy * 0.6))
        if flat:
            pts.append((cx + sx * hx * 0.67, cy + sy * hy * 0.67))
    for sx, sy in ((0.95, 0), (-0.95, 0), (0, 0.95), (0, -0.95)) if flat else ():
        pts.append((cx + sx * hx, cy + sy * hy))
    return pts


def ent(e, i):
    return next(x for x in e.call(cmd='list', expr=f'id={i}', limit=1)['entities'] if x['id'] == i)


def expect(model):
    return LIFT if model in FLAT else 0.0


def judge(e, what, model, i, shot=None):
    """The model's bottom against the highest surface under its footprint; the model is deleted first so that the
    heights are those of the surface alone. A frame from a low camera before that when `shot` names one."""
    b = ent(e, i)['box']
    if shot:
        low_shot(e, shot, b)
    e.call(cmd='delete', ids=[i])
    e.settle(3)
    pts = foot(b, model in FLAT)
    if model not in FLAT and what.startswith('catalogue'):
        # an ordinary model is set where the cursor points, its middle on the surface; only a flat one looks at
        # its whole footprint; the model's origin is not quite the middle of its box
        pts = pts[:1]
        tol = 1.0
    else:
        tol = 0.15
    hs = [h for h in (ground_z(e, x, y) for x, y in pts) if h is not None]
    g = max(hs) if hs else None
    want = expect(model)
    ok = g is not None and abs((b[0][2] - g) - want) < tol
    check(ok, f'{what}: {model.split("/")[-1]} bottom {b[0][2]:.2f}, surface {g if g is None else round(g, 2)}, gap {None if g is None else round(b[0][2] - g, 2)} (want {want})')
    return b

def low_shot(e, name, b):
    cx, cy = (b[0][0] + b[1][0]) / 2, (b[0][1] + b[1][1]) / 2
    z = b[0][2]
    e.call(cmd='camera', pos=[cx - 70, cy, z + 9], ang=[6, 0])
    e.settle(6)
    e.shot(name)


def end_key(e, i):
    e.call(cmd='select', ids=[i])
    e.settle(3)
    e.inp({'move': [700, 300]}, {'key': 'End'}, frames=8)


def main():
    exe = F.setup({'surface_snap': True})
    e = F.Ed(exe, 'thin_ground')
    try:
        e.new_map('thin', size='small')
        F.until(lambda: (e.status().get('catalog') or {}).get('ready'), 180, 1)
        e.call(cmd='tool', name='select')
        # surfaces: flat ground at x=-1200, a hill at x=0, a block at x=1200, a roof slab at -1200, 600
        g0 = ground_z(e, -1200, -600)
        r = e.call(cmd='disp', op='stamp_apply', pos=[0, -600], kind='hill', size=400, strength=40.0)
        check(r.get('moved'), f'a hill was raised ({r})')
        gb = ground_z(e, 1200, -600)
        e.call(cmd='brush', op='box', lo=[1100, -700, gb - 8], hi=[1300, -500, gb + 64])
        gr = ground_z(e, -1200, 600)
        e.call(cmd='brush', op='box', lo=[-1350, 450, gr + 240], hi=[-1050, 750, gr + 248])
        e.settle(10)
        # a point on the hill's flank
        flank = (200, -600)
        sl = [ground_z(e, flank[0] + d, flank[1]) for d in (-20, 20)]
        check(None not in sl and g0 is not None and min(sl) > g0 + 20 and abs(sl[1] - sl[0]) > 10, f'the flank is raised and slopes (over 14 degrees): {sl}, flat ground {g0}')
        surf = {
            'flat': ((-1200, -600), None),
            'slope': (flank, None),
            'block': ((1200, -600), None),
            'roof': ((-1200, 600), gr + 248),
        }
        k = 0
        for model in THIN + [THICK]:
            for name, ((x, y), top) in surf.items():
                start = (top if top is not None else ground_z(e, x, y)) + 60
                i = e.call(cmd='place', model=model, pos=[x + 40 * (k % 3) - 40, y, start], ground=False)['id']
                k += 1
                end_key(e, i)
                shot = f'end_{name}_{model.split("/")[-1][:-4]}' if model in (THIN[0], THICK) else None
                judge(e, f'End on {name}', model, i, shot)

        # catalogue: the model picked and set down by a click on flat ground and on the block
        for model in (THIN[0], THICK):
            for name, (x, y) in (('flat', (-1200, -300)), ('slope', flank), ('block', (1200, -600))):
                e.call(cmd='tool', name='place', model=model)
                z = ground_z(e, x, y)
                e.call(cmd='camera', pos=[x, y, z + 400], ang=[89.5, 0])
                e.settle(8)
                n0 = len(e.call(cmd='list', expr=f'model~{model.split("/")[-1][:-4]}', limit=50)['entities'])
                e.click_at(800, 450, frames=8)
                lst = e.call(cmd='list', expr=f'model~{model.split("/")[-1][:-4]}', limit=50)['entities']
                check(len(lst) == n0 + 1, f'catalogue click on {name} placed one {model.split("/")[-1]} ({n0} -> {len(lst)})')
                if len(lst) == n0 + 1:
                    i = max(x['id'] for x in lst)
                    judge(e, f'catalogue click on {name}', model, i, f'place_{name}_{model.split("/")[-1][:-4]}')
                e.key('Escape')
                e.call(cmd='tool', name='select')

        # dragging: a thin model on the hill's flank dragged across the slope
        model = THIN[0]
        z = ground_z(e, -220, -600)
        i = e.call(cmd='place', model=model, pos=[-220, -600, z], ground=True)['id']
        e.call(cmd='camera', pos=[-20, -600, z + 900], ang=[89.5, 0])
        e.settle(8)
        e.call(cmd='select', clear=True)
        e.click_at(800, 450, frames=6)
        hit = None
        # the camera looks straight down 200 units beside it: find it by clicking
        for px in range(560, 1040, 20):
            for py in range(250, 650, 20):
                e.call(cmd='select', clear=True)
                e.click_at(px, py, frames=3)
                if e.status().get('selection_count') == 1 and ent(e, i).get('selected'):
                    hit = (px, py)
                    break
            if hit:
                break
        check(hit is not None, f'the thin model found under the cursor at {hit}')
        if hit:
            o0 = ent(e, i)['origin']
            e.inp({'move': list(hit)}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [hit[0] + 160, hit[1]], 'frames': 20}}, {'wait': 3}, {'release': 'left'}, frames=8)
            o1 = ent(e, i)['origin']
            check(math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 50, f'the drag moved it ({o0} -> {o1})')
            judge(e, 'dragged along the ground', model, i, 'drag')
    finally:
        e.stop()
    F.finish()


if __name__ == '__main__':
    main()
