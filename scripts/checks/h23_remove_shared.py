"""«Убрать» of a room that shares a wall with its neighbour, by the keys and the mouse, on the sbhouse test map.

Two rooms drawn side by side with a drag each (the second against the first, so the wall between them is one
wall), plinths on, a door in the wall between them, one roof over both by a click. Then the west room is
picked in «Править», «Вся комната», «Убрать». The east room must stay closed and whole: four walls, the one
between them now its own outer wall with the door still in it (the door was a way into that room, so it
stays as an outside door), its floor and ceiling as they were, the plinth the two shared cut back
to its walls with the same ledge, a roof over it alone; nothing of the
west room left. One Ctrl+Z gives back every part as it was; Ctrl+Y, save, reopen: the same; draft compile
(vbsp++) without a leak.
Frames: sbhouse/shots/h23_*.png
usage: h23_remove_shared.py"""
import os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'h23'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
WA, WB = (-256, 64), (0, 384)
EA, EB = (0, 64), (256, 384)
ed = None


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)
    ed.settle(8)


def drag_room(a, b):
    g0, g1 = px((a[0], a[1], 0), (b[0], b[1], 0))
    ed.inp({'move': g0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': g1, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=10)
    ed.settle(8)


def state():
    """Every part by what it is, in any order: kind, group, plan and heights, openings."""
    out = []
    for p in parts():
        key = {k: p.get(k) for k in ('kind', 'group', 'a', 'b', 'poly', 'z', 'base', 'top', 't', 'ops', 'shape', 'holes')}
        out.append(repr(sorted(key.items())))
    return sorted(out)


def walls_of(g):
    return [w for w in parts('wall') if w['group'] == g]


def save():
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    return not ed.call(cmd='status')['unsaved']


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=True)
    ed.click('seg:Комната')
    cam([0, -600, 1000], [60, 90])
    drag_room(WA, WB)
    gw = next((w['group'] for w in parts('wall') if w['group']), None)
    drag_room(EA, EB)
    ge = next((w['group'] for w in parts('wall') if w['group'] and w['group'] != gw), None)
    mid = [w for w in parts('wall') if w['a'][0] == w['b'][0] == 0]
    check(gw and ge and len(walls_of(gw)) == 4 and len(walls_of(ge)) == 3 and len(mid) == 1,
          f'two rooms side by side, one wall between them: west {len(walls_of(gw))} walls, east {len(walls_of(ge))}, between {len(mid)}')
    if mid:
        ed.house(op='opening', ent=mid[0]['ent'], u=abs(mid[0]['b'][1] - mid[0]['a'][1]) / 2 - 24, kind='door')
    mid = [w for w in parts('wall') if w['a'][0] == w['b'][0] == 0]
    check(mid and len(mid[0]['ops']) == 1, f'a door in the wall between them: {mid and mid[0]["ops"]}')
    ed.click('seg:Крыша')
    ed.click('build:roof:0')
    cam([0, -1100, 760], [35, 90])
    ed.inp({'move': px((128, 224, 0))[0]}, {'wait': 4}, frames=6)
    ed.inp({'click': 'left'}, frames=12)
    ed.settle(8)
    roofs = parts('roof')
    check(len(roofs) == 1, f'one roof by a click: {len(roofs)}')
    east_before = sorted(repr(sorted((k, p.get(k)) for k in ('kind', 'poly', 'z', 'base', 'top')))
                         for p in parts() if p['group'] == ge and p['kind'] in ('floor', 'ceiling'))
    # the second room drawn on a plinth lays one plinth under both
    pl = parts('found')
    check(len(pl) == 1 and min(q[0] for q in pl[0]['poly']) < WA[0] and max(q[0] for q in pl[0]['poly']) > EB[0],
          f'one plinth under both rooms: {[x["poly"] for x in pl]}')
    pl_z = pl[0]['z'] if pl else None
    before = state()
    n_parts = len(parts())
    ed.shot('1_two_rooms')

    # «Убрать» the west room from the card
    ed.click('seg:Править')
    cam([-128, -700, 300], [18, 90])
    sw = next(w for w in walls_of(gw) if w['a'][1] == w['b'][1] == WA[1])
    ed.inp({'move': px((-128, WA[1] - 7, 90))[0]}, {'wait': 2}, {'click': 'left'}, frames=8)
    s = info()['sel']
    check(s and s['ent'] == sw['ent'], f'the click picked the west room\'s south wall: {s and s["ent"]}')
    ed.click('build:edit_room', frames=8)
    ed.settle(4)
    check(info()['sel'] and info()['sel'].get('room'), f'«Вся комната» on the card: {info()["sel"]}')
    ed.click('build:edit_delete', frames=10)
    ed.settle(10)
    left = [p for p in parts() if p['group'] == gw]
    check(not left, f'nothing of the west room is left: {[(p["kind"], p["ent"]) for p in left]}')
    ew = walls_of(ge)
    xs = sorted({w['a'][0] for w in ew if w['a'][0] == w['b'][0]})
    ys = sorted({w['a'][1] for w in ew if w['a'][1] == w['b'][1]})
    check(len(ew) == 4 and xs == [0, EB[0]] and ys == [EA[1], EB[1]], f'the east room is closed: {len(ew)} walls, x {xs}, y {ys}')
    shared = next((w for w in ew if w['a'][0] == w['b'][0] == 0), None)
    check(shared and len(shared['ops']) == 1 and shared['ops'][0].get('kind', 'door') in ('door', None) and mid and shared['ops'] == mid[0]['ops'],
          f'the wall between them is the east room\'s own, the door still in it: {shared and shared["ops"]}')
    east_after = sorted(repr(sorted((k, p.get(k)) for k in ('kind', 'poly', 'z', 'base', 'top')))
                        for p in parts() if p['group'] == ge and p['kind'] in ('floor', 'ceiling'))
    check(east_after == east_before and len(east_before) == 2, f'its floor and ceiling as they were: was {sorted(set(east_before) - set(east_after))} now {sorted(set(east_after) - set(east_before))}')
    pl = parts('found')
    xs_p = sorted({q[0] for q in pl[0]['poly']}) if len(pl) == 1 else []
    ys_p = sorted({q[1] for q in pl[0]['poly']}) if len(pl) == 1 else []
    ledge = -min(q[1] for q in pl[0]['poly']) + EA[1] if pl else 0
    check(len(pl) == 1 and pl[0]['group'] == ge and pl[0]['z'] == pl_z and 0 < ledge < 32
          and xs_p == [EA[0] - ledge, EB[0] + ledge] and ys_p == [EA[1] - ledge, EB[1] + ledge],
          f'the plinth goes over to the east room, cut back to its walls with the same ledge: {pl and (pl[0]["group"], pl[0]["poly"], pl[0]["z"])}')
    r = parts('roof')
    xs_r = [q[0] for q in r[0]['poly']] if len(r) == 1 else []
    check(len(r) == 1 and min(xs_r) >= EA[0] - 64 and max(xs_r) <= EB[0] + 64, f'a roof over the east room alone: {r and r[0]["poly"]}')
    cam([-500, -700, 600], [30, 50])
    ed.key('Escape')
    ed.shot('2_west_removed')
    cam([-200, 224, 120], [0, 0])
    ed.shot('3_door_outside')
    ctrl('z')
    check(state() == before, f'one Ctrl+Z gives back every part as it was ({len(parts())} parts for {n_parts})')
    ctrl('y')
    after = state()
    check(len(walls_of(ge)) == 4 and not [p for p in parts() if p['group'] == gw], 'Ctrl+Y takes the west room away again')
    check(save(), 'saved')
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    check(state() == after, f'reopened: the same parts ({len(parts())})')
    ed.stop()
    ed = None
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), MAP], capture_output=True, text=True, errors='replace')
    leak = [l for l in r.stdout.splitlines() if 'leak' in l.lower() and '!' in l]
    check(r.returncode == 0 and not leak, f'draft compile: vbsp++ clean, no leak ({r.stdout.strip().splitlines()[-1] if r.stdout.strip() else r.stderr[-300:]})')
finally:
    if ed:
        ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    for f in os.listdir(f'{W}/maps'):
        if f.startswith(tag):
            p = f'{W}/maps/{f}'
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
sys.exit(1 if FAILS else 0)
