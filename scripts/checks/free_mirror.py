"""«Зеркально по высоте» and the turning point, through real input.

- A wedge, «Расставить» → «Зеркально по высоте»: every corner goes to the same height counted from the other end
  (the slope now faces down), the block stays where it was; one undo step.
- A crate, the same: it hangs upside down in place (roll 180).
- «Повернуть» tool, a block: Alt+click near its corner puts the turning point on that corner (a cross shows it);
  «⟲ 90°» then turns the block about that corner, which stays put; Esc puts the point back in the middle.
Saved and opened again, the wedge is still upside down. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_mirror.py
"""
import fixlib as F
from fixlib import check

CRATE = 'models/props_junk/wood_crate001a.mdl'


def corners(e, bid):
    return sorted(tuple(round(v, 2) for v in c) for c in e.call(cmd='brush', op='corners', brush=bid)['corners'])


def vec(v):
    return [float(x) for x in (v.split() if isinstance(v, str) else v)]


def px(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def arrange(e, what):
    e.click('bar:arrange', frames=6)
    e.click(f'arrange:sel.{what}', frames=10)
    e.settle(8)


exe = F.setup()
e = F.Ed(exe, 'free_mirror')
try:
    e.new_map('mirror', size='small')
    e.call(cmd='tool', name='select')
    w = e.call(cmd='brush', op='box', lo=[-64, -64, 32], hi=[64, 64, 128], shape='wedge')['created']
    e.call(cmd='camera', pos=[300, -700, 420], ang=[25, 110])
    e.settle(8)
    e.call(cmd='brush', op='select', ids=[w])
    e.settle(6)
    c0 = corners(e, w)
    n0 = e.status()['undo']
    print(e.shot('wedge'))
    arrange(e, 'mirror_z')
    i = e.call(cmd='brush', op='info')
    w2 = (i.get('ids') or [w])[0]
    c1 = corners(e, w2)
    flipped = sorted((x, y, round(32 + 128 - z, 2)) for (x, y, z) in c0)
    check(c1 == flipped, f'every corner at the mirrored height: {c1} vs {flipped}')
    check(e.status()['undo'] == n0 + 1, 'one undo step')
    print(e.shot('wedge_flipped'))

    gx = 0
    r = e.call(cmd='place', model=CRATE, pos=[-400, 0, 64])
    crate = r.get('id') or (r.get('ids') or r.get('changed') or [None])[0]
    print('placed', r)
    e.call(cmd='brush', op='clear')
    e.call(cmd='select', ids=[crate])
    e.settle(6)
    o0 = next(x for x in e.call(cmd='list', expr=f'id={crate}', limit=1)['entities'])
    arrange(e, 'mirror_z')
    o1 = next(x for x in e.call(cmd='list', expr=f'id={crate}', limit=1)['entities'])
    ang = vec(o1.get('angles', [0, 0, 0]))
    print('crate after', o1)
    check(abs(ang[2] - 180) < 0.01 and abs(ang[0]) < 0.01, f'the crate hangs upside down: angles {ang}')
    check(all(abs(a - b) < 1.0 for a, b in zip(vec(o0['origin'])[:2], vec(o1['origin'])[:2])), f'in place: {o0["origin"]} -> {o1["origin"]}')

    # the turning point
    b = e.call(cmd='brush', op='box', lo=[200, -32, 0], hi=[328, 32, 64])['created']
    e.call(cmd='select', ids=[])
    e.call(cmd='brush', op='select', ids=[b])
    e.call(cmd='tool', name='rotate')
    e.settle(8)
    p0 = e.call(cmd='brush', op='info').get('turn_pivot')
    corner = (328, -32, 64)
    q = px(e, (corner[0] - 6, corner[1] + 6, corner[2]))
    e.inp({'move': q}, {'wait': 3}, {'key_down': 'Alt'}, {'click': 'left'}, {'key_up': 'Alt'}, frames=10)
    e.settle(8)
    p1 = e.call(cmd='brush', op='info').get('turn_pivot')
    check(p1 and [round(v) for v in p1] == list(corner), f'Alt+click near the corner puts the turning point on it: {p0} -> {p1}')
    print(e.shot('pivot'))
    e.click('brush:rot_l', frames=10)
    e.settle(8)
    i = e.call(cmd='brush', op='info')
    b2 = (i.get('ids') or [b])[0]
    cs = corners(e, b2)
    check(any(abs(x - 328) < 0.5 and abs(y + 32) < 0.5 for (x, y, z) in cs), 'the block turned about that corner: the corner stays')
    lo, hi = i['bounds']
    check(abs(lo[0] - 264) < 0.5 and abs(hi[0] - 328) < 0.5 and abs(lo[1] + 160) < 0.5 and abs(hi[1] + 32) < 0.5, f'and swung round it: {lo} {hi}')
    print(e.shot('turned_about_corner'))
    e.inp({'move': px(e, (0, 300, 0))}, {'wait': 4}, frames=4)
    e.key('Escape', frames=8)
    e.settle(6)
    p2 = e.call(cmd='brush', op='info').get('turn_pivot')
    mid = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2]
    check(p2 and abs(p2[0] - mid[0]) <= 16 and abs(p2[1] - mid[1]) <= 16, f'Esc puts the point back in the middle: {p2} (middle {mid})')

    st = e.status()
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or st.get('map') or st.get('path')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    got = e.call(cmd='brush', op='select', at=[0, 0, 80])
    bid = (got.get('ids') or [None])[0]
    check(bid is not None and corners(e, bid) == flipped, 'after opening again the wedge is still upside down')
finally:
    e.stop()
F.finish()
