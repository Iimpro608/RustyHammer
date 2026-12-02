"""Stage 6c with «Строить»: a hand edit of a built wall («В сущность» from the card) turns the wall into plain
brushes in the same undo step and says so; every brush of the wall leaves the recipe together, nothing stays
behind in the part; Ctrl+Z gives the wall back to «Строить» with its brushes. A released wall with a door
leaf keeps the door prop but drops its `rh_leaf` key in the same step, and Ctrl+Z puts the key back."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])


def say(e):
    return str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')


def info(e):
    return e.call(cmd='house', op='info')


def parts(e):
    return info(e).get('parts') or []


def new_wall(e, had, a, b):
    e.call(cmd='house', op='wall', a=a, b=b)
    walls = [p for p in parts(e) if p.get('ent') not in had and p.get('kind') == 'wall']
    return walls[0] if len(walls) == 1 else None


def release(e, sid):
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(8)
    e.click('brush:tie', frames=8)
    e.settle(6)


def undo(e):
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)


e = Ed('s6c7')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(6)

    # 1. a plain wall
    had = {p.get('ent') for p in parts(e)}
    # a wall on open ground also gets a plinth part, so the reply's first entity is not always the wall
    w = new_wall(e, had, [-8400, 11500], [-8150, 11500])
    ent = w.get('ent') if w else None
    check(w is not None, f'a built wall: ent {ent}, {len(parts(e))} parts')
    sids = (w or {}).get('solids') or []
    check(len(sids) >= 1, f'its brushes: {sids}')
    h0 = len(e.call(cmd='history').get('undo') or [])
    release(e, sids[0])
    m = say(e)
    print('notice:', m)
    hist = e.call(cmd='history').get('undo') or []
    check(len(hist) == h0 + 1 and hist[-1].get('label') == 'Блоки в func_detail', f'one undo step: {hist[-1:]}')
    check('Постройка стала обычными блоками' in m, f'and a word about the wall: {m}')
    left = [p for p in parts(e) if p.get('ent') == ent]
    check(not left, f'the wall is no longer a part of «Строить»: {left}')
    gone = [s for s in sids if e.try_call(cmd='brush', op='corners', brush=s)[0]]
    check(not gone, f'none of its old brushes is left in the part entity: {gone}')
    i = e.call(cmd='brush', op='info')
    check(i.get('owners') == 'func_detail', f'the picked brush is in a plain func_detail: {i.get("owners")}')
    undo(e)
    back = [p for p in parts(e) if p.get('ent') == ent]
    check(len(back) == 1 and all(e.try_call(cmd='brush', op='corners', brush=s)[0] for s in sids), 'Ctrl+Z gives the wall back to «Строить» with its brushes')

    # 2. a wall with a door leaf
    had = {p.get('ent') for p in parts(e)}
    w = new_wall(e, had, [-8400, 11700], [-8100, 11700])
    check(w is not None, f'a second wall: {w and w.get("ent")}')
    e.call(cmd='house', op='opening', ent=w['ent'], kind='door', u=120, leaf=True)
    walls = [p for p in parts(e) if p.get('ent') not in had and p.get('kind') == 'wall']
    w = walls[0] if len(walls) == 1 else None
    lv0 = info(e).get('leaves') or []
    check(w is not None and len(lv0) == 1, f'the wall has a door with its leaf: {len(walls)} walls, leaves {lv0}')
    leaf_id = lv0[0]['id'] if lv0 else None
    sids = (w or {}).get('solids') or []
    release(e, sids[0])
    m = say(e)
    check('Постройка стала обычными блоками' in m, f'released wall with a door: {m}')
    lv1 = info(e).get('leaves') or []
    prop = e.call(cmd='list', expr=f'id={leaf_id}') if leaf_id else {}
    check(not lv1, f'the leaf no longer carries rh_leaf: {lv1}')
    check(str(leaf_id) in json.dumps(prop), f'the door prop itself stays: {str(prop)[:200]}')
    hist = e.call(cmd='history').get('undo') or []
    check(hist[-1].get('things') == 1, f'the prop change is in the same undo step: {hist[-1:]}')
    undo(e)
    lv2 = info(e).get('leaves') or []
    check(len(lv2) == 1 and lv2[0]['id'] == leaf_id and lv2[0]['tag'] == lv0[0]['tag'], f'Ctrl+Z gives the leaf its key back: {lv2}')
    print(e.shot('after'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
