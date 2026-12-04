"""«Цоколь» on the card, by real input on the sandbox test map. With the card as it starts a room drawn on the
ground stands on a plinth flush with its walls (its outline is the walls' outer outline) and of the walls'
outer material. «Выступает» gives a plinth a ledge of 4 past the walls, on the slope still reaching below the
lowest ground and over the highest; the switch off gives none; «Свой» takes the card's own stone. A wall
moved by its arrow takes its side of the plinth along, flush or with its ledge. Saved and opened again with a
fresh card: every block as saved, and the plinth with a ledge (what older maps have) keeps it when its wall
moves. No text of the card runs out of its box.
usage: h25_plinth_mode.py [scale]"""
import shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h25_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()

LEDGE = 4
ROOMS = {  # corners as drawn; the second one straddles the slope that rises from x 512 to 1536
    'flush': ([-128, -192], [256, 128]),  # clear of the player start at -256 -256
    'out': ([640, -256], [960, 64]),
    'none': ([-256, 400], [128, 704]),
    'own': ([-256, -896], [128, -576]),
}
ed = None


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def ground(x):
    return 0 if x <= 512 else min(96, (x - 512) * 96 / 1024)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(10)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def bbox(poly):
    return [min(p[0] for p in poly), min(p[1] for p in poly), max(p[0] for p in poly), max(p[1] for p in poly)]


def inside(poly, box):
    b = bbox(poly)
    return box[0] - 1 <= b[0] and b[2] <= box[2] + 1 and box[1] - 1 <= b[1] and b[3] <= box[3] + 1


def room_of(name):
    """The walls and plinths drawn for room `name`, by where they stand."""
    a, b = ROOMS[name]
    box = [a[0] - 128, a[1] - 128, b[0] + 128, b[1] + 128]
    ws = [w for w in parts('wall') if w['group'] and inside([w['a'], w['b']], box)]
    ps = [p for p in parts('found') if inside(p['poly'], box)]
    return ws, ps


def corners(b):
    return sorted([(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])])


def rect_is(poly, b):
    """The outline is exactly the rectangle b: four corners, no other points."""
    return sorted(tuple(p) for p in poly) == corners(b)


def outline(ws, e=0):
    t = ws[0]['t'] / 2 + e
    xs = [q for w in ws for q in (w['a'][0], w['b'][0])]
    ys = [q for w in ws for q in (w['a'][1], w['b'][1])]
    return [min(xs) - t, min(ys) - t, max(xs) + t, max(ys) + t]


def state():
    return (sorted((tuple(w['a']), tuple(w['b']), w['t'], w['base'], tuple(w['mats'])) for w in parts('wall')),
            sorted((tuple(map(tuple, s['poly'])), tuple(s['z']), tuple(s['mats']), s['rim'], s['group'] or '') for s in parts('found')))


def fit(where):
    """No text of the card cut by its box or lying over another."""
    ed.settle(4)
    time.sleep(0.2)
    t = ed.ui().get('texts') or {}
    bad = [c['text'] for c in t.get('cut') or []] + [f"{o['a']} / {o['b']}" for o in t.get('overlap') or []]
    check(t.get('texts', 0) > 0 and not bad, f'{where}: the text audit ran ({t.get("texts", 0)} texts), no text cut or overlapping ({bad[:6]})')
    if bad:
        ed.shot(f'fit_{where}')


def draw(name):
    """The room dragged out on the ground with the mouse, seen from above."""
    a, b = ROOMS[name]
    cx, cy = (a[0] + b[0]) / 2, (a[1] + b[1]) / 2
    cam([cx, cy - 700, 1500], [62, 90])
    pa, pb = px((a[0], a[1], ground(a[0])), (b[0], b[1], ground(b[0])))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 3}, {'release': 'left'}, frames=14)
    return room_of(name)


def arrow_out(name, by=64):
    """Its east wall dragged `by` further east by its arrow; the plinth's east side and the wall's x after."""
    a, b = ROOMS[name]
    # the view is narrow at large scales: look at the east wall, the room's middle stays in sight to its left
    cx, cy = b[0] - 48, (a[1] + b[1]) / 2
    if ed.rect('seg:Комната'):
        ed.click('seg:Комната')
    cam([cx + 48, cy - 560, 1200], [62, 90])
    ed.inp({'move': px((cx, cy, ground(cx)))[0]}, {'wait': 4}, frames=4)
    ws, _ = room_of(name)
    east = next((w for w in ws if w['a'][0] == w['b'][0] and w['a'][0] == max(q for x in ws for q in (x['a'][0], x['b'][0]))), None)
    hp = next((h['px'] for h in info()['handles'] if east and h['ent'] == east['ent']), None)
    if not (east and hp):
        return None, None, None
    ed.inp({'move': hp}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': px((east['a'][0] + by, cy, east['top'] + 10))[0], 'frames': 16}}, {'wait': 3}, {'release': 'left'}, frames=12)
    ws, ps = room_of(name)
    e2 = next((w for w in ws if w['ent'] == east['ent']), None)
    return east, e2, ps


try:
    ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    # the weather offer stands over the middle of a small view at large scales
    ed.click('daylight:offer_no') if ed.rect('daylight:offer_no') else None
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Комната')
    c = info()
    check(c['plinth'] is True and c['plinth_out'] is False and c['plinth_own'] is False, f'the card starts with the plinth on, flush, as the walls: {c["plinth"], c["plinth_out"], c["plinth_own"]}')
    for m in ('build:plinth', 'build:plinth_edge:flush', 'build:plinth_edge:out', 'build:plinth_mat:same', 'build:plinth_mat:own'):
        check(ed.rect(m) is not None, f'the card shows {m}')
    check(ed.rect('build:mat:stone') is None, 'no stone row while the plinth goes as the walls')
    fit('room_card')
    ed.shot('1_card')

    # 1. fresh card: flush, the walls' material
    ws, ps = draw('flush')
    check(len(ws) == 4 and len(ps) == 1, f'a room of four walls on one plinth: {len(ws)} {len(ps)}')
    if len(ws) == 4 and len(ps) == 1:
        p = ps[0]
        check(rect_is(p['poly'], outline(ws)), f'the plinth outline is the walls\' outline exactly: {bbox(p["poly"])} vs {outline(ws)}')
        out = ws[0]['mats'][0]
        check(p['rim'] == out and p['mats'][0] == out, f'its sides and top are the walls\' outer material {out}: {p["rim"]} / {p["mats"][0]}')
        check(all(w['base'] == p['z'][1] for w in ws), f'the walls stand on its top {p["z"][1]}')
        check(p['z'][0] < 0 and p['z'][1] > 0, f'it reaches into the ground and over it: {p["z"]}')
    ed.shot('2_flush')

    # 2. «выступает», on the slope
    ed.click('build:plinth_edge:out')
    check(info()['plinth_out'] is True, '«Выступает» picked')
    fit('room_card_out')
    ws, ps = draw('out')
    check(len(ws) == 4 and len(ps) == 1, f'the second room on its plinth: {len(ws)} {len(ps)}')
    if len(ws) == 4 and len(ps) == 1:
        p = ps[0]
        b = bbox(p['poly'])
        check(rect_is(p['poly'], outline(ws, LEDGE)), f'a ledge of {LEDGE} past the walls: {b} vs {outline(ws, LEDGE)}')
        lo, hi = ground(b[0]), ground(b[2])
        check(p['z'][0] < lo and p['z'][1] > hi, f'on the slope it goes under the lowest ground {lo:.0f} and over the highest {hi:.0f}: {p["z"]}')
    ed.shot('3_out')

    # 3. switched off: no plinth, the card says what it was for
    ed.click('build:plinth')
    check(info()['plinth'] is False, 'the plinth switched off')
    check(ed.rect('build:plinth_mat:same') is None, 'no plinth material row without a plinth')
    fit('room_card_off')
    ed.shot('4_card_off')
    n = len(parts('found'))
    ws, ps = draw('none')
    check(len(ws) == 4 and not ps and len(parts('found')) == n, f'a room without a plinth: {len(ws)} walls, {len(ps)} plinths')

    # 4. own stone
    ed.click('build:plinth')
    ed.click('build:plinth_edge:flush')
    ed.click('build:plinth_mat:own')
    c = info()
    check(c['plinth'] and c['plinth_own'] is True and ed.rect('build:mat:stone') is not None, '«Свой» shows the stone row')
    fit('room_card_own')
    ed.shot('5_card_own')
    ws, ps = draw('own')
    if len(ws) == 4 and len(ps) == 1:
        check(ps[0]['rim'] == c['stone'][0] and ps[0]['mats'][0] == c['stone'][1], f'its own stone: {ps[0]["rim"]} {ps[0]["mats"][0]} vs {c["stone"]}')
        check(rect_is(ps[0]['poly'], outline(ws)), 'and flush')
    else:
        check(False, f'the room with its own stone: {len(ws)} {len(ps)}')
    ed.click('build:plinth_mat:same')

    # 5. the house card has the same rows
    ed.click('seg:Дом целиком') if ed.rect('seg:Дом целиком') else None
    if info()['kind'] == 'House':
        check(ed.rect('build:plinth') is not None and ed.rect('build:plinth_edge:flush') is not None, 'the house card has «Цоколь» and its edge')
        fit('house_card')
        ed.shot('6_house_card')
    else:
        check(False, f'the house card opened: {info()["kind"]}')
    ed.click('seg:Комната')

    # 6. moved by the arrow: the plinth follows, flush stays flush, the ledge stays a ledge
    for name, e in (('flush', 0), ('out', LEDGE)):
        before = state()
        east, e2, ps = arrow_out(name)
        moved = east and e2 and e2['a'][0] == east['a'][0] + 64
        check(moved and len(ps) == 1 and bbox(ps[0]['poly'])[2] == e2['a'][0] + e2['t'] / 2 + e,
              f'{name}: the east wall moved 64 out ({east and east["a"][0]} -> {e2 and e2["a"][0]}) and the plinth side with it: {ps and bbox(ps[0]["poly"])}')
        if name == 'out':
            ed.shot('7_out_moved')
        ctrl('z')
        check(state() == before, f'{name}: Ctrl+Z puts both back')
    ctrl('s')
    time.sleep(2)
    keep = state()
finally:
    if ed:
        ed.stop()

# 7. opened again with a fresh card: everything as saved, the plinth with a ledge keeps it
ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
try:
    ed.wait_loaded()
    time.sleep(2)
    check(state() == keep, 'opened again: walls and plinths as saved')
    ed.click('daylight:offer_no') if ed.rect('daylight:offer_no') else None
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Комната')
    check(info()['plinth_out'] is False, 'the fresh card is flush again')
    east, e2, ps = arrow_out('out')
    check(east and e2 and e2['a'][0] == east['a'][0] + 64 and len(ps) == 1 and bbox(ps[0]['poly'])[2] == e2['a'][0] + e2['t'] / 2 + LEDGE,
          f'the saved plinth with a ledge keeps it when its wall moves: {ps and bbox(ps[0]["poly"])}')
    ed.shot('8_reopened_out')
finally:
    ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
