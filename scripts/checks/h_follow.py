"""Built parts under the ordinary brush tools, on the sandbox test map: a whole wall moved with the brush
move takes its recipe and its door leaf along, and the next build edit keeps it there; one undo puts
both back; a whole room turned 90° still takes a roof; a copy of a room is a room of its own with its
own leaf; part of a wall moved alone leaves plain brushes the build tool no longer rebuilds; a whole
wall deleted takes its leaf.
usage: h_follow.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

MAP = f'{W}/maps/h_follow.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed('hfollow', args=(MAP,))


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def wall_at(y, x=None):
    return next((p for p in parts('wall') if p['a'][1] == p['b'][1] == y and (x is None or min(p['a'][0], p['b'][0]) <= x <= max(p['a'][0], p['b'][0]))), None)


def brush(**kw):
    return ed.call(cmd='brush', **kw)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


try:
    ed.wait_loaded()
    time.sleep(1)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.house(op='room', a=[-256, -256], b=[128, 64])
    s = wall_at(-256)
    ed.house(op='opening', ent=s['ent'], u=128, kind='door', leaf=True)
    s = wall_at(-256)
    lv0 = info()['leaves']
    check(len(lv0) == 1, f'door with a leaf: {lv0}')

    # 1. the whole south wall moved 64 out with the brush move
    brush(op='select', ids=s['solids'])
    brush(op='move', delta=[0, -64, 0])
    s2 = wall_at(-320)
    lv = info()['leaves']
    check(s2 is not None and s2['ops'] and s2['ops'][0]['at'] == 128, f'the recipe moved with the brushes: {s2 and (s2["a"], s2["b"])}')
    check(len(lv) == 1 and lv[0]['tag'] != lv0[0]['tag'] and abs(float(lv[0]['origin'].split()[1]) - float(lv0[0]['origin'].split()[1]) + 64) < 0.01,
          f'the leaf moved and took the new tag: {lv}')
    if s2:
        ed.house(op='move_opening', ent=s2['ent'], idx=0, u=160)
        s3 = wall_at(-320)
        check(s3 is not None and wall_at(-256) is None and s3['ops'][0]['at'] == 160, f'a build edit keeps the wall where it was moved: {s3 and s3["a"]}')
        ctrl('z')
    ctrl('z')
    check(wall_at(-256) is not None and wall_at(-320) is None and info()['leaves'] == lv0, 'two undos put the wall and its leaf back')

    # 2. the whole room turned 90° about its centre, then a roof on it
    room = [x for p in parts() for x in p['solids']]
    brush(op='select', ids=room)
    brush(op='rotate', deg=90, pivot=[-64, -96, 0])
    ws = parts('wall')
    xs = sorted({round(c) for w in ws for c in (w['a'][0], w['b'][0])})
    check(len(ws) == 4 and xs == [-224, 96], f'walls turned with the room: x {xs}')
    ok, r = ed.try_call(cmd='house', op='roof', at=[-64, -96], kind='gable', by=40, w=16, floor=True)
    check(ok and len(parts('roof')) == 1, f'the turned room still takes a roof: {r if not ok else "ok"}')
    lv1 = info()['leaves']

    # 3. a copy of the room 640 east: a room of its own, with its own leaf
    room = [x for p in parts() for x in p['solids']]
    brush(op='select', ids=room)
    brush(op='duplicate', delta=[640, 0, 0])
    ws = parts('wall')
    lv = info()['leaves']
    check(len(ws) == 8 and len(parts('roof')) == 2, f'the copy has its walls and roof: {len(ws)} walls')
    check(len(lv) == 2 and len({l['tag'] for l in lv}) == 2, f'the copy has a leaf of its own: {[l["tag"] for l in lv]}')
    east = [w for w in ws if min(w['a'][0], w['b'][0]) > 300]
    if east:
        ok, r = ed.try_call(cmd='house', op='move_wall', ent=east[0]['ent'], by=16)
        check(ok and not [w for w in parts('wall') if min(w['a'][0], w['b'][0]) < 300 and w['ent'] == east[0]['ent']], f'a build edit on the copy stays on the copy: {r if not ok else "ok"}')

    # 4. one brush of the wall with the door moved alone: plain brushes, no recipe
    door_wall = next((w for w in parts('wall') if w['openings'] and min(w['a'][0], w['b'][0]) < 300), None)
    if door_wall:
        n_before = len(parts('wall'))
        brush(op='select', ids=door_wall['solids'][:1])
        brush(op='move', delta=[0, 0, 8])
        check(len(parts('wall')) == n_before - 1, f'that wall is no longer a built part: {n_before} -> {len(parts("wall"))}')
        tags = [l['tag'] for l in info()['leaves']]
        check(len(tags) == 1, f'its leaf is a plain prop now: {tags}')

    # 5. a whole wall with a leaf deleted takes the leaf
    door_wall = next((w for w in parts('wall') if w['openings']), None)
    if door_wall:
        brush(op='select', ids=door_wall['solids'])
        brush(op='delete')
        check(not info()['leaves'], f'the leaf went with its wall: {info()["leaves"]}')
    ctrl('s')
    time.sleep(2)
finally:
    ed.stop()

ed = Ed('hfollow2', args=(MAP,))
try:
    ed.wait_loaded()
    time.sleep(1)
    check(len(parts('wall')) >= 6, f'reopened: {len(parts("wall"))} walls, {len(parts("roof"))} roofs')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
