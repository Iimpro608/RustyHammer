"""«Дальность моделей» by real input on a sandbox room with cans, drums, a couch and a lamp post, then proved on
the compiled map.

The two drums are selected (through the control port), «Выбранные модели» takes them at the distance of their
size, a click on the slider changes it, the sphere and rings are looked at, «Поставить дальность» is one undo
step. «Все мелкие без дальности» then takes the cans and the couch by size and leaves the lamp post and the drums
alone. Ctrl+Z / Ctrl+Y, Ctrl+S, reopen. vbsp writes the distances into the static props of the BSP.

usage: python opt_fade.py [scale]"""
import json, os, re, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'fad{int(scale * 10)}'
A.W = A.SB + '/sbfade'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wffade.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
U = 0.01905

# models a prop_static may use (no physics-only prop_data): a lamp, a gas meter, a chair, a lamp post
CAN, DRUM, COUCH, LAMP = 'models/props_c17/light_cagelight01_off.mdl', 'models/props_c17/gasmeter002a.mdl', 'models/props_c17/chair_kleiner03a.mdl', 'models/props_c17/lamppost03a_off.mdl'
world = []
for i, (lo, hi) in enumerate([((-16, -16, -16), (2064, 2064, 0)), ((-16, -16, 512), (2064, 2064, 528)), ((-16, -16, 0), (0, 2064, 512)), ((2048, -16, 0), (2064, 2064, 512)),
                              ((0, -16, 0), (2048, 0, 512)), ((0, 2048, 0), (2048, 2064, 512))]):
    world.append(A.box(*lo, *hi, 'BRICK/BRICKWALL001A', 1001 + i))
props = []
cans = list(range(300, 306))
for k, i in enumerate(cans):
    props.append((i, CAN, (400 + 40 * k, 600, 4)))
drums = [310, 311]
props += [(310, DRUM, (900, 900, 0)), (311, DRUM, (960, 900, 0)), (320, COUCH, (1300, 600, 0)), (330, LAMP, (1500, 1500, 0))]
ents = 'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 200 8"\n\t"angles" "0 0 0"\n}\n'
ents += 'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 700"\n\t"origin" "1024 1024 400"\n}\n'
for i, m, o in props:
    ents += f'entity\n{{\n\t"id" "{i}"\n\t"classname" "prop_static"\n\t"model" "{m}"\n\t"origin" "{o[0]} {o[1]} {o[2]}"\n\t"angles" "0 0 0"\n\t"solid" "6"\n}}\n'
name = 'fade'
mdir = f'{A.MAPS}/{name}'
os.makedirs(mdir)
vmf = f'{mdir}/{name}.vmf'
text0 = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
         'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world) + '}\n' + ents)
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(text0)
json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{mdir}/{name}.rhproj', 'w'), indent=1)
orig = open(vmf, 'rb').read()


def fd(e):
    return e.call(cmd='opt', op='fade')


def reach(e, name, frames=4, click=True):
    """Scrolls the right panel with the wheel until the control is wholly on screen, then clicks it."""
    for _ in range(60):
        r, side = e.rect(name), e.rect('opt:tools')
        if not side:
            # a selection opens «Свойства»; the panel tab brings «Оптимизация» back
            e.click('seg:Оптимизация', frames=6)
            continue
        if r and side and r[1] >= side[1] + 30 and r[3] <= side[3] - 4:
            break
        down = not r or r[3] > side[3] - 4
        e.inp({'move': [(side[0] + side[2]) / 2, (side[1] + side[3]) / 2]}, {'wheel': -2 if down else 2}, frames=3)
    if click:
        e.click(name, frames=frames)


def fades(path):
    out = {}
    txt = open(path, encoding='utf-8').read()
    for m in re.finditer(r'entity\r?\n\{\r?\n\t"id" "(\d+)"(.*?)\n\}', txt, re.S):
        kv = dict(re.findall(r'\n\t"([^"]+)" "([^"]*)"', m.group(2)))
        out[int(m.group(1))] = (kv.get('fademindist'), kv.get('fademaxdist'))
    return out


e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    check(e.call(cmd='ui').get('work_mode') == 'opt', 'Alt+7 → «Оптимизация»')
    e.call(cmd='select', ids=drums)
    e.call(cmd='camera', pos=[600, 300, 500], ang=[30, 45])
    reach(e, 'opt:fade:pick', frames=6)
    f = fd(e)
    check(f['count'] == 2 and f['pick'] == 'Selected', f'«Выбранные модели» took the two drums ({f["count"]})')
    check(f['metres'] == round(1800 * U), f'drums get the distance of their size by default: {f["metres"]} m')
    e.call(cmd='camera', pos=[930, -2600, 3200], ang=[45, 90])
    reach(e, 'opt:fade:metres', click=False)
    e.settle(8)
    check(True, 'shot ' + e.shot('0_sphere'))
    r = e.rect('opt:fade:metres')
    e.click_at(r[0] + (r[2] - r[0]) * 0.15, (r[1] + r[3]) / 2, frames=6)
    m1 = fd(e)['metres']
    check(m1 != f['metres'], f'a click on the slider changes the distance: {f["metres"]} → {m1} m')
    e.settle(8)
    check(True, 'shot ' + e.shot('1_drums'))
    undo0 = e.call(cmd='status').get('undo') or 0
    reach(e, 'opt:fade:apply', frames=8)
    check((e.call(cmd='status').get('undo') or 0) == undo0 + 1, 'one undo step')
    e.call(cmd='select', ids=[])
    reach(e, 'opt:fade:small', frames=6)
    f = fd(e)
    got = {c['id'] for c in f['copies']}
    check(set(cans) <= got and 320 in got and not (got & {330, *drums}), f'«Все мелкие»: the cans and the couch, not the lamp post or the drums: {sorted(got)}')
    ends = {c['id']: c['end'] for c in f['copies']}
    check(all(ends[i] == 1000 for i in cans) and ends.get(320) == 3000, f'distance by size: cans {ends.get(cans[0])}, couch {ends.get(320)}')
    e.call(cmd='camera', pos=[300, 300, 900], ang=[50, 45])
    e.settle(8)
    check(True, 'shot ' + e.shot('2_small'))
    reach(e, 'opt:fade:apply', frames=8)
    e.ctrl('z')
    check(e.call(cmd='opt', op='fade_small')['count'] == len(cans) + 1, 'Ctrl+Z: the small ones have no distance again')
    e.ctrl('y')
    check(e.call(cmd='opt', op='fade_clear') is not None, 'Ctrl+Y')
    try:
        left = e.call(cmd='opt', op='fade_small')['count']
    except Exception as x:
        left = 0 if 'всё в порядке' in str(x) else str(x)
    check(left == 0, f'Ctrl+Y: nothing small is left without a distance ({left})')
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(not e.unsaved(), 'Ctrl+S saved')
finally:
    e.stop()

fv = fades(vmf)
dm = str(round(m1 / U))
check(all(fv[i][1] == dm for i in drums), f'saved: drums fade at {dm} units ({m1} m): {[fv[i] for i in drums]}')
check(all(fv[i] == ('800', '1000') for i in cans) and fv[320] == ('2400', '3000') and fv[330] == (None, None), f'saved: cans {fv[cans[0]]}, couch {fv[320]}, lamp post untouched {fv[330]}')

e = A.Ed(tag + 'b', args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    check(not e.unsaved(), 'reopened')
finally:
    e.stop()

cdir = A.W + '/compile'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
open(f'{cdir}/before.vmf', 'wb').write(orig)
shutil.copyfile(vmf, f'{cdir}/after.vmf')
res = {}
for k in ('before', 'after'):
    bsp, log = bspray.compile_map(f'{cdir}/{k}.vmf', vis=False, rad=False)
    check(bsp is not None, f'{k}: compiled')
    res[k] = bspray.Bsp(bsp).static_fades() if bsp else []
fb = sum(1 for _, _, b in res['before'] if b > 0)
fa = [(m, b) for m, _, b in res['after'] if b > 0]
print(f'  static props with a fade distance: {fb} → {len(fa)} of {len(res["after"])}')
check(fb == 0 and len(fa) == len(cans) + 3, f'the BSP draws {len(fa)} of {len(res["after"])} props only up to their distance (was {fb})')
want = sorted([(CAN, 800.0, 1000.0)] * len(cans) + [(DRUM, round(int(dm) * 0.8), float(dm))] * 2 + [(COUCH, 2400.0, 3000.0), (LAMP, 0.0, 0.0)])
got = sorted((m, round(a), round(b)) for m, a, b in res['after'])
check([(m, round(a), round(b)) for m, a, b in want] == got, f'each compiled prop has its own distances: {got}')
check(not any(m == LAMP for m, _ in fa), 'the lamp post is drawn at any distance as before')
if not A.FAILS:
    shutil.rmtree(cdir, ignore_errors=True)
A.finish()
