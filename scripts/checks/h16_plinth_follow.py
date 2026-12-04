"""The plinth goes with its wall, on the sandbox test map, by real input. A free wall on its strip: picked
in «Править» its card shows the plinth; moved by its middle handle, made longer by its end, made thicker,
given a door, deleted — after each the strip lies under it a ledge of 4 past its faces with its top at the
wall's base (or is gone with it), and one Ctrl+Z brings both back. A room wall moved by its arrow takes
that side of the room's plinth. Under the brush tool the whole wall moved, copied and deleted takes its
strip along. «Отвязать цоколь» leaves the block in place when the wall moves. Saved and opened again,
the links still hold. Run once as the card starts (flush with the walls) and once with `out` (a ledge of 4).
usage: h16_plinth_follow.py [out]"""
import shutil, sys, time
from hlib import *

OUT = 'out' in sys.argv[1:]
tag = 'h16o' if OUT else 'h16'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()

LEDGE = 4 if OUT else 0
WY = -800             # the free wall's line
RA, RB = [-256, 0], [128, 320]   # the room
ed = None


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 3}, {'click': 'left'}, frames=frames)


def drag(a, b, frames=16):
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=12)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(10)


def bbox(poly):
    return [min(p[0] for p in poly), min(p[1] for p in poly), max(p[0] for p in poly), max(p[1] for p in poly)]


def free_walls():
    return [w for w in parts('wall') if w['group'] is None]


def wall():
    """The free wall on the line y = WY (or moved off it: the only free wall south of y -500)."""
    ws = [w for w in free_walls() if w['a'][1] < -500]
    return ws[0] if len(ws) == 1 else None


def want(w):
    """Where the strip under an east-west wall must lie: a ledge past its faces and its free ends; flush, it
    stops at the ends."""
    e = w['t'] / 2 + LEDGE
    x = e if LEDGE else 0
    return [min(w['a'][0], w['b'][0]) - x, w['a'][1] - e, max(w['a'][0], w['b'][0]) + x, w['a'][1] + e]


def strips():
    return [p for p in parts('found') if p['group'] is None]


def under(w):
    """The strip that lies right under `w`, top at its base."""
    if not w:
        return None
    r = want(w)
    for s in strips():
        if all(abs(x - y) < 0.01 for x, y in zip(bbox(s['poly']), r)) and abs(s['z'][1] - w['base']) < 0.01:
            return s
    return None


def state():
    """What one undo must bring back: the walls and the plinth blocks as they stand."""
    return (sorted((tuple(w['a']), tuple(w['b']), w['t'], w['base'], w['openings']) for w in parts('wall')),
            sorted((tuple(map(tuple, s['poly'])), tuple(s['z']), s['group'] or '') for s in parts('found')))


def strip_ok(msg):
    w = wall()
    s = under(w)
    check(w is not None and s is not None, f'{msg}: the strip under the wall, ledge {LEDGE}, top = base '
          f'(wall {w and (w["a"], w["b"], w["t"], w["base"])}, strips {[(bbox(x["poly"]), x["z"]) for x in strips()]})')
    return w, s


def handle(name):
    return next((h['px'] for h in info()['ehandles'] if h['h'] == name), None)


def pick_wall():
    w = wall()
    s = info()['sel']
    if w and not (s and s['ent'] == w['ent']):
        mx = (w['a'][0] + w['b'][0]) / 2
        click(px((mx, w['a'][1] - w['t'] / 2, w['base'] + 60))[0])
    s = info()['sel']
    return w, s


def undo_back(before, msg):
    ctrl('z')
    check(state() == before, f'one Ctrl+Z brings the wall and its strip back ({msg})')


def wcam():
    cam([-64, WY - 520, 300], [18, 90])


try:
    ed = Ed(tag, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Стена')
    ed.house(op='settings', plinth=True, plinth_out=OUT)
    ed.house(op='wall', a=[-256, WY], b=[128, WY])
    ed.click('seg:Комната')
    ed.house(op='settings', plinth=True, plinth_out=OUT)
    ed.house(op='room', a=RA, b=RB)
    w0, s0 = strip_ok('a free wall built on the plinth')

    # 1. picked in «Править»: the card shows its plinth and the button to let it go
    ed.click('seg:Править')
    wcam()
    w, s = pick_wall()
    check(s and w and s['ent'] == w['ent'] and s['view'] == 'wall', f'the click picked the free wall: {s}')
    check(ed.rect('build:mat:stone') is not None, 'its card has the «Цоколь» row')
    check(ed.rect('build:unplinth') is not None, 'and the button «Отвязать цоколь»')
    ed.shot('unplinth_card')
    ed.shot('1_picked')

    # 2. moved 64 south by its middle handle
    before = state()
    hm = handle('Mid')
    if hm and w:
        drag(hm, px(((w['a'][0] + w['b'][0]) / 2, WY - 64, w['top'] + 10))[0])
    w, _ = strip_ok('moved by its middle')
    check(w and w['a'][1] == WY - 64, f'the wall moved to y {WY - 64}: {w and w["a"]}')
    ed.shot('2_moved')
    undo_back(before, 'move')

    # 3. made longer by dragging its east end to x 256
    w, s = pick_wall()
    before = state()
    hb = handle('B')
    if hb and w:
        drag(hb, px((256, WY, w['top'] + 10))[0])
    w, _ = strip_ok('made longer')
    check(w and max(w['a'][0], w['b'][0]) == 256, f'the end went to x 256: {w and (w["a"], w["b"])}')
    ed.shot('3_longer')
    undo_back(before, 'length')

    # 4. made thicker by the card chip
    w, s = pick_wall()
    before = state()
    ed.click('build:thick:16')
    ed.settle(10)
    w, _ = strip_ok('made thicker')
    check(w and w['t'] == 16, f'the wall is 16 thick: {w and w["t"]}')
    undo_back(before, 'thickness')

    # 5. a door cut into it: the strip stays as it is, the door's threshold on its top
    before = state()
    ed.click('seg:Проём')
    ed.click('build:op:door')
    w = wall()
    if w:
        p = px((-64, WY - w['t'] / 2, w['base'] + 40))[0]
        ed.inp({'move': p}, {'wait': 4}, frames=4)
        click(p)
    w, s = strip_ok('with a door')
    check(w and w['openings'] == 1 and s and s['poly'] == s0['poly'], f'a door in the wall, the strip unchanged: {w and w["openings"]}')
    ed.shot('4_door')
    undo_back(before, 'door')

    # 6. deleted in «Править»: the strip goes with it
    ed.click('seg:Править')
    w, s = pick_wall()
    before = state()
    ed.key('Delete', frames=12)
    check(wall() is None and not strips(), f'Delete took the wall and its strip: {len(strips())} strips left')
    undo_back(before, 'delete')

    # 7. a room wall moved 64 east by its arrow: the plinth's east side goes with it
    ed.click('seg:Комната')
    cam([-300, -1100, 700], [38, 80])
    cx, cy = (RA[0] + RB[0]) / 2, (RA[1] + RB[1]) / 2
    ed.inp({'move': px((cx, cy, 0))[0]}, {'wait': 4}, frames=4)
    east = next((x for x in parts('wall') if x['group'] and x['a'][0] == RB[0] and x['b'][0] == RB[0]), None)
    hp = next((x['px'] for x in info()['handles'] if east and x['ent'] == east['ent']), None)
    rp = [p for p in parts('found') if p['group']]
    check(east is not None and hp is not None and len(rp) == 1, f'the room, its east arrow and its plinth: {hp} {len(rp)}')
    if east and hp and rp:
        before = state()
        e = east['t'] / 2 + LEDGE
        b0 = bbox(rp[0]['poly'])
        check(b0 == [RA[0] - e, RA[1] - e, RB[0] + e, RB[1] + e], f'the plinth a ledge past the room: {b0}')
        ed.inp({'move': hp}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': px((RB[0] + 64, cy, east['top'] + 10))[0], 'frames': 16}}, frames=4)
        ed.shot('5_room_arrow')
        ed.inp({'release': 'left'}, frames=12)
        rp = [p for p in parts('found') if p['group']]
        b1 = bbox(rp[0]['poly']) if len(rp) == 1 else None
        east2 = next((x for x in parts('wall') if x['group'] and x['a'][0] == x['b'][0] and x['a'][0] > RB[0]), None)
        check(east2 is not None and b1 == [b0[0], b0[1], east2['a'][0] + e, b0[3]],
              f'the east wall moved to x {east2 and east2["a"][0]} and the plinth side with it: {b1}')
        ed.shot('5b_room_moved')
        undo_back(before, 'room arrow')

    # 8. the brush tool: the whole wall (one block) picked with a click, moved by its X arrow
    wcam()
    ed.key('q', frames=8)
    w = wall()
    if w:
        click(px((-64, WY - w['t'] / 2, w['base'] + 60))[0])
    sel = ed.call(cmd='brush', op='info')
    check(w and sel.get('selected') == len(w['solids']), f'a click took the whole wall: {sel.get("selected")} of {w and len(w["solids"])} blocks')
    before = state()
    tips = (ed.ui().get('handles') or {}).get('tips') or []
    tx = tips[0] if tips else None
    check(tx is not None, f'the X arrow is on screen: {tips}')
    if tx:
        drag(tx, [tx[0] + 120, tx[1]], frames=14)
    w = wall()
    dx = w and w['a'][0] - w0['a'][0]
    check(w is not None and dx and dx != 0 and w['a'][1] == WY, f'the wall moved along x: {dx}')
    strip_ok('moved with the brush tool')
    ed.shot('6_brush_move')
    undo_back(before, 'brush move')

    # 9. Ctrl+D: a copy of the wall beside it, on a copy of the strip
    w = wall()
    if w:
        click(px((-64, WY - w['t'] / 2, w['base'] + 60))[0])
    before = state()
    n_w, n_s = len(free_walls()), len(strips())
    ctrl('d')
    fw = free_walls()
    check(len(fw) == n_w + 1 and len(strips()) == n_s + 1, f'the copy has its own strip: walls {n_w} -> {len(fw)}, strips {n_s} -> {len(strips())}')
    check(all(under(x) for x in fw), f'every free wall stands on its strip: {[(x["a"], x["b"], x["base"]) for x in fw]} {[bbox(s["poly"]) for s in strips()]}')
    ed.shot('7_copy')
    undo_back(before, 'copy')

    # 10. Delete with the brush tool: the strip goes too, nothing asked
    w = wall()
    if w:
        click(px((-64, WY - w['t'] / 2, w['base'] + 60))[0])
    before = state()
    ed.key('Delete', frames=12)
    check(ed.rect('ask:all') is None, 'no question: the strip is the wall\'s own')
    check(wall() is None and not strips(), f'the wall and its strip are gone: {len(strips())} strips')
    undo_back(before, 'brush delete')
    ed.inp({'key': 'Escape'}, frames=4)

    # 11. «Отвязать цоколь»: the block stays when the wall moves
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Править')
    wcam()
    w, s = pick_wall()
    ed.click('build:unplinth')
    ed.settle(10)
    blocks = [p for p in parts('found') if p['group'] and abs(p['poly'][0][1] - WY) < 64]
    check(len(blocks) == 1 and not strips(), f'the strip is a block of its own now: {[(b["group"], bbox(b["poly"])) for b in blocks]}')
    check(ed.rect('build:unplinth') is None and ed.rect('build:mat:stone') is None, 'the wall\'s card no longer shows a plinth')
    w, s = pick_wall()
    hm = handle('Mid')
    if hm and w:
        drag(hm, px(((w['a'][0] + w['b'][0]) / 2, WY - 64, w['top'] + 10))[0])
    w = wall()
    blocks2 = [p for p in parts('found') if p['group'] and abs(p['poly'][0][1] - WY) < 64]
    check(w and w['a'][1] == WY - 64 and blocks and blocks2 and blocks2[0]['poly'] == blocks[0]['poly'],
          f'the wall moved, the block stayed: wall y {w and w["a"][1]}, block {blocks2 and bbox(blocks2[0]["poly"])}')
    ed.shot('8_unlinked_move')
    ctrl('z')
    ctrl('s')
    time.sleep(2)
    keep = state()
finally:
    if ed:
        ed.stop()

# 12. opened again: the room's plinth still follows its wall, the let-go block still does not
ed = Ed(tag + 'b', args=(MAP,))
try:
    ed.wait_loaded()
    time.sleep(2)
    check(state() == keep, 'the walls and blocks come back as saved')
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Комната')
    # each wall of the room by its arrow, 64 out, then Ctrl+Z. From high up: seen low from the south, the
    # north arrow stands under the tool strip over the view and a press there goes to the strip
    cx, cy = (RA[0] + RB[0]) / 2, (RA[1] + RB[1]) / 2
    sides = (('south', 1, RA[1], -1), ('east', 0, RB[0], 1), ('north', 1, RB[1], 1), ('west', 0, RA[0], -1))
    for name, k, at, sgn in sides:
        cam([cx, cy - 420, 900], [62, 90])
        ed.inp({'move': px((cx, cy, 0))[0]}, {'wait': 4}, frames=4)
        w0 = next((x for x in parts('wall') if x['group'] and x['a'][k] == at and x['b'][k] == at), None)
        hp = next((x['px'] for x in info()['handles'] if w0 and x['ent'] == w0['ent']), None)
        rp = [p for p in parts('found') if p['group'] and p['poly'][0][1] > -500]
        if not (w0 and hp and len(rp) == 1):
            check(False, f'after reopening: the room, its {name} arrow and plinth: {w0 is not None} {hp} {len(rp)}')
            continue
        e = w0['t'] / 2 + LEDGE
        b0 = bbox(rp[0]['poly'])
        ed.inp({'move': hp}, {'wait': 3}, frames=4)
        check('стрелк' in (info()['hint'] or ''), f'after reopening, over the {name} arrow: {info()["hint"]}')
        far = [cx, cy]
        far[k] = at + 64 * sgn
        drag(hp, px((far[0], far[1], w0['top'] + 10))[0])
        rp = [p for p in parts('found') if p['group'] and p['poly'][0][1] > -500]
        b1 = bbox(rp[0]['poly']) if len(rp) == 1 else None
        w1 = next((x for x in parts('wall') if x['ent'] == w0['ent']), None)
        moved = w1 and w1['a'][k] == w1['b'][k] == at + 64 * sgn
        want = list(b0)
        want[{(0, -1): 0, (1, -1): 1, (0, 1): 2, (1, 1): 3}[(k, sgn)]] = at + 64 * sgn + e * sgn
        check(moved and b1 == want, f'after reopening the {name} wall moved 64 out ({w1 and (w1["a"], w1["b"])}) and the plinth with it: {b1} for {want}')
        if name == 'north':
            ed.shot('9_reopened_room')
        ctrl('z')
        ed.settle(6)
        rp = [p for p in parts('found') if p['group'] and p['poly'][0][1] > -500]
        check(len(rp) == 1 and bbox(rp[0]['poly']) == b0, f'Ctrl+Z puts the {name} wall and the plinth back')
    # the let-go block: a move of its wall by the port leaves it
    w = wall()
    blocks = [p for p in parts('found') if p['group'] and abs(p['poly'][0][1] - WY) < 64]
    if w and blocks:
        ed.house(op='edit', ent=w['ent'], set={'a': [w['a'][0], WY + 64], 'b': [w['b'][0], WY + 64]})
        b2 = [p for p in parts('found') if p['group'] and abs(p['poly'][0][1] - WY) < 64]
        check(b2 and b2[0]['poly'] == blocks[0]['poly'], 'after reopening the let-go block still stays put')
    else:
        check(False, f'after reopening: the free wall and its let-go block: {w is not None} {len(blocks)}')
finally:
    ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
