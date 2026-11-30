"""One roof over an L-shaped house, through real input on the sbhouse test map: two rooms drawn into an L
(a wide wing and a narrow one), a gable by one click covers both with valleys where the wings meet;
the other wing then refuses a second roof; a hip on an L is refused with the reason; with equal wings R
picks which wing runs through; a flat roof covers an L too; parts stand on each other; save and reopen.
usage: h10_lroof.py [scale]; leaves maps/h10_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h10_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def roofs():
    return [p for p in info()['parts'] if p['kind'] == 'roof']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 4}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def room(a, b):
    pa, pb = px((a[0], a[1], 0), (b[0], b[1], 0))
    ed.inp({'move': px((-260, 1400, 0))[0]}, {'wait': 3}, frames=3)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=8)


def corners(poly):
    return sorted((round(q[0]), round(q[1])) for q in poly)


def hover(p):
    ed.inp({'move': p}, {'wait': 5}, frames=5)
    return info()


# wide wing 512 × 256 along x, narrow wing 192 wide running north from its west end
WIDE = ((-640, -256), (-128, 0))
NARROW = ((-640, 0), (-448, 320))
L1 = [(-640, -256), (-128, -256), (-128, 0), (-448, 0), (-448, 320), (-640, 320)]
# two wings 256 wide: either may run through
EQ_A = ((128, -256), (640, 0))
EQ_B = ((128, 0), (384, 448))
# a flat roof over an L
FL_A = ((-640, 640), (-128, 896))
FL_B = ((-640, 896), (-448, 1152))

try:
    ed.wait_loaded()
    time.sleep(2)
    cam([-100, -1500, 1000], [40, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Комната')
    ed.click('build:room_ceiling')
    # steep enough that every corner a room starts from is in sight
    cam([-100, -700, 1900], [62, 90])
    for a, b in (WIDE, NARROW, EQ_A, EQ_B, FL_A, FL_B):
        room(a, b)
    nw = len([p for p in info()['parts'] if p['kind'] == 'wall'])
    check(nw >= 21, f'six rooms drawn: {nw} walls')
    # the equal L reaches the rise east of x 512, so its plinth and walls stand higher
    houses = [[p['top'] for p in info()['parts'] if p['kind'] == 'wall' and lo <= p['a'][1] <= hi and lx <= p['a'][0] <= hx] for lo, hi, lx, hx in ((-256, 320, -640, -128), (-256, 448, 128, 640), (640, 1152, -640, -128))]
    tops = [sorted(set(h)) for h in houses]
    check(all(len(t) == 1 for t in tops), f'each house\'s walls are of one height: {tops}')
    tops = tops[0]
    if any(len(t) != 1 for t in [tops]) or nw < 21:
        print('   walls:', [(p['a'], p['b'], p['base'], p['top']) for p in info()['parts'] if p['kind'] == 'wall'])
    cam([-100, -1500, 1000], [40, 90])

    ed.click('seg:Крыша')
    check(info()['kind'] == 'Roof', 'card on «Крыша»')
    ed.click('build:roof:0')
    mid_wide = px(((WIDE[0][0] + WIDE[1][0]) / 2 + 100, (WIDE[0][1] + WIDE[1][1]) / 2, 0))[0]
    i = hover(mid_wide)
    check(i['error'] is None and i['fill'] is not None, f'the wide wing offers a roof: {i["hint"]} / {i["error"]}')
    ed.shot('1_ghost')
    click(mid_wide)
    rs = roofs()
    check(len(rs) == 1 and corners(rs[0]['poly']) == sorted(L1), f'one roof on the L: {[corners(r["poly"]) for r in rs]}')
    r = rs[0] if rs else {}
    check(r.get('shape') == 'gable' and r.get('z') == tops[0] and r.get('brushes', 0) >= 9, f'gable on the walls\' top: {r.get("shape")} z {r.get("z")} {r.get("brushes")} brushes')
    mid_narrow = px(((NARROW[0][0] + NARROW[1][0]) / 2, (NARROW[0][1] + NARROW[1][1]) / 2 + 60, 0))[0]
    i = hover(mid_narrow)
    check('уже есть крыша' in (i['error'] or ''), f'the narrow wing is under that roof already: {i["error"]}')

    # a hip is not made for an L
    ed.click('build:roof:1')
    i = hover(px((-300, -100, 0))[0])
    eq_mid = px((384, -128, 0))[0]
    i = hover(eq_mid)
    check('буквой Г' in (i['error'] or ''), f'a hip on an L says why not: {i["error"]}')
    n0 = len(roofs())
    click(eq_mid)
    check(len(roofs()) == n0, 'and builds nothing')

    # equal wings: R picks which one runs through
    ed.click('build:roof:0')
    hover(eq_mid)
    click(eq_mid)
    a = roofs()[-1]
    check(len(a['poly']) == 6, f'a gable over the equal L: {len(a["poly"])} corners')
    shot_first = a['brushes']
    ctrl('z')
    check(len(roofs()) == n0, 'undo takes it')
    hover(eq_mid)
    ed.key('r')
    ed.settle(4)
    click(eq_mid)
    b = roofs()[-1]
    check(len(b['poly']) == 6 and b['side'] % 2 != a['side'] % 2, f'R: the other wing runs through: side {a["side"]} -> {b["side"]}')
    ed.click('build:roof:3')
    fl = px((-300, 760, 0))[0]
    hover(fl)
    click(fl)
    f = roofs()[-1]
    check(f['shape'] == 'flat' and len(f['poly']) == 6 and f['brushes'] == 2, f'a flat roof over an L: {f["shape"]} {len(f["poly"])} corners {f["brushes"]} brushes')

    cam([-1150, -1050, 140], [4, 45])
    ed.shot('2_low_sw')
    cam([-1000, 900, 150], [4, -40])
    ed.shot('3_low_nw_valley')
    cam([300, 950, 150], [4, -110])
    ed.shot('4_low_equal')
    cam([-80, 420, 150], [8, 225])
    ed.shot('5_low_inner_corner')
    cam([-120, 380, 520], [38, 225])
    ed.shot('5b_valley_above')
    cam([-520, -150, 90], [-38, 70])
    ed.shot('5c_inside_up')
    cam([-380, -1500, 900], [36, 80])
    ed.shot('6_above')

    stands(ed, check, 'before saving')
    before = sorted((r['shape'], str(r['poly'])) for r in roofs())
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((r['shape'], str(r['poly'])) for r in roofs())
    check(after == before, f'after reopening the same {len(after)} roofs')
    stands(ed, check, 'after reopening')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
