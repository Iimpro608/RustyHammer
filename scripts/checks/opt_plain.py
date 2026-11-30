"""«Что тяжёлое», «Облегчить рельеф» and the build window's cost summary on a map made by «Новая карта», by real input.

  before any build the window says there is no build and still offers the relief fix (it needs no build);
  F9 → «Во что обходятся настройки» lists the stages with seconds and the relief line; «Черновик» → «Собрать»;
  after the build the window reads it and puts one plain sentence on top;
  «Применить» lowers the relief in one undo step, the ground stays where it was (heights sampled), Ctrl+Z gives the
  map back byte for byte, Ctrl+Y makes it again; the map builds again without a leak with every square;
  the numbers before / after: relief vertices in the BSP, light time, file size;
  the build deleted, the window opened again drops the old list;
  saved and opened again, nothing is left to lower.

usage: python opt_plain.py [scale]"""
import json, os, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'pln{int(scale * 10)}'
A.W = A.SB + '/sbplain'
A.SHOTS, A.MAPS, A.FILES = A.W + '/shots', A.W + '/maps', A.W + '/files'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfplain.exe'
for d in ('maps', 'out', 'lad', 'autosave'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
LUMP_DISPINFO, LUMP_DISP_VERTS = 26, 33


def lumps(bsp):
    d = open(bsp, 'rb').read()
    n = lambda i: struct.unpack_from('<ii', d, 8 + 16 * i)[1]
    return {'dispinfo': n(LUMP_DISPINFO) // 176, 'dispverts': n(LUMP_DISP_VERTS) // 20, 'mb': round(len(d) / 1e6, 2)}


def opt(e, **kw):
    return e.call(cmd='opt', **kw)


def open_heavy(e):
    e.click('tool:Ещё', frames=6)
    e.click('more:view.heavy', frames=8)
    e.settle(6)


def close_heavy(e):
    w = e.rect('opt:win')
    if w:
        e.inp({'move': [w[0] + 40, w[1] + 40]}, {'key': 'Escape'}, frames=6)


def build(e, by_hand):
    if by_hand:
        e.key('F9', frames=8)
        e.click('build:mode:draft', frames=4)
        e.click('build:go', frames=8)
    else:
        e.call(cmd='compile', op='start', mode='draft')
    t0 = time.time()
    j = {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(1)
    return j


def snap(e, name):
    p = f'{A.W}/{tag}_{name}.vmf'
    if os.path.exists(p):
        os.remove(p)
    e.call(cmd='save', path=p)
    return open(p, 'rb').read()


PTS = [[x, y] for x in range(-1900, 1901, 380) for y in range(-1900, 1901, 380)]

e = A.Ed(tag, args=['--start'], scale=scale, size=SIZE)
vmf = None
nums = {}
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:size:small')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t = time.time()
    while time.time() - t < 8:
        if e.call(cmd='ui').get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='status').get('map') or e.call(cmd='app').get('map')
    check(vmf and vmf.replace('\\', '/').startswith(A.MAPS), f'new map in the sandbox: {vmf}')

    d = opt(e, op='disp')['plan'] or {}
    check(d.get('total') == 64 and d.get('lowered') == 64, f'flat ground: every square can be lighter: {d}')

    open_heavy(e)
    w = opt(e, op='wait', top=5)
    check(not w.get('rows') and w.get('error'), f'no build yet: the window says so and lists nothing ({w.get("error")})')
    check(e.rect('opt:disp') is not None and e.rect('opt:disp:apply') is not None, 'the relief card is offered before any build')
    check(True, 'shot ' + e.shot('1_nobuild'))
    close_heavy(e)

    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    e.click('build:cost', frames=8)
    check(e.wait_rect('build:cost:disp') is not None, '«Во что обходятся настройки» shows the relief line with its button')
    check(True, 'shot ' + e.shot('2_cost'))
    u = e.call(cmd='status')['undo']
    e.click('build:cost:disp', frames=12)
    for _ in range(40):
        if e.call(cmd='status')['undo'] != u:
            break
        time.sleep(0.25)
    lowered = (opt(e, op='disp')['plan'] or {}).get('lowered')
    check(e.call(cmd='status')['undo'] == u + 1 and lowered == 0, f'the button in the build window lowers the relief in one step (left to lower: {lowered})')
    e.key('Escape', frames=6)
    e.ctrl('z')
    check((opt(e, op='disp')['plan'] or {}).get('lowered') == 64, 'Ctrl+Z brings the dense relief back')
    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    t0 = time.time()
    j = {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(1)
    check(j.get('exit') == 0 and not j.get('error'), f'first draft build: exit {j.get("exit")} {j.get("error")}')
    bsp = (j.get('finished') or {}).get('out')
    nums['before'] = {**lumps(bsp), 'stages': j.get('done')} if bsp else {}
    print('  before:', nums['before'])
    e.key('Escape', frames=6)

    open_heavy(e)
    w = None
    for _ in range(120):
        w = opt(e, op='wait', top=5)
        if w.get('rows') or w.get('error'):
            break
        time.sleep(0.5)
    check(bool(w.get('rows')), f'the window read the build: {len(w.get("rows") or [])} rows')
    v = opt(e, op='disp').get('verdict')
    check(bool(v) and e.rect('opt:verdict') is not None, f'one plain sentence on top: «{v}»')
    check(True, 'shot ' + e.shot('3_read'))

    z0 = e.call(cmd='heightmap', op='sample', at=PTS)['z']
    t_0 = snap(e, 't0')
    u = e.call(cmd='status')['undo']
    e.click('opt:disp:apply', frames=12)
    for _ in range(40):
        if e.call(cmd='status')['undo'] != u:
            break
        time.sleep(0.25)
    e.settle(6)
    u2 = e.call(cmd='status')['undo']
    after = opt(e, op='disp')
    check(u2 == u + 1, f'one undo step ({u} -> {u2}): {after.get("note")}')
    check(not (after.get('plan') or {}).get('lowered'), f'nothing more to lower: {after.get("plan")}')
    check(e.rect('opt:disp') is None, 'the card is gone')
    z1 = e.call(cmd='heightmap', op='sample', at=PTS)['z']
    worst = max(abs(a - b) for a, b in zip(z0, z1) if a is not None and b is not None)
    check(None not in z0 and None not in z1 and worst <= 1.0, f'the ground stays where it was at {len(PTS)} points: worst {worst:.2f}')
    t_1 = snap(e, 't1')
    check(t_1 != t_0 and t_1.count(b'"power" "2"') == 64, f'the squares are now 5×5: {t_1.count(b"\"power\" \"2\"")} of 64')
    check(True, 'shot ' + e.shot('4_applied'))
    close_heavy(e)
    e.ctrl('z')
    check(snap(e, 't2') == t_0, 'Ctrl+Z gives the map back byte for byte')
    e.ctrl('y')
    check(snap(e, 't3') == t_1, 'Ctrl+Y makes it again, byte for byte')
    e.ctrl('s', frames=20)
    check(not e.unsaved(), 'saved')

    j = build(e, False)
    check(j.get('exit') == 0 and not j.get('error'), f'second draft build: exit {j.get("exit")} {j.get("error")}')
    bsp = (j.get('finished') or {}).get('out')
    if bsp:
        log = os.path.join(os.path.dirname(bsp), 'vbsp.log')
        check('leaked' not in open(log, encoding='utf-8', errors='replace').read().lower(), 'no leak')
        nums['after'] = {**lumps(bsp), 'stages': j.get('done')}
        print('  after: ', nums['after'])
        check(nums['after']['dispinfo'] == 64, f'every square built: {nums["after"]["dispinfo"]}')
        check(nums['after']['dispverts'] < nums['before'].get('dispverts', 0), 'fewer relief vertices in the map')

        open_heavy(e)
        for _ in range(60):
            w = opt(e, op='wait', top=5)
            if w.get('rows'):
                break
            time.sleep(0.5)
        close_heavy(e)
        os.remove(bsp)
        open_heavy(e)
        w = opt(e, op='wait', top=5)
        check(not w.get('rows') and w.get('error'), f'build deleted: the old list is gone ({w.get("error")})')
        check(True, 'shot ' + e.shot('5_deleted'))
finally:
    e.stop()

if vmf:
    e = A.Ed(tag + 'r', args=[vmf], scale=scale, size=SIZE)
    try:
        e.wait_loaded()
        d = opt(e, op='disp')['plan'] or {}
        check(d.get('total') == 64 and not d.get('lowered'), f'reopened: the squares stay light, nothing to lower: {d}')
    finally:
        e.stop()
print('NUMBERS', json.dumps(nums, ensure_ascii=False))
A.finish()
