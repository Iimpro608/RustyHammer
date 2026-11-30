"""Stage 6c with «Строить»: a hand edit of a built wall («В сущность» from the card) turns the wall into plain
brushes in the same undo step and says so; every brush of the wall leaves the recipe together, nothing stays
behind in the part; Ctrl+Z gives the wall back to «Строить» with its brushes."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])


def say(e):
    return str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')


def parts(e):
    return e.call(cmd='house', op='info').get('parts') or []



e = Ed('s6c7')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(6)
    had = {p.get('ent') for p in parts(e)}
    # a wall on open ground also gets a plinth part, so the reply's first entity is not always the wall
    e.call(cmd='house', op='wall', a=[-8400, 11500], b=[-8150, 11500])
    walls = [p for p in parts(e) if p.get('ent') not in had and p.get('kind') == 'wall']
    ent = walls[0].get('ent') if walls else None
    check(len(walls) == 1, f'a built wall: ent {ent}, {len(parts(e))} parts')
    sids = walls[0].get('solids') or [] if walls else []
    check(len(sids) >= 1, f'its brushes: {sids}')
    h0 = len(e.call(cmd='history').get('undo') or [])

    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sids[0])
    e.settle(8)
    e.click('brush:tie', frames=8)
    e.settle(6)
    m = say(e)
    print('notice:', m)
    hist = e.call(cmd='history').get('undo') or []
    check(len(hist) == h0 + 1 and hist[-1].get('label') == 'Браши в func_detail', f'one undo step: {hist[-1:]}')
    check('Постройка стала обычными брашами' in m, f'and a word about the wall: {m}')
    left = [p for p in parts(e) if p.get('ent') == ent]
    check(not left, f'the wall is no longer a part of «Строить»: {left}')
    gone = [s for s in sids if e.try_call(cmd='brush', op='corners', brush=s)[0]]
    check(not gone, f'none of its old brushes is left in the part entity: {gone}')
    i = e.call(cmd='brush', op='info')
    check(i.get('owners') == 'func_detail', f'the picked brush is in a plain func_detail: {i.get("owners")}')

    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    back = [p for p in parts(e) if p.get('ent') == ent]
    check(len(back) == 1 and all(e.try_call(cmd='brush', op='corners', brush=s)[0] for s in sids), 'Ctrl+Z gives the wall back to «Строить» with its brushes')
    print(e.shot('after'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
