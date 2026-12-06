"""Painting faces and replacing a material everywhere, through real input, in «Грани».

- «Кисть» with no material yet opens the catalogue; a picked tile loads the brush.
- A click on a face paints it; a drag across the tops of two blocks paints both; each stroke is one undo step and
  Ctrl+Z takes the whole drag back.
- Alt+click on a face loads its material into the brush.
- One face selected, «Заменить везде на карте…», a tile in the catalogue: the card tells how many faces of the map
  will change before anything does; «Заменить» changes exactly those, in one undo step.
Saved and opened again, the materials are still there. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_paint.py
"""
import re

import fixlib as F
from fixlib import check


def mats(e, bid):
    t = e.call(cmd='brush', op='text', brush=bid)['text']
    return [m.lower() for m in re.findall(r'"material" "([^"]+)"', t)]


def top_side(e, bid):
    # the side whose plane points all lie at the top
    t = e.call(cmd='brush', op='text', brush=bid)['text']
    zs = []
    for i, pl in enumerate(re.findall(r'"plane" "([^"]+)"', t)):
        pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([^)]+)\)', pl)]
        zs.append((min(p[2] for p in pts), max(p[2] for p in pts), i))
    top = max(z[1] for z in zs)
    return next(i for (a, b, i) in zs if a == b == top)


def px(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def tiles(e):
    return [k for k in e.rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map')]


def pick_tile(e, word, skip=()):
    e.click('mat:search', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    e.settle(10)
    names = [t for t in F.until(lambda: tiles(e), 10) or [] if t[4:] not in skip]
    if not names:
        return None
    e.click(names[0], frames=8)
    e.settle(6)
    return names[0][4:]


def undo_n(e):
    return e.status()['undo']


exe = F.setup()
e = F.Ed(exe, 'free_paint')
try:
    e.new_map('paint', size='small')
    ids = []
    for k in range(3):
        x = -160 + k * 128
        ids.append(e.call(cmd='brush', op='box', lo=[x - 48, -48, 0], hi=[x + 48, 48, 64])['created'])
    before = {b: mats(e, b) for b in ids}
    print('start materials', before[ids[0]][:2])
    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', pos=[-32, -520, 520], ang=[45, 90])
    e.call(cmd='tool', name='faces')
    e.settle(10)
    check(e.rect('face:paint') is not None, '«Кисть» is on the faces card')
    e.click('face:paint', frames=8)
    check(e.rect('mat:search') is not None, 'with no material yet «Кисть» opens the catalogue')
    m1 = pick_tile(e, 'brick')
    fi = e.call(cmd='face', op='info')
    check(m1 and fi.get('paint') == m1, f'the picked tile loads the brush: {fi.get("paint")} ({m1})')
    print(e.shot('brush_on'))

    # one click
    n0 = undo_n(e)
    a = px(e, (-160, 0, 64))
    e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=10)
    e.settle(8)
    s0 = top_side(e, ids[0])
    check(mats(e, ids[0])[s0] == m1.lower(), f'a click paints the top of the first block: {mats(e, ids[0])[s0]}')
    check(sum(1 for m in mats(e, ids[0]) if m == m1.lower()) == 1, 'only that face')
    check(undo_n(e) == n0 + 1, 'one undo step for the click')

    # one drag across the next two
    n1 = undo_n(e)
    b, c = px(e, (-32, 0, 64)), px(e, (96, 0, 64))
    e.inp({'move': b}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': c, 'frames': 20}}, {'wait': 4}, {'release': 'left'}, frames=12)
    e.settle(10)
    painted = [mats(e, x)[top_side(e, x)] == m1.lower() for x in ids[1:]]
    check(all(painted), f'a drag paints both tops it passes: {painted}')
    check(undo_n(e) == n1 + 1, f'the drag is one undo step ({n1} -> {undo_n(e)})')
    print(e.shot('painted'))
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(8)
    back = [mats(e, x)[top_side(e, x)] == before[x][top_side(e, x)] for x in ids[1:]]
    check(all(back), f'Ctrl+Z takes the whole drag back: {back}')
    check(mats(e, ids[0])[s0] == m1.lower(), 'the click before it stays')

    # Alt+click loads the brush from a face
    side_px = px(e, (-160, -48, 32))
    e.inp({'move': side_px}, {'wait': 3}, {'key_down': 'Alt'}, {'click': 'left'}, {'key_up': 'Alt'}, frames=10)
    e.settle(8)
    fi = e.call(cmd='face', op='info')
    check((fi.get('paint') or '').lower() == before[ids[0]][0], f'Alt+click takes the face\'s material into the brush: {fi.get("paint")}')

    # replace everywhere: the start material is on every face but the painted one
    e.click('face:paint', frames=8)
    check(e.call(cmd='face', op='info').get('paint') is None, '«Кисть» off again')
    e.inp({'move': side_px}, {'wait': 3}, {'click': 'left'}, frames=10)
    e.settle(8)
    old = before[ids[0]][0]
    expect = sum(1 for x in ids for m in mats(e, x) if m == old)
    e.click('face:replace', frames=8)
    m2 = pick_tile(e, 'concrete', skip=(m1,))
    e.settle(6)
    fi = e.call(cmd='face', op='info')
    rep = fi.get('replace') or {}
    check(rep.get('faces') == expect and e.rect('face:replace_note') is not None, f'the card tells how many faces before changing: {rep} (expected {expect})')
    check(all(m == old or m == m1.lower() for x in ids for m in mats(e, x)), 'nothing changed before «Заменить»')
    print(e.shot('replace_ask'))
    n2 = undo_n(e)
    e.click('face:replace_go', frames=10)
    e.settle(8)
    now = [m for x in ids for m in mats(e, x)]
    check(now.count(m2.lower()) == expect and old not in now, f'every face of {old} became {m2}: {now.count(m2.lower())}/{expect}')
    check(undo_n(e) == n2 + 1, 'the replacement is one undo step')
    print(e.shot('replaced'))

    st = e.status()
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or st.get('map') or st.get('path')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    got = e.call(cmd='brush', op='select', at=[-160, 0, 32])
    bid = (got.get('ids') or [None])[0]
    ms = mats(e, bid) if bid else []
    check(ms.count(m1.lower()) == 1 and ms.count(m2.lower()) == len(ms) - 1, f'after opening again: {ms}')
finally:
    e.stop()
F.finish()
