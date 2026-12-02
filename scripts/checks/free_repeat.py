"""Many copies at once, through real input.

Blocks: a block, Ctrl+D, the copy moved 3 m along X and turned 15 degrees by typing on its card; the chip «Ещё так
же» with 4 makes four more, each by the same move and turn from the one before; one Ctrl+Z takes all four away.
Then «Копии по кругу…»: a click on the ground for the centre, 6 in all, «Готово»: five copies stand on a circle
around the clicked point, 60 degrees apart.
Things: a named crate, Ctrl+D, the copy moved by its «Место» field; «Ещё так же» ×3 makes three more in a row,
each with a name of its own.
Saved and opened again: everything is still there. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_repeat.py
"""
import math

import fixlib as F
from fixlib import check

M = 52.4934
CRATE = 'models/props_junk/wood_crate001a.mdl'


def info(e):
    return e.call(cmd='brush', op='info')


def mid_of(e, bid):
    i = e.call(cmd='brush', op='select', ids=[bid])
    lo, hi = i['bounds']
    return [(lo[k] + hi[k]) / 2 for k in range(3)], (i.get('own') or {}).get('turn')


def vec(v):
    return [float(x) for x in (v.split() if isinstance(v, str) else v)]


def type_into(e, mark, text):
    e.click(mark, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(text)}, {'key': 'Enter'}, frames=8)
    e.settle(6)


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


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
e = F.Ed(exe, 'free_repeat')
try:
    e.new_map('rep', size='small')
    e.call(cmd='tool', name='select')
    g = ground_z(e, 0, 0)
    bid = e.call(cmd='brush', op='box', lo=[-32, -32, g], hi=[32, 32, g + 96])['created']
    e.call(cmd='camera', pos=[500, -1300, g + 900], ang=[35, 90])
    e.settle(10)
    e.call(cmd='brush', op='select', ids=[bid])
    e.settle(6)
    ctrl(e, 'd')
    copy = (info(e).get('ids') or [None])[0]
    check(copy and copy != bid, f'Ctrl+D made a copy: {copy}')
    # the copy stands beside its original: that is already a step to repeat
    check(e.rect('repeat:again') is not None, 'right after Ctrl+D «Ещё так же» is offered')
    m0, _ = mid_of(e, bid)
    e.call(cmd='brush', op='select', ids=[copy])
    e.settle(6)
    type_into(e, 'brush:place_x', f'{(m0[0] + 3 * M) / M:.2f}')
    type_into(e, 'brush:turn', '15')
    e.settle(4)
    check(e.rect('repeat:again') is not None, 'the copy moved and turned: «Ещё так же» is offered')
    type_into(e, 'repeat:more', '4')
    print(e.shot('ghosts'))
    n0 = e.status()['undo']
    e.click('repeat:again', frames=10)
    e.settle(8)
    check(e.status()['undo'] == n0 + 1, f'one undo step for all four ({n0} -> {e.status()["undo"]})')
    print(e.shot('again'))
    c1, _ = mid_of(e, copy)
    d = [c1[k] - m0[k] for k in range(3)]

    def compose(k):
        return [m0[i] + d[i] * k for i in range(3)]

    ok = True
    turns = []
    for k in range(6):
        p = compose(k)
        r = e.try_call(cmd='brush', op='select', at=p)
        if not r[0]:
            ok = False
            print('nothing at', p, r[1])
            continue
        lo, hi = r[1]['bounds']
        c = [(lo[i] + hi[i]) / 2 for i in range(3)]
        turns.append(round((r[1].get('own') or {}).get('turn', -1), 1))
        ok &= all(abs(c[i] - p[i]) <= 1.5 for i in range(3))
    check(ok and turns == [0.0, 15.0, 30.0, 45.0, 60.0, 75.0], f'six blocks 3 m apart, each turned 15 degrees more: {turns}')
    ctrl(e, 'z')
    r = e.try_call(cmd='brush', op='select', at=compose(3))
    check(not r[0] or not r[1].get('ids'), 'Ctrl+Z took the four copies away at once')
    r = e.try_call(cmd='brush', op='select', at=compose(1))
    check(r[0] and r[1].get('ids'), 'the moved copy stays after that Ctrl+Z')

    # a ring around a clicked point
    e.call(cmd='brush', op='select', ids=[bid])
    e.settle(6)
    e.click('repeat:ring', frames=6)
    check(e.rect('repeat:ring_wait') is not None, 'the ring asks for its centre')
    c = [m0[0], m0[1] + 6 * M, g]
    px = e.call(cmd='house', op='screen', pts=[c])['px'][0]
    e.click_at(px[0], px[1], frames=6)
    e.settle(4)
    st = e.call(cmd='repeat', info=True)
    centre = (st.get('ring') or {}).get('centre')
    check(centre and abs(centre[0] - c[0]) < 24 and abs(centre[1] - c[1]) < 24, f'the click set the centre: {centre} (aimed {c})')
    type_into(e, 'repeat:round', '6')
    print(e.shot('ring_ghosts'))
    n0 = e.status()['undo']
    e.click('repeat:ring_done', frames=10)
    e.settle(8)
    check(e.status()['undo'] == n0 + 1, 'the ring is one undo step')
    rad = math.hypot(m0[0] - centre[0], m0[1] - centre[1])
    good = 0
    for k in range(1, 6):
        a = math.atan2(m0[1] - centre[1], m0[0] - centre[0]) + math.radians(60 * k)
        p = [centre[0] + rad * math.cos(a), centre[1] + rad * math.sin(a), m0[2]]
        r = e.try_call(cmd='brush', op='select', at=p)
        if r[0] and r[1].get('ids'):
            lo, hi = r[1]['bounds']
            q = [(lo[i] + hi[i]) / 2 for i in range(3)]
            good += all(abs(q[i] - p[i]) <= 1.5 for i in range(3))
    check(good == 5, f'five copies on the circle, 60 degrees apart: {good}')
    print(e.shot('ring'))

    # things: a named crate, a copy moved by its card, three more
    e.call(cmd='brush', op='clear')
    gx = ground_z(e, -600, 0)
    r = e.call(cmd='place', model=CRATE, pos=[-600, 0, gx])
    crate = r.get('id') or (r.get('ids') or r.get('changed') or [None])[0]
    print('placed', r)
    e.call(cmd='set', ids=[crate], kv={'targetname': 'box_a'})
    e.call(cmd='select', ids=[crate])
    e.settle(6)
    ctrl(e, 'd')
    sel = e.status().get('selection') or []
    o0 = vec(next(x for x in e.call(cmd='list', expr=f'id={crate}', limit=1)['entities'])['origin'])
    type_into(e, 'axis:Место:1', f'{o0[1] + 80:.0f}')
    check(e.rect('repeat:again') is not None, 'a moved copy of a crate: «Ещё так же» is offered')
    type_into(e, 'repeat:more', '3')
    e.click('repeat:again', frames=10)
    e.settle(8)
    crates = [x for x in e.call(cmd='list', model=CRATE, limit=50)['entities']]
    ys = sorted(round(vec(x['origin'])[1]) for x in crates)
    names = [x.get('targetname') or x.get('name') for x in crates]
    check(len(crates) == 5 and all(abs(ys[k] - (o0[1] + 80 * k)) <= 1 for k in range(5)), f'five crates 80 apart: {ys}')
    check(sorted(names) == ['box_a', 'box_a_2', 'box_a_3', 'box_a_4', 'box_a_5'], f'each crate has a name of its own, counted on: {names}')
    print(e.shot('crates'))

    st = e.status()
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or st.get('map') or st.get('path')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    crates2 = e.call(cmd='list', model=CRATE, limit=50)['entities']
    check(len(crates2) == 5, f'after opening again: {len(crates2)} crates')
    r = e.try_call(cmd='brush', op='select', at=compose(1))
    check(r[0] and r[1].get('ids'), 'after opening again: the moved copy is there')
finally:
    e.stop()
F.finish()
