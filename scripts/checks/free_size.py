"""Exact size and place of a block, typed on its card in metres, through real input.

On a new map a block is made and selected; then, by clicks and typing into the card's fields:
- «Ширина», «Глубина», «Высота»: the block takes that size, the middle stays put, the bottom stays down;
- «Над землёй»: the bottom stands that high over the ground under it;
- «Поворот»: the block turns about its middle; then «Ширина» stretches it along its own turn;
- «Место X»: the middle goes there;
- each typed field is one undo step, and Ctrl+Z takes back the last one;
- two blocks selected: «Над землёй» lifts both together.
The map is saved and opened again: the sizes are still there. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_size.py
"""
import os

import fixlib as F
from fixlib import check

M = 52.4934


def info(e):
    return e.call(cmd='brush', op='info')


def box(i):
    lo, hi = i['bounds']
    return lo, hi


def undo_n(e):
    return e.status()['undo']


def type_into(e, mark, text):
    e.click(mark, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(text)}, {'key': 'Enter'}, frames=8)
    e.settle(6)


def near(a, b, tol=1.01):
    return abs(a - b) <= tol


def ground_z(e, x, y):
    # straight down from above, past things standing in the way (the sun's marker hangs high)
    top = 4000
    for _ in range(8):
        r = e.call(cmd='raycast', **{'from': [x, y, top], 'dir': [0, 0, -1]})
        if not r.get('hit'):
            return 0.0
        if not r.get('entity'):
            return r['point'][2]
        top = r['point'][2] - 1
    return 0.0


exe = F.setup()
e = F.Ed(exe, 'free_size')
try:
    d = F.MAPS + '/size'
    e.new_map('size', size='small')
    e.call(cmd='tool', name='select')
    g = ground_z(e, 0, 0)
    g2 = ground_z(e, 400, 0)
    print('ground', g, g2)
    i = e.call(cmd='brush', op='box', lo=[-64, -32, g], hi=[64, 32, g + 64])
    bid = i['created']
    e.call(cmd='camera', pos=[0, -700, g + 420], ang=[30, 90])
    e.settle(10)
    e.call(cmd='brush', op='select', ids=[bid])
    e.settle(8)
    for k in ('brush:width', 'brush:depth', 'brush:height', 'brush:above', 'brush:turn', 'brush:place_x', 'brush:place_y'):
        check(e.rect(k) is not None, f'the card shows {k}')
    print(e.shot('card'))

    n0 = undo_n(e)
    type_into(e, 'brush:width', '4')
    lo, hi = box(info(e))
    w = round(4 * M)
    check(near(hi[0] - lo[0], w) and near(lo[0] + hi[0], 0, 1.01), f'width 4 m: {w} units about the middle: x {lo[0]}..{hi[0]}')
    check(undo_n(e) == n0 + 1, f'one undo step for the width ({n0} -> {undo_n(e)})')

    type_into(e, 'brush:depth', '2.5')
    lo, hi = box(info(e))
    check(near(hi[1] - lo[1], 2.5 * M, 1.6) and near(lo[1] + hi[1], 0, 1.01), f'depth 2.5 m: y {lo[1]}..{hi[1]}')

    type_into(e, 'brush:height', '1')
    lo, hi = box(info(e))
    check(near(lo[2], g, 0.01) and near(hi[2] - lo[2], M, 0.6), f'height 1 m, bottom stays: z {lo[2]}..{hi[2]}')

    type_into(e, 'brush:above', '1')
    lo, hi = box(info(e))
    i = info(e)
    check(near(lo[2] - g, M, 0.6), f'1 m above the ground: bottom {lo[2]}, ground {g}')
    print(e.shot('sized'))

    type_into(e, 'brush:turn', '30')
    i = info(e)
    own = i.get('own') or {}
    check(own and near(own['turn'], 30.0, 0.1), f'turned 30 degrees: {own}')
    lo, hi = box(i)
    check(near((lo[0] + hi[0]) / 2, 0, 1.0) and near((lo[1] + hi[1]) / 2, 0, 1.0), f'turned about its middle: {lo} {hi}')
    type_into(e, 'brush:width', '3')
    own = info(e).get('own') or {}
    check(own and near(own['size'][0], 3 * M, 0.2) and near(own['turn'], 30.0, 0.1) and near(own['size'][1], 2.5 * M, 1.6), f'width 3 m along its own turn: {own}')
    print(e.shot('turned'))

    n1 = undo_n(e)
    type_into(e, 'brush:place_x', '5')
    lo, hi = box(info(e))
    check(near((lo[0] + hi[0]) / 2, 5 * M, 1.0), f'middle at X 5 m: {(lo[0] + hi[0]) / 2}')
    check(undo_n(e) == n1 + 1, 'one undo step for the place')
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    e.settle(6)
    e.call(cmd='brush', op='select', ids=[bid])
    e.settle(4)
    lo, hi = box(info(e))
    check(near((lo[0] + hi[0]) / 2, 0, 1.0), f'Ctrl+Z takes the place back: middle x {(lo[0] + hi[0]) / 2}')

    # two blocks: «Над землёй» lifts both
    j = e.call(cmd='brush', op='box', lo=[368, -32, g2], hi=[432, 32, g2 + 64])
    b2 = j['created']
    e.call(cmd='brush', op='select', ids=[bid, b2])
    e.settle(6)
    check(e.rect('brush:width') is not None and e.rect('brush:above') is not None, 'two selected: the width of both together and «Над землёй»')
    lo0 = {x: box(e.call(cmd='brush', op='select', ids=[x]))[0][2] for x in (bid, b2)}
    e.call(cmd='brush', op='select', ids=[bid, b2])
    e.settle(6)
    type_into(e, 'brush:above', '2')
    lo1 = {x: box(e.call(cmd='brush', op='select', ids=[x]))[0][2] for x in (bid, b2)}
    dz = [lo1[x] - lo0[x] for x in (bid, b2)]
    check(near(dz[0], dz[1], 0.01) and dz[0] != 0, f'both lifted together: {dz}')
    check(near(min(lo1[bid] - g, lo1[b2] - g2), 2 * M, 0.6), f'the lower one 2 m over its ground: {lo1}')

    # save, open again
    sizes = {}
    e.call(cmd='brush', op='select', ids=[bid])
    sizes['own'] = info(e)['own']
    sizes['box'] = box(info(e))
    st = e.status()
    path = st.get('map') or st.get('path')
    r = e.call(cmd='save')
    print('saved', r if not isinstance(r, dict) else r.get('path'), path)
    path = (r.get('path') if isinstance(r, dict) else None) or path
    e.call(cmd='open', path=path)
    e.wait_loaded()
    lo, hi = sizes['box']
    mid = [(lo[k] + hi[k]) / 2 for k in range(3)]
    e.call(cmd='brush', op='select', at=mid)
    e.settle(6)
    i = info(e)
    check(i.get('own') and near(i['own']['size'][0], sizes['own']['size'][0], 0.05) and near(i['own']['turn'], 30.0, 0.1), f'after opening again: {i.get("own")} (was {sizes["own"]})')
    print(e.shot('reopened'))
finally:
    e.stop()
F.finish()
