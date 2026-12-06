"""Moving the view while «Строить» has something going, through real input: a wall chain survives a look round with
the right button held and W pressed, and the next click ends the wall where it was started; a room being pulled
survives a look round and the wheel moves the view nearer while the left button is still down, and the release builds
the room; a plain right click steps back (the chain or the drag goes, nothing is built), a second one leaves the tool.
A block pulled with «Блок» survives a look round too, and the release builds it from the press to the release.
The keys panel says so. With «Двигаться, пока ставишь» off a right press drops a drag at once, as it always did.

usage: build_look.py   env BL_SB (sandbox), BL_EXE (editor), BL_SCALE (UI scale), BL_FULL=1 («Полный»),
       WF_CHECK_PORTS (ports of one's own)"""
import json, os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
os.environ['WF_NM_SB'] = os.environ.get('BL_SB') or os.environ.get('WF_NM_SB') or os.path.join(os.environ.get('TEMP', '.'), 'build_look')
import nmlib
from nmlib import Ed, check, finish

scale = float(os.environ.get('BL_SCALE') or 1)
full = os.environ.get('BL_FULL') == '1'
tag = f'bl{int(scale * 100)}{"f" if full else "s"}'
if os.environ.get('BL_EXE'):
    nmlib.install_copy(os.environ['BL_EXE'])
os.makedirs(nmlib.SHOTS, exist_ok=True)
if os.path.exists(nmlib.W + '/settings.json'):
    os.remove(nmlib.W + '/settings.json')
e = Ed(tag, extra_env={'WF_SCALE': str(scale)} if scale != 1 else None, size='1280x800')


def info():
    return e.call(cmd='house', op='info')


def cam():
    c = e.call(cmd='status').get('camera') or {}
    return c.get('pos'), c.get('ang')


WX, WY = 240, -100


def px(*p):
    return e.call(cmd='house', op='screen', pts=[list(q) for q in p])['px']


def keys_text():
    k = e.ui().get('keys_now') or {}
    return json.dumps(k, ensure_ascii=False)


def look(steps_between=()):
    """Right button held, the view turned by raw motion, W held a moment, the button let go."""
    e.inp({'press': 'right'}, {'wait': 2}, {'raw': [60, 0]}, {'wait': 2}, {'raw': [-30, 8]}, {'wait': 2}, *steps_between,
          {'key_down': 'w'}, {'sleep': 250}, {'key_up': 'w'}, {'wait': 2}, {'release': 'right'}, {'wait': 3}, frames=4)


def right_click():
    e.inp({'click': 'right'}, {'wait': 3}, frames=4)


def home():
    e.call(cmd='camera', pos=[-50, -1250, Z + 1250], ang=[55, 90])
    e.settle(6)


def built(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


try:
    e.settle(5)
    e.call(cmd='new_map', name='build look', size='small', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    if full:
        e.call(cmd='settings', set={'simple': False})
    e.settle(10)
    r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
    Z = r['point'][2] if r.get('hit') else 0.0
    home()
    e.click('group:build')
    e.click('tool:Стена')
    check(e.ui().get('tool') == 'Build', f'«Стена» is taken ({e.ui().get("tool")})')

    # ------------------------------------------------------------------ a wall chain and a look round
    # clear of the panels over the view at 125 %
    a, b = px((-WX, WY, Z), (WX, WY, Z))
    e.inp({'move': a}, {'wait': 2}, {'click': 'left'}, frames=6)
    e.inp({'move': [(a[0] + b[0]) / 2, a[1] - 20]}, {'wait': 4}, frames=4)
    d0 = info().get('drawing')
    check(d0 is not None, f'a click starts the wall: {d0}')
    print('   keys:', keys_text()[:400])
    check('начатое останется' in keys_text(), 'the keys panel says a look round keeps what was started')
    c0 = cam()
    look()
    c1 = cam()
    d1 = info().get('drawing')
    check(c0 != c1, f'the right button and W moved the view: {c0} -> {c1}')
    check(d1 is not None and d1.get('start') == d0.get('start'), f'the chain is still there after the look round: {d1}')
    print(e.shot('chain_after_look'))
    # back where it was, the second click ends the wall at the place the chain started
    home()
    n0 = len(built('wall'))
    b = px((WX, WY, Z))[0]
    e.inp({'move': b}, {'wait': 2}, {'click': 'left'}, {'wait': 4}, frames=8)
    walls = built('wall')
    check(len(walls) == n0 + 1, f'the next click builds the wall ({n0} -> {len(walls)})')
    if len(walls) == n0 + 1:
        w = walls[-1]
        print('   wall', w.get('a'), w.get('b'))
        ok = any(abs(w['a'][0] - x) < 33 for x in (-WX, WX)) and any(abs(w['b'][0] - x) < 33 for x in (-WX, WX))
        check(ok, f'from the first click to the second: {w.get("a")} - {w.get("b")}')
    # a plain right click steps back: the chain goes, the tool stays; the next one leaves the tool
    check(info().get('drawing') is not None, 'the chain goes on from the wall')
    right_click()
    check(info().get('drawing') is None and e.ui().get('tool') == 'Build', f'a right click drops the chain and keeps the tool ({e.ui().get("tool")})')
    right_click()
    check(e.ui().get('tool') == 'Select', f'a second right click leaves the tool ({e.ui().get("tool")})')

    # ------------------------------------------------------------------ a room pulled, a look round and the wheel
    home()
    e.click('group:build')
    e.click('tool:Комната')
    a, b = px((-320, -160, Z), (64, 160, Z))
    mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
    rooms0 = len(info()['parts'])
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': mid, 'frames': 8}}, {'wait': 3}, frames=3)
    dr = info().get('drawing')
    check(dr is not None and dr.get('held'), f'the room is being pulled: {dr}')
    kt = keys_text()
    print('   keys:', kt[:500])
    check('ближе или дальше, не отпуская' in kt, 'while pulling, the keys panel offers the wheel')
    check('{mouse:' not in kt, 'every mouse key in the panel is drawn as a key, none left as a raw name')
    c0 = cam()
    look()
    dr1 = info().get('drawing')
    check(dr1 is not None and dr1.get('held'), f'the drag is still held after the look round: {dr1}')
    c1 = cam()
    e.inp({'wheel': 2}, {'wait': 4}, frames=4)
    c2 = cam()
    check(c1 != c2, f'the wheel moved the view during the drag: {c1} -> {c2}')
    print(e.shot('room_during'))
    # the release over the other corner, wherever the view is now
    b2 = px((64, 160, Z))[0]
    e.inp({'move': b2}, {'wait': 3}, {'release': 'left'}, {'wait': 6}, frames=8)
    n1 = len(info()['parts'])
    check(n1 > rooms0, f'the release builds the room ({rooms0} -> {n1} parts)')
    print(e.shot('room_built'))
    e.call(cmd='undo')
    e.settle(6)

    # a plain right click during the drag: nothing is built
    home()
    a, b = px((-320, -160, Z), (64, 160, Z))
    n0 = len(info()['parts'])
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 8}}, {'wait': 3}, {'click': 'right'}, {'wait': 3}, {'release': 'left'}, {'wait': 6}, frames=8)
    check(len(info()['parts']) == n0 and info().get('drawing') is None, f'a right click during the drag builds nothing ({n0} -> {len(info()["parts"])})')
    check(e.ui().get('tool') == 'Build', 'and the tool stays')

    # ------------------------------------------------------------------ the setting off: a right press drops the drag
    ok, why = e.try_call(cmd='settings', set={'move_while_placing': False})
    if ok:
        e.settle(4)
        n0 = len(info()['parts'])
        e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 8}}, {'wait': 3}, {'press': 'right'}, {'wait': 3}, frames=3)
        check(info().get('drawing') is None, 'setting off: a right press drops the drag at once')
        e.inp({'release': 'right'}, {'wait': 2}, {'release': 'left'}, {'wait': 6}, frames=6)
        check(len(info()['parts']) == n0, 'and nothing is built')
        e.call(cmd='settings', set={'move_while_placing': True})
    else:
        print('   settings move_while_placing not settable through the port:', why)

    # ------------------------------------------------------------------ a block pulled, a look round, the release builds it
    e.key('Escape')
    e.key('Escape')
    home()
    if not e.rect('tool:Блок'):
        e.click('group:build', frames=6)
    if not e.rect('tool:Блок') and e.rect('group:more:build'):
        e.click('group:more:build', frames=6)
    e.click('tool:Блок', frames=6)
    check(e.ui().get('tool') == 'Block', f'«Блок» is taken ({e.ui().get("tool")})')
    # the first press may tip a flat view; the camera is set again after it
    e.settle(6)
    home()
    BA, BB = (-256, -192), (-64, -64)
    a, b = px((BA[0], BA[1], Z), (BB[0], BB[1], Z))
    ids0 = set(e.call(cmd='brush', op='info').get('ids') or [])
    e.call(cmd='brush', op='clear')
    mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': mid, 'frames': 8}}, {'wait': 3}, frames=3)
    c0 = cam()
    look()
    c1 = cam()
    check(c0 != c1, f'a look round during the block drag moved the view: {c0} -> {c1}')
    print(e.shot('block_during'))
    b2 = px((BB[0], BB[1], Z))[0]
    e.inp({'move': b2}, {'wait': 3}, {'release': 'left'}, {'wait': 6}, frames=8)
    e.settle(6)
    ids = e.call(cmd='brush', op='info').get('ids') or []
    new = [i for i in ids if i not in ids0]
    check(len(new) == 1, f'the release builds one block: {new}')
    if new:
        cs = e.call(cmd='brush', op='corners', brush=new[0])['corners']
        lo = [min(c[k] for c in cs) for k in range(3)]
        hi = [max(c[k] for c in cs) for k in range(3)]
        print('   block', lo, hi)
        ok = abs(lo[0] - BA[0]) < 33 and abs(lo[1] - BA[1]) < 33 and abs(hi[0] - BB[0]) < 33 and abs(hi[1] - BB[1]) < 33 and abs(lo[2] - Z) < 17
        check(ok, f'from the press to the release, on the ground, though the view moved between: {lo} .. {hi}')
    print(e.shot('block_built'))
    check(e.ui().get('tool') == 'Block', f'the tool stays ({e.ui().get("tool")})')

    # ------------------------------------------------------------------ placing a thing: the view moves as with no tool
    e.key('Escape')
    home()
    e.call(cmd='tool', name='place', model='models/props_c17/oildrum001.mdl')
    e.settle(6)
    t = e.ui().get('tool')
    c0 = cam()
    look()
    c1 = cam()
    check(c0 != c1 and e.ui().get('tool') == t, f'placing a thing: a look round moves the view and keeps the tool ({t})')
finally:
    e.stop()
finish()
