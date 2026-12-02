"""«Сделать деталью» by real input on a sealed sandbox room built for it, then proved on the compiled map.

The room has small world blocks (crates, pillars, a step) and a hole in the east wall closed by two small world
blocks (a plug and the lintel above it). In «Оптимизация»: «Найти мелкие блоки», step with ‹ ›, «Проверить
сборкой» — the check build leaks while the plug and the lintel are detail, so they stay world and it builds
again —, «Сделать деталью» is one undo step (Ctrl+Z / Ctrl+Y), Ctrl+S, reopen. The map before and after is
compiled (vbsp, vvis -fast): no leak, fewer leaves, fewer portals, and the plug and lintel still in the world.

usage: python opt_detail.py [scale]"""
import json, os, re, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'det{int(scale * 10)}'
A.W = A.SB + '/sbdetail'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfdetail.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None

BRICK, WOOD, METAL = 'BRICK/BRICKWALL001A', 'WOOD/WOODWALL009A', 'METAL/METALWALL001A'
nid = [1000]
world, ids = [], {}


def w(name, lo, hi, mat=BRICK):
    nid[0] += 1
    world.append(A.box(*lo, *hi, mat, nid[0]))
    ids[name] = nid[0]


S, t = 1024, 16
w('floor', (-t, -t, -t), (S + t, S + t, 0))
w('roof', (-t, -t, 256), (S + t, S + t, 256 + t))
w('wall_w', (-t, -t, 0), (0, S + t, 256))
w('wall_s', (0, -t, 0), (S, 0, 256))
w('wall_n', (0, S, 0), (S, S + t, 256))
w('wall_e1', (S, -t, 0), (S + t, 480, 256))
w('wall_e2', (S, 544, 0), (S + t, S + t, 256))
w('lintel', (S, 480, 64), (S + t, 544, 256))
w('plug', (S, 480, 0), (S + t, 544, 64))
# a long dividing wall with a doorway, so the room has more than one leaf to see through
w('divider_a', (480, 0, 0), (496, 400, 256))
w('divider_b', (480, 624, 0), (496, S, 256))
w('divider_top', (480, 400, 128), (496, 624, 256))
SMALL = []
for i, (x, y) in enumerate([(100, 100), (260, 180), (150, 700), (330, 820), (640, 200), (800, 300), (700, 760), (860, 860)]):
    w(f'crate{i}', (x, y, 0), (x + 64, y + 64, 64), WOOD)
    SMALL.append(f'crate{i}')
for i, (x, y) in enumerate([(380, 380), (380, 600), (640, 480), (900, 600)]):
    w(f'pillar{i}', (x, y, 0), (x + 32, y + 32, 256), METAL)
    SMALL.append(f'pillar{i}')
w('step', (200, 450, 0), (328, 514, 16), WOOD)
SMALL.append('step')
SEALING = {'plug', 'lintel'}

name = 'detail'
mdir = f'{A.MAPS}/{name}'
os.makedirs(mdir)
vmf = f'{mdir}/{name}.vmf'
text0 = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
         'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world) + '}\n'
         'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 300 8"\n\t"angles" "0 0 0"\n}\n'
         'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 600"\n\t"origin" "512 512 200"\n}\n')
open(vmf, 'w', newline='\r\n').write(text0)
json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{mdir}/{name}.rhproj', 'w'), indent=1)
orig = open(vmf, 'rb').read()
by_id = {v: k for k, v in ids.items()}


def det(e):
    return e.call(cmd='opt', op='detail')


def to_opt_mode(e):
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    if not e.rects().get('opt:detail:scan'):
        e.click('seg:Оптимизация', frames=6)
    return e.call(cmd='ui').get('work_mode')


def reach(e, name, frames=4, click=True):
    """Scrolls the right panel with the wheel until the control is wholly on screen, then clicks it."""
    for _ in range(40):
        r, side = e.rect(name), e.rect('opt:tools')
        if r and side and r[1] >= side[1] + 30 and r[3] <= side[3] - 4:
            break
        down = not r or r[3] > side[3] - 4
        e.inp({'move': [(side[0] + side[2]) / 2, (side[1] + side[3]) / 2]}, {'wheel': -2 if down else 2}, frames=3)
    if click:
        e.click(name, frames=frames)


def world_solids(path):
    """Ids of the solids inside the world block of a VMF."""
    txt = open(path, encoding='utf-8').read()
    a = txt.index('\nworld')
    depth, i, out = 0, txt.index('{', a), []
    j = i
    while True:
        c = txt[j]
        if c == '{':
            depth += 1
        elif c == '}':
            depth -= 1
            if depth == 0:
                break
        j += 1
    block = txt[i:j]
    for m in re.finditer(r'\n\tsolid\r?\n\t\{\r?\n\t\t"id" "(\d+)"', block):
        out.append(int(m.group(1)))
    return out


def searched(e):
    """The search runs on a worker: its result once it is in."""
    t0 = time.time()
    while time.time() - t0 < 120:
        d = det(e)
        if d['scanned'] and not d['busy']:
            return d
        time.sleep(0.2)
    return det(e)


e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    check(to_opt_mode(e) == 'opt', 'Alt+7 → «Оптимизация»')
    e.call(cmd='camera', pos=[150, 150, 400], ang=[40, 40])
    reach(e, 'opt:detail:scan', frames=6)
    d = searched(e)
    got = {by_id.get(c['id'], c['id']) for c in d.get('cands', [])}
    want = set(SMALL) | SEALING
    check(got == want, f'found the small world blocks ({len(got)}): extra {sorted(map(str, got - want))}, missing {sorted(want - got)}')
    e.settle(8)
    check(True, 'shot ' + e.shot('1_found'))
    cam0 = e.call(cmd='status').get('camera')
    reach(e, 'opt:detail:next', frames=4)
    reach(e, 'opt:detail:next', frames=4)
    check(det(e)['cur'] == 2 and e.call(cmd='status').get('camera') != cam0, '› steps and the camera goes to the block')
    check(det(e).get('ready') == 'сначала «Проверить сборкой»', f'«Сделать деталью» waits for the check: {det(e).get("ready")}')
    reach(e, 'opt:detail:check', frames=6)
    t0 = time.time()
    while time.time() - t0 < 900:
        d = det(e)
        if not d.get('checking') and d.get('checked'):
            break
        time.sleep(1)
    c = d.get('checked') or {}
    print('  check:', json.dumps(c, ensure_ascii=False)[:600])
    check('error' not in c, f'check build finished in {c.get("sec")} s, {c.get("rounds")} rounds: {c.get("error")}')
    sealing = {by_id.get(i, i) for i in c.get('sealing', [])}
    check(SEALING <= sealing, f'the blocks closing the map stay world: {sorted(map(str, sealing))}')
    check(not (sealing & set(SMALL)), f'no small block inside the room was kept back: {sorted(map(str, sealing & set(SMALL)))}')
    b, a = c.get('before', {}), c.get('after', {})
    check(a.get('leaves', 1e9) < b.get('leaves', 0) and a.get('portals', 1e9) < b.get('portals', 0), f'leaves {b.get("leaves")} → {a.get("leaves")}, portals {b.get("portals")} → {a.get("portals")}')
    reach(e, 'opt:detail:apply', click=False)
    e.settle(8)
    check(True, 'shot ' + e.shot('2_checked'))
    moved = len(c.get('moved', []))
    undo0 = e.call(cmd='status').get('undo') or 0
    reach(e, 'opt:detail:apply', frames=8)
    check((e.call(cmd='status').get('undo') or 0) == undo0 + 1, 'one undo step')
    e.settle(8)
    check(True, 'shot ' + e.shot('3_applied'))
    e.ctrl('z')
    e.call(cmd='opt', op='detail_scan')
    searched(e)
    check(det(e)['count'] == len(want), 'Ctrl+Z: the blocks are world blocks again')
    e.ctrl('y')
    e.call(cmd='opt', op='detail_scan')
    searched(e)
    check(det(e)['count'] == len(SEALING), f'Ctrl+Y: only the sealing blocks are left in the world ({det(e)["count"]})')
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(not e.unsaved(), 'Ctrl+S saved')
finally:
    e.stop()

ws = {by_id.get(i, i) for i in world_solids(vmf)}
check(SEALING <= ws and not (ws & set(SMALL)), f'saved: sealing blocks in the world, the small ones out of it ({sorted(map(str, ws & (set(SMALL) | SEALING)))})')
check(open(vmf, encoding='utf-8').read().count('"classname" "func_detail"') == 1 and moved == len(SMALL), f'one func_detail with {moved} blocks')

e = A.Ed(tag + 'b', args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    st = e.call(cmd='status')
    check(st.get('loaded') and not e.unsaved(), f'reopened: {st.get("brushes")} brushes')
finally:
    e.stop()

cdir = A.W + '/compile'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
open(f'{cdir}/before.vmf', 'wb').write(orig)
shutil.copyfile(vmf, f'{cdir}/after.vmf')
res = {}
for k in ('before', 'after'):
    bsp, log = bspray.compile_map(f'{cdir}/{k}.vmf', rad=False)
    check(bsp is not None and 'leaked' not in log.lower(), f'{k}: compiled without a leak')
    res[k] = bspray.Bsp(bsp) if bsp else None
if res['before'] and res['after']:
    lb, la = res['before'].leaves_n(), res['after'].leaves_n()
    cb, vb = res['before'].portals_vis()
    ca, va = res['after'].portals_vis()
    print(f'  leaves {lb} → {la}, vis clusters {cb} → {ca}, visible pairs {vb} → {va}')
    check(la < lb, f'fewer leaves in the BSP: {lb} → {la}')
    check(ca < cb, f'fewer visibility clusters: {cb} → {ca}')
if not A.FAILS:
    shutil.rmtree(cdir, ignore_errors=True)
A.finish()
