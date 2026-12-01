"""Build tool, castle pieces, through real input on the sbhouse test map: a round tower with battlements,
floor and deck; a thick wall with a walkway and battlements butting on it; a gate with a round top in
that wall; a free-standing arch; a wedge; a fence round a yard by clicks with a gate in it; «Править» on
the whole tower (sides, radius, battlements off); undo steps; save and reopen.
usage: h8_castle.py [scale]; leaves maps/h8_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h8_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def of(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def drag(a, b, frames=14):
    ed.inp({'move': px((a[0], a[1] - 900, 0))[0]}, {'wait': 3}, frames=3)
    pa, pb = px(a, b)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 2}, {'release': 'left'}, frames=8)


def click(p, frames=8):
    ed.inp({'move': px(p)[0]}, {'wait': 3}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


try:
    ed.wait_loaded()
    time.sleep(2)
    cam([0, -1500, 1000], [38, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')

    # 1. a round tower with battlements, a floor and a deck
    ed.click('seg:Башня')
    check(info()['kind'] == 'Tower', 'card on «Башня»')
    ed.click('build:tower:0')
    ed.click('build:thick:32')
    ed.click('build:height:256')
    ed.click('build:crenel')
    check(info()['card']['crenel'] == 24, f'battlements on: {info()["card"]["crenel"]}')
    drag((0, 0, 0), (96, 0, 0))
    walls = of('wall')
    groups = {w['group'] for w in walls}
    check(len(walls) == 12 and len(groups) == 1 and all(w['crenel'] == 24 and w['t'] == 32 for w in walls), f'12 walls in one group with battlements: {len(walls)} {groups}')
    check(all(w['brushes'] >= 2 for w in walls), f'merlons stand on every wall: {[w["brushes"] for w in walls]}')
    sl = of('floor') + of('ceiling')
    check(len(sl) == 2 and all(s['group'] in groups for s in sl), f'floor and deck in the tower: {len(sl)}')
    n_tower = len(info()['parts'])
    ctrl('z')
    check(len(of('wall')) == 0, 'one undo takes the whole tower')
    ctrl('y')
    check(len(info()['parts']) == n_tower, 'redo brings it back')
    tg = list(groups)[0] if groups else None

    # 2. a thick wall with a walkway, butting on the tower's east side
    ed.click('seg:Стена')
    ed.click('build:thick:64')
    ed.click('build:height:176')
    # the card keeps battlements per kind: the tower's do not carry over to the wall
    if not info()['card']['crenel']:
        ed.click('build:crenel')
    drag((80, 0, 0), (480, 0, 0))
    cw = [w for w in of('wall') if w['group'] is None and w['t'] == 64]
    check(len(cw) == 1 and cw[0]['crenel'] == 24 and cw[0]['brushes'] > 2, f'castle wall 64 thick with battlements, started on the tower: {cw}')

    # 3. a gate with a round top in it
    ed.click('seg:Проём')
    ed.click('build:op:gate')
    cam([300, -900, 400], [18, 90])
    if cw:
        w = cw[0]
        mid = ((w['a'][0] + w['b'][0]) / 2, (w['a'][1] + w['b'][1]) / 2)
        ed.inp({'move': px((mid[0], mid[1] - 32, w['base'] + 90))[0]}, {'wait': 6}, frames=4)
        ed.inp({'click': 'left'}, frames=10)
        g = [x for x in of('wall') if x['ent'] != w['ent'] and x['t'] == 64]
        ops = g[0]['ops'] if g else []
        check(len(ops) == 1 and ops[0]['arch'] and ops[0]['w'] == 128, f'gate with a round top: {ops}')
    ed.shot('1_gate')

    # 4. a free-standing arch
    cam([0, -1500, 1000], [38, 90])
    ed.click('seg:Арка')
    check(info()['kind'] == 'Arch', 'card on «Арка»')
    ed.click('build:thick:16')
    ed.click('build:height:144')
    if info()['card']['crenel']:
        ed.click('build:crenel')
    check(info()['card']['crenel'] == 0, 'battlements off for the arch')
    ed.click('build:arch_pier:24')
    drag((-64, -480, 0), (96, -480, 0))
    ar = [w for w in of('wall') if w['a'][1] == -480 and w['b'][1] == -480]
    check(len(ar) == 1 and len(ar[0]['ops']) == 1 and ar[0]['ops'][0]['arch'] and abs(ar[0]['ops'][0]['w'] - 112) < 0.5, f'arch: piers 24, opening 112: {ar}')

    # 5. a wedge
    ed.click('seg:Клин')
    check(info()['kind'] == 'Ramp', 'card on «Клин»')
    ed.click('build:ramp_rise:48')
    ed.click('build:ramp_w:64')
    pa, pb = px((256, -480, 0), (384, -480, 0))
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 12}}, {'wait': 4}, frames=4)
    rd = info()['readout'] or ''
    check('уклон' in rd and '°' in rd, f'readout gives the slope: {rd}')
    ed.inp({'release': 'left'}, frames=8)
    rp = of('ramp')
    check(len(rp) == 1 and abs(rp[0]['z'][2] - rp[0]['z'][1] - 48) < 0.5 and rp[0]['brushes'] == 1, f'wedge rising 48 in one brush: {rp}')

    # 6. a fence round a yard by clicks, closed on its first post, then a gate in it
    ed.click('seg:Ограда')
    ed.click('build:fence:0')
    for p in [(-600, -400, 0), (-344, -400, 0), (-344, -208, 0), (-600, -208, 0), (-600, -400, 0)]:
        click(p)
    fe = of('fence')
    check(len(fe) == 4 and info()['drawing'] is None, f'four fences close the yard, the chain ends: {len(fe)} {info()["drawing"]}')
    ed.click('build:fence_gate')
    check(info()['card']['fence_gate'], '«Калитка» on')
    ed.inp({'move': px((-472, -400, 24))[0]}, {'wait': 6}, frames=4)
    ed.inp({'click': 'left'}, frames=10)
    gates = [f['gates'] for f in of('fence') if f['gates']]
    check(len(gates) == 1 and len(gates[0]) == 1, f'a gate in the first fence: {gates}')
    ctrl('z')
    check(not any(f['gates'] for f in of('fence')), 'undo fills the gate')
    ctrl('y')
    ed.click('build:fence_gate')
    cam([-470, -800, 200], [20, 90])
    ed.shot('2_yard_gate')

    # 7. «Править» on the whole tower: eight sides, a wider radius, battlements off
    cam([0, -900, 500], [28, 90])
    ed.click('seg:Править')
    click((0, -96, 120))
    s = info()['sel']
    check(s is not None, f'a tower wall picked: {s}')
    ed.click('build:edit_room')
    time.sleep(0.5)
    s = info()['sel']
    check(s and s['room'] and s['label'] == 'Башня', f'the whole tower: {s}')
    ed.click('build:tower:1')
    time.sleep(0.5)
    tw = [w for w in of('wall') if w['t'] == 32]
    check(len(tw) == 8, f'eight sides: {len(tw)}')
    ed.click('build:tower_r:128')
    time.sleep(0.5)
    i = info()
    tw = [w for w in i['parts'] if w['kind'] == 'wall' and w['t'] == 32]
    rr = max(abs(w['a'][0]) for w in tw) if tw else 0
    check(len(tw) == 8 and rr > 110, f'radius 128: corner x {rr}')
    ed.click('build:crenel')
    time.sleep(0.5)
    tw = [w for w in of('wall') if w['t'] == 32]
    check(tw and all(w['crenel'] == 0 for w in tw), f'battlements off all round: {[w["crenel"] for w in tw]}')
    ctrl('z')
    tw = [w for w in of('wall') if w['t'] == 32]
    check(tw and all(w['crenel'] == 24 for w in tw), 'undo brings the battlements back')
    ed.key('Escape')

    cam([700, -900, 520], [24, 125])
    ed.shot('3_castle')
    cam([250, 40, 270], [20, 200])
    ed.shot('4_walkway')
    cam([16, -800, 160], [8, 90])
    ed.shot('5_arch_wedge')

    before = sorted((p['kind'], str(p.get('a', p.get('poly')))) for p in info()['parts'])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((p['kind'], str(p.get('a', p.get('poly')))) for p in info()['parts'])
    check(after == before, f'after reopening the same {len(after)} parts')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
