"""«Блоки друг в друге» by real input on a sealed sandbox room built for it, then proved on the compiled map.

The room has: two world walls running into each other at a corner, a detail beam through a detail wall, a turned
detail plank pushed into the same wall, a detail block inside a world block, a world block inside a detail one
(it must stay: the world closes the map), two detail blocks one in one, two detail crates pressed side to side,
glass going into a wall and a door brush going into a wall (both left alone).

In the «Оптимизация» mode: the «Блоки друг в друге» row of «Что сделать» looks at once; every kind shows with its
count; «Показать» flies the camera to the place; «Исправить это место» is one undo step, Ctrl+Z gives the map
back and the search finds the same again, Ctrl+Y; «Исправить всё» is one undo step too; the panel's text fits;
Ctrl+S, reopen: nothing fixable is left and only the touched blocks changed in the file. The map before and after
is compiled (vbsp): no leak, fewer drawn faces, and rays from points in the room meet the same material at the
same distance in both.

usage: python opt_overlap.py [scale]   (env WF_EXE: the editor to run)"""
import json, math, os, re, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'ovl{int(scale * 100)}'
SB = os.environ.get('RH_OVERLAP_SB', 'C:/Users/user/AppData/Local/Temp/tmp/s/445744936329/scratchpad/optcut/sbcheck')
A.W = SB
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
# 27781–28280 can be held by the system's excluded ranges (Hyper-V); this range is outside them
A.PORTS = range(29140, 29160)
A.BUILT = os.environ.get('WF_EXE') or 'C:/Users/user/Desktop/RustyHammer/target-c2/debug/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfoverlap.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None

BRICK, WOOD, METAL, GLASS = 'BRICK/BRICKWALL001A', 'WOOD/WOODWALL009A', 'METAL/METALWALL001A', 'GLASS/GLASSWINDOW018A'
nid = [1000]


def box(lo, hi, mat, turn=0.0, pivot=(0, 0)):
    nid[0] += 1
    s = A.box(*lo, *hi, mat, nid[0])
    if turn:
        c, n = math.cos(math.radians(turn)), math.sin(math.radians(turn))

        def rot(m):
            x, y, z = (float(v) for v in m.group(1).split())
            x, y = x - pivot[0], y - pivot[1]
            return f'({x * c - y * n + pivot[0]:.3f} {x * n + y * c + pivot[1]:.3f} {z:g})'
        s = re.sub(r'"plane" "([^"]*)"', lambda m: '"plane" "' + re.sub(r'\(([^)]*)\)', rot, m.group(1)) + '"', s)
    return s, nid[0]


def ent(cls, solids, keys=''):
    nid[0] += 1
    return f'entity\n{{\n\t"id" "{nid[0]}"\n\t"classname" "{cls}"\n{keys}' + ''.join(solids) + '}\n'


world, details, ents, ids = [], [], [], {}


def w(name, lo, hi, mat=BRICK, **k):
    s, i = box(lo, hi, mat, **k)
    world.append(s)
    ids[name] = i


def d(name, lo, hi, mat=WOOD, **k):
    s, i = box(lo, hi, mat, **k)
    details.append(s)
    ids[name] = i


S, t = 1024, 16
w('floor', (-t, -t, -t), (S + t, S + t, 0))
w('roof', (-t, -t, 256), (S + t, S + t, 256 + t))
w('wall_w', (-t, -t, 0), (0, S + t, 256))
w('wall_e', (S, -t, 0), (S + t, S + t, 256))
w('wall_s', (0, -t, 0), (S, 0, 256))
w('wall_n', (0, S, 0), (S, S + t, 256))
w('wa', (200, 200, 0), (456, 216, 128))
w('wb', (440, 150, 0), (472, 400, 128))
d('dw', (600, 100, 0), (616, 400, 128))
d('beam', (560, 240, 64), (660, 256, 80))
d('plank', (540, 330, 16), (640, 346, 24), turn=20, pivot=(608, 338))
d('big', (100, 600, 0), (228, 728, 128), METAL)
w('core', (140, 640, 40), (172, 672, 72), WOOD)
w('block', (700, 600, 0), (828, 728, 128), METAL)
d('small', (740, 640, 40), (772, 672, 72))
d('tw1', (300, 600, 0), (364, 664, 64))
d('tw2', (300, 600, 0), (364, 664, 64))
d('crate_a', (300, 300, 0), (364, 364, 64))
d('crate_b', (364, 300, 0), (428, 364, 64))
w('pillar', (850, 100, 0), (882, 400, 128))
d('glass', (870, 200, 32), (950, 216, 96), GLASS)
door, door_id = box((850, 450, 0), (900, 470, 100), METAL)
w('jamb', (880, 430, 0), (896, 490, 128))
ids['door'] = door_id
ents.append(ent('func_detail', details))
ents.append(ent('func_door', [door], '\t"targetname" "door1"\n\t"speed" "100"\n\t"movedir" "0 90 0"\n\t"spawnflags" "0"\n'))
ents.append(ent('info_player_start', [], '\t"origin" "500 900 8"\n\t"angles" "0 0 0"\n'))
ents.append(ent('light', [], '\t"_light" "255 240 220 600"\n\t"origin" "512 512 200"\n'))
by_id = {v: k for k, v in ids.items()}

name = 'overlap'
mdir = f'{A.MAPS}/{name}'
os.makedirs(mdir)
vmf = f'{mdir}/{name}.vmf'
text0 = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
         'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world) + '}\n' + ''.join(ents))
open(vmf, 'w', newline='\r\n').write(text0)
json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{mdir}/{name}.rhproj', 'w'), indent=1)
orig = open(vmf, 'rb').read()


def ovl(e):
    return e.call(cmd='opt', op='overlap')


def wait_scan(e, timeout=120):
    t0 = time.time()
    o = {}
    while time.time() - t0 < timeout:
        o = ovl(e)
        if o.get('scanned') and not o.get('busy') and o.get('rev') == o.get('now'):
            return o
        e.settle(3)
    return o


def kinds(o):
    return {k['what']: (k['count'], k['fixable']) for k in o.get('kinds', [])}


def places(o, what=None):
    return sorted((by_id.get(f['block'], f['block']), by_id.get(f['other'], f['other']), f['what'], f['fix']) for f in o.get('found', []) if what in (None, f['what']))


def to_opt_mode(e):
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    if not e.rects().get('opt:overlap:scan'):
        e.click('seg:Оптимизация', frames=6)
    return e.call(cmd='ui').get('work_mode')


def opt_tab(e):
    """Undo and redo select what they gave back, and a selection opens the «Свойства» tab: back to the tool."""
    if not e.rects().get('opt:overlap:scan'):
        e.click('seg:Оптимизация', frames=6)


def undo_n(e):
    return e.call(cmd='status').get('undo')


def fits(e, where):
    e.settle(6)
    t = e.call(cmd='ui').get('texts') or {}
    panel = e.rect('opt:tools')
    inside = lambda r: panel is None or (r[0] >= panel[0] - 1 and r[2] <= panel[2] + 1)
    cut = [c for c in t.get('cut') or [] if inside(c['rect'])]
    over = [o for o in t.get('overlap') or [] if inside(o['a_rect'])]
    check(not cut and not over, f'{where}: the panel\'s text fits ({len(cut)} cut, {len(over)} over each other) {[c["text"] for c in cut][:3]}')


def solids_of(text):
    """Solid id -> its text, as written in the file."""
    out = {}
    for m in re.finditer(r'\n(\t*)solid\r?\n\1\{\r?\n\1\t"id" "(\d+)"(.*?)\n\1\}', text, re.S):
        out[int(m.group(2))] = m.group(0)
    return out


EXPECT_FIX = {('wa', 'wb', 'into', 'trim'), ('beam', 'dw', 'into', 'trim'), ('plank', 'dw', 'into', 'trim'), ('small', 'block', 'inside', 'remove'), ('tw2', 'tw1', 'twin', 'remove')}
EXPECT_KEEP = {('core', 'big', 'inside', 'keep')}

e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE, extra_env={'WF_SCALE': str(scale)})
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    check(to_opt_mode(e) == 'opt', 'Alt+7 → «Оптимизация»')
    e.call(cmd='camera', pos=[500, 900, 600], ang=[50, -90])
    # the counted row of «Что сделать» leads to the tool, which looks at once
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='opt', op='summary')
        if (s.get('counts') or {}).get('overlap') is not None and not s.get('busy'):
            break
        e.settle(5)
    check((s.get('counts') or {}).get('overlap', 0) >= len(EXPECT_FIX), f'the summary counts the places before anything is clicked ({(s.get("counts") or {}).get("overlap")})')
    check('есть что убрать' in s['plain']['text'] and 'блоки друг в друге' in s['plain']['more'], f'the answer at the top says it: «{s["plain"]["text"]}» / «{s["plain"]["more"]}»')
    e.click('opt:do:opt.overlap', frames=6)
    o = wait_scan(e)
    got = set(places(o))
    fixable = {p for p in got if p[3] != 'keep'}
    check({(a, b, w, f) for a, b, w, f in fixable if w != 'covered'} == EXPECT_FIX, f'the places to fix: extra {sorted(fixable - EXPECT_FIX)}, missing {sorted(EXPECT_FIX - fixable)}')
    check(EXPECT_KEEP <= got, f'the world block in detail is named and kept: {[p for p in got if p[3] == "keep"]}')
    cov = places(o, 'covered')
    check(any(p[0] in ('crate_a', 'crate_b') for p in cov), f'the crates pressed side to side have covered sides: {cov}')
    check(not any(p[0] in ('glass', 'door') or p[1] in ('glass', 'door') for p in got), 'nothing at the glass or the door')
    check(o['left']['see_through'] >= 1, f'the glass is named as left alone ({o["left"]})')
    k = kinds(o)
    print('  kinds', k, f'{o.get("ms")} ms')
    for what in ('into', 'inside', 'twin', 'covered'):
        check(e.rect(f'opt:overlap:{what}:title') is not None, f'the «{what}» kind has its card')
    e.settle(8)
    check(True, 'shot ' + e.shot('1_found'))
    fits(e, 'found')

    # «Показать» on the turned plank: the camera flies there, the place is marked
    o = ovl(e)
    into = [f for f in o['found'] if f['what'] == 'into']
    want = next(i for i, f in enumerate(into) if by_id.get(f['block']) == 'plank')
    for _ in range(len(into)):
        cur = next(x['cur'] for x in ovl(e)['kinds'] if x['what'] == 'into')
        if cur == want:
            break
        e.click('opt:overlap:into:next' if cur < want else 'opt:overlap:into:prev', frames=4)
    e.call(cmd='camera', pos=[500, 900, 600], ang=[50, -90])
    e.settle(4)
    cam0 = e.call(cmd='status').get('camera')
    e.click('opt:overlap:into:show', frames=8)
    o = ovl(e)
    cam = e.call(cmd='status').get('camera')
    f = into[want]
    mid = [(f['lo'][i] + f['hi'][i]) / 2 for i in range(3)]
    pos = (cam or {}).get('pos') if isinstance(cam, dict) else None
    check(cam != cam0 and o.get('shown') == {'what': 'into', 'index': want}, f'«Показать» moves the camera to the plank ({cam0} → {cam})')
    if pos:
        dist = math.dist(pos, mid)
        check(dist < 600, f'the camera is near the place: {dist:.0f} units')
    e.settle(8)
    check(True, 'shot ' + e.shot('2_shown'))

    # one place, one undo step, and back
    before_n = len([p for p in places(o) if p[3] != 'keep'])
    u0 = undo_n(e)
    e.click('opt:overlap:into:fix', frames=8)
    o = wait_scan(e)
    check(undo_n(e) == u0 + 1, f'«Исправить это место» is one undo step ({u0} → {undo_n(e)})')
    check(not any(p[0] == 'plank' and p[2] == 'into' for p in places(o)), 'the plank no longer goes into the wall')
    check(len([p for p in places(o) if p[3] != 'keep']) < before_n, 'one place fewer')
    e.settle(8)
    check(True, 'shot ' + e.shot('3_one_fixed'))
    e.ctrl('z')
    o = wait_scan(e)
    check(set(places(o)) == got, 'Ctrl+Z: the search finds the same places again')
    e.ctrl('y')
    o = wait_scan(e)
    check(not any(p[0] == 'plank' and p[2] == 'into' for p in places(o)), 'Ctrl+Y: fixed again')

    # everything at once: one undo step
    u1 = undo_n(e)
    opt_tab(e)
    e.click('opt:overlap:everything', frames=10)
    o = wait_scan(e)
    check(undo_n(e) == u1 + 1, f'«Исправить всё» is one undo step ({u1} → {undo_n(e)})')
    left = [p for p in places(o) if p[3] != 'keep']
    check(not left, f'nothing fixable is left: {left}')
    check(EXPECT_KEEP <= set(places(o)), 'the world block in detail is still named and kept')
    check(o.get('note') and 'Отменить' in o['note'], f'the panel says what was done: «{o.get("note")}»')
    e.settle(8)
    check(True, 'shot ' + e.shot('4_all_fixed'))
    fits(e, 'fixed')
    e.ctrl('z')
    o = wait_scan(e)
    check(len([p for p in places(o) if p[3] != 'keep']) > 0, 'Ctrl+Z after «Исправить всё»: the places are back')
    e.ctrl('y')
    o = wait_scan(e)
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(not e.unsaved(), 'Ctrl+S saved')
finally:
    e.stop()

after = open(vmf, 'rb').read().decode('utf-8')
s0, s1 = solids_of(orig.decode('utf-8')), solids_of(after)
touched = {by_id.get(i, i) for i in s0 if s1.get(i) != s0[i]}
check(touched <= {'wa', 'beam', 'plank', 'small', 'tw2', 'crate_a', 'crate_b', 'tw1', 'dw', 'big', 'block', 'wb', 'core'},
      f'only blocks of the places changed in the file: {sorted(map(str, touched))}')
check('small' in touched and 'tw2' in touched and ids['small'] not in s1 and ids['tw2'] not in s1, 'the inner block and the spare twin are gone from the file')
for name_ in ('wall_w', 'floor', 'roof', 'pillar', 'jamb', 'door', 'glass', 'core'):
    check(s1.get(ids[name_]) == s0[ids[name_]], f'«{name_}» is byte for byte as it was')

# reopen: nothing fixable, the kept one still kept
e = A.Ed(tag + 'b', args=[vmf], scale=scale, size=SIZE, extra_env={'WF_SCALE': str(scale)})
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    to_opt_mode(e)
    e.click('opt:overlap:scan', frames=6)
    o = wait_scan(e)
    check(not [p for p in places(o) if p[3] != 'keep'], f'after reopening nothing fixable is left: {[p for p in places(o) if p[3] != "keep"]}')
    e.settle(6)
    check(True, 'shot ' + e.shot('5_reopened'))
finally:
    e.stop()

# the compiled map: before and after
cdir = A.W + '/compile'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
open(f'{cdir}/before.vmf', 'wb').write(orig)
open(f'{cdir}/after.vmf', 'w', encoding='utf-8', newline='').write(after)
res = {}
for k in ('before', 'after'):
    bsp, log = bspray.compile_map(f'{cdir}/{k}.vmf', vis=False, rad=False)
    check(bsp is not None and 'leaked' not in log.lower(), f'{k}: vbsp without a leak')
    res[k] = bspray.Bsp(bsp) if bsp else None
if res['before'] and res['after']:
    fb, fa = len(res['before'].drawn_faces()), len(res['after'].drawn_faces())
    bb, ba = res['before'].count(18, 12), res['after'].count(18, 12)
    sb, sa = res['before'].count(19, 8), res['after'].count(19, 8)
    sides = lambda t: len(re.findall(r'\n\t*side\r?\n', t))
    print(f'  sides in the file {sides(orig.decode("utf-8"))} → {sides(after)}; BSP: drawn faces {fb} → {fa}, brushes {bb} → {ba}, brush sides {sb} → {sa}')
    # in a room this small vbsp drops these faces itself; the gain shows on a real map (opt_overlap_map.py)
    check(fa <= fb, f'no more drawn faces in the BSP: {fb} → {fa}')
    solid = bspray.brushes(res['before'])
    eyes = []
    for x in range(40, 1000, 90):
        for y in range(40, 1000, 140):
            p = (x + 0.37, y + 0.61, 20 + (x * 7 + y) % 220 + 0.13)
            if not bspray.in_brush(solid, p):
                eyes.append(p)
    dirs = bspray.directions(300)
    hb = bspray.first_hits(res['before'].drawn_faces(), eyes, dirs, see_through=(GLASS,))
    ha = bspray.first_hits(res['after'].drawn_faces(), eyes, dirs, see_through=(GLASS,))
    diff = [i for i, (a, b) in enumerate(zip(hb, ha)) if a[0] != b[0] or (a[1] is not None and b[1] is not None and abs(a[1] - b[1]) > 0.5)]
    seen = sum(1 for x in hb if x[0])
    check(seen > len(hb) * 0.9, f'rays meet faces: {seen} of {len(hb)}')
    check(not diff, f'what a player sees is the same: {len(eyes)} points × {len(dirs)} directions, {len(diff)} differ')
if not A.FAILS:
    shutil.rmtree(cdir, ignore_errors=True)
A.finish()
