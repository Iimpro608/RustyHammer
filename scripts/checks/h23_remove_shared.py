"""«Убрать» of a room that shares a wall with its neighbour, by the keys and the mouse, on the sbhouse test map.

Two rooms drawn side by side with a drag each (the second against the first, so the wall between them is one
wall), plinths on, a door in the wall between them, one roof over both by a click. Then the west room is
picked in «Править», «Вся комната», «Убрать». The east room must stay closed and whole: four walls, the one
between them now its own outer wall with the door still in it (the door was a way into that room, so it
stays as an outside door), its floor and ceiling as they were, the plinth the two shared cut back
to its walls with the same ledge, a roof over it alone; nothing of the
west room left. One Ctrl+Z gives back every part as it was; Ctrl+Y, save, reopen: the same; draft compile
(vbsp++) without a leak.
Then, the same way, each with one Ctrl+Z back: three rooms in a row on one plinth, the middle one removed (a
plinth under each room left, in its own group); two rooms on one plinth with a room on the storey above the
west one, the east ground room removed (the plinth cut back to the west room, the room above neither keeps
nor claims it); an L, the long room removed (the short one closed, on its own plinth); two rooms on one plinth
turned 30°, the first removed (the plinth cut back square to the turn).
Frames: sbhouse/shots/h23_*.png
usage: h23_remove_shared.py"""
import math, os, shutil, subprocess, sys, time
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
    ed.click('seg:Комната')
    ed.house(op='settings', plinth=True, plinth_out=True)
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

    def build_tool():
        if ed.rect('seg:Править') is None:
            ed.click('group:build') if ed.rect('tool:Стена') is None else None
            ed.click('tool:Стена')

    def room(a, b, **kw):
        n0 = {p['group'] for p in parts() if p['group']}
        # the cut-backs below are measured with a ledge of 4
        kw.setdefault('plinth_out', True)
        ed.house(op='room', a=list(a), b=list(b), **kw)
        return next(iter({p['group'] for p in parts() if p['group']} - n0), None)

    def remove_by_card(g, which):
        """«Править» → a click on the wall `which` picks from the room `g` → «Вся комната» → «Убрать»."""
        ws = walls_of(g)
        cx = sum(w['a'][0] + w['b'][0] for w in ws) / (2 * len(ws))
        cy = sum(w['a'][1] + w['b'][1] for w in ws) / (2 * len(ws))
        w = which(ws)
        mid = [(w['a'][0] + w['b'][0]) / 2, (w['a'][1] + w['b'][1]) / 2]
        d = [w['b'][0] - w['a'][0], w['b'][1] - w['a'][1]]
        ln = math.hypot(*d)
        n = [-d[1] / ln, d[0] / ln]
        if n[0] * (mid[0] - cx) + n[1] * (mid[1] - cy) < 0:
            n = [-n[0], -n[1]]
        build_tool()
        ed.click('seg:Править')
        cam([mid[0] + n[0] * 520, mid[1] + n[1] * 520, w['base'] + 220], [18, math.degrees(math.atan2(-n[1], -n[0]))])
        ed.inp({'move': px((mid[0] + n[0] * (w['t'] / 2 + 1), mid[1] + n[1] * (w['t'] / 2 + 1), w['base'] + 60))[0]}, {'wait': 2}, {'click': 'left'}, frames=8)
        s = info()['sel']
        picked = s and s['ent'] == w['ent']
        if picked:
            ed.click('build:edit_room', frames=8)
            ed.settle(4)
            ed.click('build:edit_delete', frames=10)
            ed.settle(10)
        ed.key('Escape')
        return picked

    def plinths_in(x0, y0, x1, y1):
        return [p for p in parts('found') if all(x0 <= q[0] <= x1 and y0 <= q[1] <= y1 for q in p['poly'])]

    def box(poly):
        return [min(q[0] for q in poly), min(q[1] for q in poly), max(q[0] for q in poly), max(q[1] for q in poly)]

    build_tool()
    # three rooms in a row on one plinth, the middle one removed: a plinth under each of the two left
    g1 = room((-1500, 64), (-1244, 384))
    g2 = room((-1244, 64), (-988, 384))
    g3 = room((-988, 64), (-732, 384))
    pl = plinths_in(-1600, -100, -600, 500)
    check(len(pl) == 1 and box(pl[0]['poly'])[0] < -1500 and box(pl[0]['poly'])[2] > -732, f'three rooms in a row on one plinth: {[box(p["poly"]) for p in pl]}')
    st0 = state()
    ok = remove_by_card(g2, lambda ws: next(w for w in ws if w['a'][1] == w['b'][1] == 64))
    pl = plinths_in(-1600, -100, -600, 500)
    got = sorted((box(p['poly']), p['group']) for p in pl)
    check(ok and len(walls_of(g1)) == 4 and len(walls_of(g3)) == 4 and not walls_of(g2), f'the middle room removed, both others closed: {len(walls_of(g1))} {len(walls_of(g3))} {len(walls_of(g2))}')
    check(got == [([-1510.0, 54.0, -1234.0, 394.0], g1), ([-998.0, 54.0, -722.0, 394.0], g3)], f'two plinths, one under each room left, in its group: {got}')
    ed.shot('4_row_middle_removed')
    ctrl('z')
    check(state() == st0, 'one Ctrl+Z: the three rooms on one plinth again')

    # two rooms on one plinth and a room on the storey above the west one; the east ground room removed
    gw2 = room((600, 64), (856, 384))
    ge2 = room((856, 64), (1112, 384))
    top = max(w['top'] for w in walls_of(gw2))
    gu = room((600, 64), (856, 384), base=top, upper=True, plinth=False)
    # the room above is compared by its parts, not by the ids of their brushes
    upper = lambda: sorted(repr(sorted((k, v) for k, v in p.items() if k != 'solids')) for p in parts() if p['group'] == gu)
    up0 = upper()
    st0 = state()
    ok = remove_by_card(ge2, lambda ws: next(w for w in ws if w['a'][1] == w['b'][1] == 64))
    pl = plinths_in(500, -100, 1300, 500)
    got = [(box(p['poly']), p['group'], p['z']) for p in pl]
    check(ok and not walls_of(ge2) and len(walls_of(gw2)) == 4, f'the east ground room removed: {len(walls_of(ge2))} left, west {len(walls_of(gw2))}')
    check(len(pl) == 1 and got[0][0] == [590.0, 54.0, 866.0, 394.0] and got[0][1] == gw2, f'the plinth cut back to the west room; the room above claims nothing: {got}')
    up1 = upper()
    check(up1 == up0, f'the room on the storey above is as it was: was {sorted(set(up0) - set(up1))[:2]} now {sorted(set(up1) - set(up0))[:2]}')
    ed.shot('5_storey')
    ctrl('z')
    check(state() == st0, 'one Ctrl+Z: both ground rooms and their plinth again')

    # an L: a long room and a short one built against its north side; the long one removed
    ga = room((100, 1000), (612, 1256))
    gb = room((100, 1256), (356, 1576))
    pl0 = sorted((box(p['poly']), p['group']) for p in plinths_in(0, 900, 700, 1700))
    st0 = state()
    ok = remove_by_card(ga, lambda ws: next(w for w in ws if w['a'][1] == w['b'][1] == 1000))
    wb = walls_of(gb)
    xs = sorted({w['a'][0] for w in wb if w['a'][0] == w['b'][0]})
    ys = sorted({w['a'][1] for w in wb if w['a'][1] == w['b'][1]})
    pl = sorted((box(p['poly']), p['group']) for p in plinths_in(0, 900, 700, 1700))
    check(ok and not walls_of(ga) and len(wb) == 4 and xs == [100, 356] and ys == [1256, 1576], f'L: the long room removed, the short one closed: {len(wb)} walls x {xs} y {ys}')
    check(len(pl) == 1 and pl[0][1] == gb and pl[0][0] == [90.0, 1246.0, 366.0, 1586.0], f'L: one plinth left, under the short room only: {pl} (before {pl0})')
    ed.shot('6_l')
    ctrl('z')
    check(state() == st0, 'one Ctrl+Z: the L again')

    # two rooms on one plinth turned 30°, the first removed: the plinth cut back square to the turn
    t1 = room((-1500, 1000), (-1244, 1320))
    t2 = room((-1244, 1000), (-988, 1320))
    ids = [s for p in parts() if p['group'] in (t1, t2) for s in p['solids']]
    ids += [s for p in plinths_in(-1600, 900, -900, 1400) for s in p['solids']]
    piv = [-1244, 1160, 0]
    ed.call(cmd='brush', op='select', ids=ids)
    ed.call(cmd='brush', op='rotate', deg=30, pivot=piv)
    ed.settle(8)
    ed.call(cmd='brush', op='select', ids=[])
    c, s = math.cos(math.radians(30)), math.sin(math.radians(30))
    loc = lambda q: [(q[0] - piv[0]) * c + (q[1] - piv[1]) * s, -(q[0] - piv[0]) * s + (q[1] - piv[1]) * c]
    st0 = state()
    ok = remove_by_card(t1, lambda ws: min(ws, key=lambda w: loc(w['a'])[1] + loc(w['b'])[1]))
    pl = [p for p in parts('found') if p['group'] in (t1, t2)]
    lb = box([loc(q) for q in pl[0]['poly']]) if len(pl) == 1 else None
    want = [-10.0, -170.0, 266.0, 170.0]
    check(ok and not walls_of(t1) and len(walls_of(t2)) == 4, f'turned: the first room removed, the second closed: {len(walls_of(t2))}')
    check(lb is not None and pl[0]['group'] == t2 and all(abs(a - b) < 0.05 for a, b in zip(lb, want)), f'turned: the plinth cut back to the second room, square to the turn: {lb} (want {want})')
    ed.shot('7_turned')
    ctrl('z')
    check(state() == st0, 'one Ctrl+Z: both turned rooms on their plinth again')
    ctrl('y')
    after = state()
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
