"""«Невидимые грани» by real input on a sealed sandbox room built for it, then proved on the compiled map.

The room has: a world step capped by a bigger detail slab (its top is hidden), two crates side by side, a small
block inside a big one, a crate against glass, two crates with a decal between them, a crate against a door, and
two more crates whose shared faces the check unticks one of. In the «Оптимизация» mode: «Найти невидимые грани»,
step with ‹ ›, «Показать» moves the camera, untick one face, «Перекрасить» is one undo step (Ctrl+Z / Ctrl+Y),
Ctrl+S, the old materials are kept beside the map; reopen → «Вернуть как было» → the file is byte for byte the
first one. The map before and after is compiled (vbsp, vvis, vrad): fewer drawn faces and less lightmap, and rays
from 40 points in the room in 400 directions meet the same material at the same distance in both.

usage: python opt_hidden.py [scale]"""
import json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'hid{int(scale * 10)}'
A.W = A.SB + '/sbhidden'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfhidden.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None

BRICK, FLOOR, WOOD, METAL = 'BRICK/BRICKWALL001A', 'CONCRETE/CONCRETEFLOOR001A', 'WOOD/WOODWALL009A', 'METAL/METALWALL001A'
GLASS = 'GLASS/GLASSWINDOW018A'
nid = [1000]


def box(lo, hi, mat):
    nid[0] += 1
    return A.box(*lo, *hi, mat, nid[0]), nid[0]


def ent(cls, solids, keys=''):
    nid[0] += 1
    return f'entity\n{{\n\t"id" "{nid[0]}"\n\t"classname" "{cls}"\n{keys}' + ''.join(solids) + '}\n'


world, details, ents, ids = [], [], [], {}


def w(name, lo, hi, mat=BRICK):
    s, i = box(lo, hi, mat)
    world.append(s)
    ids[name] = i


def d(name, lo, hi, mat=WOOD):
    s, i = box(lo, hi, mat)
    details.append(s)
    ids[name] = i


S = 1024
t = 16
w('floor', (-t, -t, -t), (S + t, S + t, 0))
w('roof', (-t, -t, 256), (S + t, S + t, 256 + t))
w('wall_w', (-t, -t, 0), (0, S + t, 256))
w('wall_e', (S, -t, 0), (S + t, S + t, 256))
w('wall_s', (0, -t, 0), (S, 0, 256))
w('wall_n', (0, S, 0), (S, S + t, 256))
w('step', (100, 100, 0), (164, 164, 16), FLOOR)
d('slab', (92, 92, 16), (172, 172, 24))
w('crate_a', (300, 100, 0), (364, 164, 64), WOOD)
d('crate_b', (364, 100, 0), (428, 164, 64))
d('big', (500, 100, 0), (628, 228, 128), METAL)
w('small', (540, 140, 40), (572, 172, 72), WOOD)
w('plinth', (700, 600, 0), (800, 700, 32), FLOOR)
d('cladding', (692, 592, 0), (808, 708, 40))
w('crate_c', (700, 100, 0), (764, 164, 64), WOOD)
d('glass', (764, 100, 0), (828, 164, 64), GLASS)
w('crate_d', (100, 400, 0), (164, 464, 64), WOOD)
d('crate_e', (164, 400, 0), (228, 464, 64))
w('crate_f', (300, 400, 0), (364, 464, 64), WOOD)
w('crate_h', (500, 400, 0), (564, 464, 64), WOOD)
d('crate_i', (564, 400, 0), (628, 464, 64))
door, door_id = box((364, 400, 0), (428, 464, 64), METAL)
ids['door'] = door_id
ents.append(ent('func_detail', details))
ents.append(ent('func_door', [door], '\t"targetname" "door1"\n\t"speed" "100"\n\t"movedir" "0 90 0"\n\t"spawnflags" "0"\n'))
ents.append(ent('infodecal', [], '\t"texture" "decals/lambdaspray_2a"\n\t"origin" "164 432 32"\n'))
ents.append(ent('info_player_start', [], '\t"origin" "800 800 8"\n\t"angles" "0 0 0"\n'))
ents.append(ent('light', [], '\t"_light" "255 240 220 600"\n\t"origin" "512 512 200"\n'))

# side order of A.box: 0 top, 1 bottom, 2 -x, 3 +x, 4 +y, 5 -y
EXPECT = {('step', 0), ('crate_a', 3), ('crate_h', 3)} | {('small', k) for k in range(6)} | {('plinth', k) for k in (0, 2, 3, 4, 5)}
UNTICK = ('plinth', 3)

name = 'hidden'
mdir = f'{A.MAPS}/{name}'
os.makedirs(mdir)
vmf = f'{mdir}/{name}.vmf'
text0 = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
         'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world) + '}\n' + ''.join(ents))
open(vmf, 'w', newline='\r\n').write(text0)
json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{mdir}/{name}.rhproj', 'w'), indent=1)
orig = open(vmf, 'rb').read()
by_id = {v: k for k, v in ids.items()}


def hidden(e):
    return e.call(cmd='opt', op='hidden')


def wait_scan(e):
    h = {}
    t0 = time.time()
    while time.time() - t0 < 120:
        h = hidden(e)
        if h.get('scanned') and not h.get('busy'):
            break
        time.sleep(0.2)
    return h


def to_opt_mode(e):
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    if not e.rects().get('opt:hidden:scan'):
        e.click('seg:Оптимизация', frames=6)
    return e.call(cmd='ui').get('work_mode')


def materials(path):
    """(brush id, side index) -> material in a saved VMF."""
    out, cur, side = {}, None, -1
    depth = 0
    for line in open(path, encoding='utf-8', errors='replace'):
        s = line.strip()
        if s == '{':
            depth += 1
            continue
        if s == '}':
            depth -= 1
            continue
        if s == 'solid':
            cur, side = None, -1
        elif s == 'side':
            side += 1
        elif s.startswith('"id"') and cur is None and side == -1:
            cur = int(s.split('"')[3])
        elif s.startswith('"material"') and cur is not None:
            out[(cur, side)] = s.split('"')[3]
    return out


e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    check(to_opt_mode(e) == 'opt', 'Alt+7 → «Оптимизация»')
    check(e.rect('opt:hidden:scan') is not None, 'the panel has «Найти невидимые грани»')
    e.call(cmd='camera', pos=[200, 700, 200], ang=[35, -60])
    e.click('opt:hidden:scan', frames=6)
    h = wait_scan(e)
    got = {(by_id.get(f['brush'], f['brush']), f['side']) for f in h.get('faces', [])}
    check(got == EXPECT, f'found exactly the hidden faces ({len(got)}): extra {sorted(got - EXPECT, key=str)}, missing {sorted(EXPECT - got, key=str)}')
    check(h.get('decal') == 1, f'the face at the decal is left alone ({h.get("decal")})')
    check(not any(by_id.get(f['brush']) in ('door', 'glass', 'crate_c', 'crate_f') for f in h.get('faces', [])), 'nothing at the glass or the door')
    check(h.get('compiler', 0) > 0, f'faces the compiler drops by itself are named apart ({h.get("compiler")})')
    print(f"  search {h.get('ms')} ms, {h.get('count')} faces, ≈ {h.get('luxels')} light samples")
    e.settle(8)
    check(True, 'shot ' + e.shot('1_found'))

    # step to the face to untick with the arrows, as a hand would
    faces = h['faces']
    want = next(i for i, f in enumerate(faces) if (by_id.get(f['brush']), f['side']) == UNTICK)
    cam0 = e.call(cmd='status').get('camera')
    for _ in range(len(faces)):
        cur = hidden(e)['cur']
        if cur == want:
            break
        e.click('opt:hidden:next' if cur < want else 'opt:hidden:prev', frames=4)
    h = hidden(e)
    check(h['cur'] == want, f'‹ › reach the face {want} (at {h["cur"]})')
    check(e.call(cmd='status').get('camera') != cam0, 'stepping moves the camera to the face')
    e.settle(8)
    check(True, 'shot ' + e.shot('2_step'))
    e.click('opt:hidden:tick', frames=4)
    h = hidden(e)
    check(h['on'] == len(EXPECT) - 1 and not h['faces'][want]['on'], f'one face unticked: {h["on"]} of {h["count"]} to repaint')

    undo0 = e.call(cmd='status').get('undo')
    e.click('opt:hidden:apply', frames=8)
    h = hidden(e)
    st = e.call(cmd='status')
    check(st.get('undo') == (undo0 or 0) + 1 if undo0 is not None else True, f'one undo step ({undo0} → {st.get("undo")})')
    check(h.get('back') == len(EXPECT) - 1, f'«Вернуть как было» counts {h.get("back")}')
    e.settle(8)
    check(True, 'shot ' + e.shot('3_applied'))
    e.ctrl('z')
    check(hidden(e).get('back') == 0, 'Ctrl+Z: the faces have their materials again')
    e.ctrl('y')
    check(hidden(e).get('back') == len(EXPECT) - 1, 'Ctrl+Y: repainted again')
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(not e.unsaved(), 'Ctrl+S saved')
finally:
    e.stop()

m = materials(vmf)
nodraw = {(by_id.get(b), s) for (b, s), v in m.items() if v.upper() == 'TOOLS/TOOLSNODRAW'}
check(nodraw == EXPECT - {UNTICK}, f'the saved map has nodraw on exactly the ticked faces: extra {sorted(nodraw - EXPECT, key=str)}, missing {sorted(EXPECT - {UNTICK} - nodraw, key=str)}')
kept = json.load(open(f'{mdir}/{name}.nodraw.json', encoding='utf-8'))['faces']
check(len(kept) == len(EXPECT) - 1 and all(k['material'] in (WOOD, FLOOR) for k in kept), f'old materials kept beside the map ({len(kept)})')
check('nodraw' not in open(vmf, encoding='utf-8').read().lower().replace('tools/toolsnodraw', ''), 'no extra keys in the VMF')
after = open(vmf, 'rb').read()
lines_changed = sum(1 for a, b in zip(orig.split(b'\n'), after.split(b'\n')) if a != b)
check(len(orig.split(b'\n')) == len(after.split(b'\n')) and lines_changed == len(EXPECT) - 1, f'only the material lines changed ({lines_changed})')

# the compiled map: before and after
cdir = A.W + '/compile'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
shutil.copyfile(f'{A.MAPS}/{name}/{name}.vmf', f'{cdir}/after.vmf')
open(f'{cdir}/before.vmf', 'wb').write(orig)
res = {}
for k in ('before', 'after'):
    bsp, log = bspray.compile_map(f'{cdir}/{k}.vmf')
    check(bsp is not None and 'leaked' not in log.lower(), f'{k}: compiled without a leak')
    res[k] = bspray.Bsp(bsp) if bsp else None
if res['before'] and res['after']:
    fb, fa = res['before'].faces_n(), res['after'].faces_n()
    lb, la = res['before'].lighting(), res['after'].lighting()
    print(f'  faces {fb} → {fa}, lightmap {lb} → {la} bytes')
    check(fa < fb, f'fewer faces in the BSP: {fb} → {fa}')
    check(la < lb, f'less lightmap: {lb} → {la} bytes')
    boxes = [(100, 100, 0, 164, 164, 24), (300, 100, 0, 428, 164, 64), (500, 100, 0, 628, 228, 128), (700, 100, 0, 828, 164, 64),
             (100, 400, 0, 228, 464, 64), (300, 400, 0, 428, 464, 64), (500, 400, 0, 628, 464, 64), (692, 592, 0, 808, 708, 40)]
    eyes = []
    for x in range(40, 1000, 120):
        for y in range(40, 1000, 190):
            p = (x + 0.37, y + 0.61, 40 + (x * 7 + y) % 180 + 0.13)
            if not any(b[0] - 8 <= p[0] <= b[3] + 8 and b[1] - 8 <= p[1] <= b[4] + 8 and b[2] - 8 <= p[2] <= b[5] + 8 for b in boxes):
                eyes.append(p)
    dirs = bspray.directions(400)
    t0 = time.time()
    hb = bspray.first_hits(res['before'].drawn_faces(), eyes, dirs, see_through=(GLASS,))
    ha = bspray.first_hits(res['after'].drawn_faces(), eyes, dirs, see_through=(GLASS,))
    diff = [(i, a, b) for i, (a, b) in enumerate(zip(hb, ha)) if a[0] != b[0] or (a[1] is not None and b[1] is not None and abs(a[1] - b[1]) > 0.5)]
    seen = sum(1 for x in hb if x[0])
    check(seen > len(hb) * 0.9, f'rays meet faces: {seen} of {len(hb)}')
    check(not diff, f'what a player sees is the same: {len(eyes)} points × {len(dirs)} directions, {len(diff)} differ {diff[:3]} ({time.time() - t0:.0f} s)')
    # the same test must notice a face that shows: the top of the crate by the glass painted nodraw
    ctl = orig.decode('utf-8').split('\n')
    sid = ids['crate_c']
    at = next(i for i, ln in enumerate(ctl) if f'"id" "{sid * 10}"' in ln)
    k = next(i for i in range(at, at + 6) if '"material"' in ctl[i])
    ctl[k] = ctl[k].replace(WOOD, 'TOOLS/TOOLSNODRAW')
    open(f'{cdir}/control.vmf', 'w', encoding='utf-8', newline='').write('\n'.join(ctl))
    cb, _ = bspray.compile_map(f'{cdir}/control.vmf', vis=False, rad=False)
    hc = bspray.first_hits(bspray.Bsp(cb).drawn_faces(), eyes, dirs, see_through=(GLASS,)) if cb else []
    nctl = sum(1 for a, b in zip(hb, hc) if a[0] != b[0] or (a[1] is not None and b[1] is not None and abs(a[1] - b[1]) > 0.5))
    check(nctl > 0, f'control: a visible crate top painted nodraw changes {nctl} rays')

# reopen: «Вернуть как было» after a save
e = A.Ed(tag + 'b', args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    to_opt_mode(e)
    for _ in range(40):
        if hidden(e).get('back'):
            break
        e.settle(3)
    check(hidden(e).get('back') == len(EXPECT) - 1, f'after reopening «Вернуть как было» offers {hidden(e).get("back")}')
    e.settle(6)
    check(True, 'shot ' + e.shot('4_reopened'))
    e.click('opt:hidden:restore', frames=8)
    check(hidden(e).get('back') == 0, 'restored')
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
finally:
    e.stop()
check(open(vmf, 'rb').read() == orig, 'the saved map is byte for byte the first one')
if not A.FAILS:
    shutil.rmtree(cdir, ignore_errors=True)
A.finish()
