"""«Править» on the sandbox test map, by real input: a click picks a built part and puts its values on
the card; dragging an end, the middle or the top changes the wall; a card chip changes it; one undo per
change; «Вся комната» raises a room with its ceiling; Delete takes the room and undo brings it back;
a stair, a roof, a fence and a foundation take their own card values; a click on nothing drops the pick.
usage: h6_edit.py [scale]"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h6_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 2}, {'click': 'left'}, frames=frames)


def drag(a, b, frames=16):
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 2}, {'release': 'left'}, frames=10)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def handle(name):
    return next((h['px'] for h in info()['ehandles'] if h['h'] == name), None)


def wall_at(y):
    return next((w for w in parts('wall') if w['a'][1] == y and w['b'][1] == y), None)


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='wall', a=[-256, -256], b=[128, -256])
    ed.house(op='room', a=[-256, 64], b=[128, 384])
    ed.click('seg:Править')
    check(info()['kind'] == 'Edit', f'«Править» on the card: {info()["kind"]}')

    # 1. a click on the wall picks it, the card takes its values
    cam([-64, -900, 260], [12, 90])
    w = wall_at(-256)
    click(px((-64, -262, 72))[0])
    s = info()['sel']
    check(s and s['ent'] == w['ent'] and s['view'] == 'wall', f'the click picked the free wall: {s}')
    check(info()['card']['height'] == 144 and info()['card']['thick'] == 12, f'its height and thickness on the card: {info()["card"]}')
    hs = {h['h']: h['px'] for h in info()['ehandles']}
    check(set(hs) == {'A', 'B', 'Mid', 'Top'} and all(hs.values()), f'four handles on screen: {hs}')
    ed.shot('1_picked')

    # 2. drag the end b from x 128 to 256
    hb = handle('B')
    if hb:
        tgt = px((256, -256, 144 + 10))[0]
        ed.inp({'move': hb}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': tgt, 'frames': 16}}, frames=4)
        i = info()
        check(i['egrab'] == 'B' and 'длина' in (i['readout'] or ''), f'dragging the end: {i["egrab"]} {i["readout"]}')
        ed.shot('2_end')
        ed.inp({'release': 'left'}, frames=10)
    w = wall_at(-256)
    check(w and w['b'] == [256, -256] and w['a'] == [-256, -256], f'the end moved to x 256: {w and (w["a"], w["b"])}')
    check(info()['sel'] and info()['sel']['ent'] == (w and w['ent']), 'the wall stays picked after the edit')
    ctrl('z')
    w = wall_at(-256)
    check(w and w['b'] == [128, -256], f'one undo puts the end back: {w and w["b"]}')
    ctrl('y')

    # 3. the middle moves the whole wall 64 back
    w = wall_at(-256)
    if w and not info()['sel']:
        click(px((0, -262, 72))[0])
    hm = handle('Mid')
    if hm:
        drag(hm, px((0, -320, 154))[0])
    w = next((x for x in parts('wall') if x['group'] is None), None)
    check(w and w['a'] == [-256, -320] and w['b'] == [256, -320], f'the middle moved it to y -320: {w and (w["a"], w["b"])}')

    # 4. the top raises it to 176
    ht = handle('Top')
    if ht and w:
        z0 = w['top'] + 40
        drag(ht, px((0, -320, z0 + 32))[0])
    w = next((x for x in parts('wall') if x['group'] is None), None)
    check(w and w['top'] - w['base'] == 176, f'the top handle made it 176 high: {w and w["top"] - w["base"]}')
    ed.shot('3_top')

    # 5. a card chip: thickness «камень»
    ed.click('build:thick:16')
    ed.settle(10)
    w = next((x for x in parts('wall') if x['group'] is None), None)
    check(w and w['t'] == 16, f'the thickness chip made it 16: {w and w["t"]}')
    ctrl('z')
    w = next((x for x in parts('wall') if x['group'] is None), None)
    check(w and w['t'] == 12 and info()['card']['thick'] == 12, f'undo: back to 12, and so is the card: {w and w["t"]} {info()["card"]["thick"]}')

    # 6. a room wall, then the whole room raised
    cam([-64, -500, 300], [20, 90])
    click(px((-64, 58, 72))[0])
    s = info()['sel']
    check(s and s['view'] == 'wall' and not s['room'], f'a room wall picked alone: {s}')
    ed.click('build:edit_room')
    ed.settle(10)
    s = info()['sel']
    check(s and s['room'] and s['view'] == 'room', f'«Вся комната»: {s}')
    ed.shot('4_room')
    ed.click('build:height:176')
    ed.settle(12)
    room = [x for x in parts() if x['group'] and x['kind'] in ('wall', 'ceiling')]
    tops = sorted({x['top'] - x['base'] for x in room if x['kind'] == 'wall'})
    ceil = [x for x in room if x['kind'] == 'ceiling']
    check(tops == [176], f'all four walls 176 high: {tops}')
    wtop = max(x['top'] for x in room if x['kind'] == 'wall')
    check(ceil and ceil[0]['z'][1] == wtop - 1, f'the ceiling went up with them, 1 under the tops ({wtop}): {ceil and ceil[0]["z"]}')

    # 7. Delete takes the room, undo brings it back
    n_room = len([x for x in parts() if x['group']])
    ed.key('Delete', frames=10)
    check(not [x for x in parts() if x['group']], f'Delete took the room: {len([x for x in parts() if x["group"]])} left')
    ctrl('z')
    check(len([x for x in parts() if x['group']]) == n_room, 'one undo brings it back')

    # 8. a stair, a roof, a fence, a foundation by the port; card chips change them
    ed.house(op='settings', kind='stairs')
    ed.house(op='stair', a=[400, -256], b=[400, -64])
    ed.house(op='settings', kind='fence')
    ed.house(op='fence', a=[-256, -600], b=[128, -600])
    ed.house(op='settings', kind='roof')
    ed.house(op='roof', at=[-64, 200])
    ed.house(op='settings', kind='edit')
    st = parts('stair')[0]
    ed.house(op='select', ent=st['ent'])
    ed.click('build:stair_w:64')
    ed.settle(10)
    check(parts('stair')[0]['w'] == 64, f'the stair is 64 wide: {parts("stair")[0]["w"]}')
    fe = parts('fence')[0]
    ed.house(op='select', ent=fe['ent'])
    ed.click('build:fence_h:96')
    ed.settle(10)
    check(parts('fence')[0]['h'] == 96, f'the fence is 96 high: {parts("fence")[0]["h"]}')
    rf = parts('roof')[0]
    ed.house(op='select', ent=rf['ent'])
    check(info()['sel']['view'] == 'roof' and info()['card']['pitch'] == rf['pitch'], f'the roof\'s pitch on the card: {info()["card"]["pitch"]}')
    ed.click('build:pitch:55')
    ed.settle(10)
    check(parts('roof')[0]['pitch'] == 55, f'the roof is 55°: {parts("roof")[0]["pitch"]}')
    cam([-64, -700, 500], [25, 90])
    ed.shot('5_roof')

    # a foundation with a wall on it: raising it lifts the wall
    ed.house(op='settings', kind='found')
    ed.house(op='slab', kind='found', a=[-640, -256], b=[-384, 0])
    fd = parts('found')[0]
    ed.house(op='wall', a=[-624, -128], b=[-400, -128], base=fd['z'][1], upper=True)
    ed.house(op='settings', kind='edit', clear_level=True)
    ed.house(op='select', ent=fd['ent'])
    ed.click('build:found_h:48')
    ed.settle(10)
    fd2 = parts('found')[0]
    fw = wall_at(-128)
    check(fd2['z'][1] == fd['z'][1] + 32 and fw and fw['base'] == fd2['z'][1], f'the foundation went up 32 and its wall with it: {fd["z"]} -> {fd2["z"]}, wall {fw and fw["base"]}')

    # 9. a click on nothing drops the pick
    cam([1500, 1500, 300], [20, 90])
    spot = px((1500, 2300, 0))[0]
    check(spot is not None, f'an empty spot on screen: {spot}')
    click(spot)
    check(info()['sel'] is None, f'a click on the ground drops it: {info()["sel"]}')
    stands(ed, check, 'at the end')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
