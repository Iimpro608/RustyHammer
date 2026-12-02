"""«Порталы в дверях» by real input on a sandbox map of three rooms, then proved on the compiled map.

Room A (the spawn) opens into room B through a doorway with a sliding door (func_door, no name) and into room C
through one with a hinged door (prop_door_rotating, named, standing open). A third door stands in the middle of
room A, in no doorway. In «Оптимизация»: «Найти двери без портала» offers the two doorways and refuses the
third door with a reason, ‹ › step, «Поставить порталы» is one undo step (Ctrl+Z / Ctrl+Y), Ctrl+S, reopen.
The saved map: two func_areaportal of tools/toolsareaportal aimed at their doors by name, StartOpen as the door,
the nameless door named. Compiled with vbsp: no leak, no areaportal warning, and the map split into 3 areas
where it had 1. A copy with one portal pulled off its jamb shows up in «Проблемы».

usage: python opt_portal.py [scale]"""
import json, os, re, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'por{int(scale * 10)}'
A.W = A.SB + '/sbportal'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfportal.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None

BRICK, WOOD = 'BRICK/BRICKWALL001A', 'WOOD/WOODWALL009A'
DOORM = 'models/props_c17/door01_left.mdl'
hull = struct.unpack_from('<6f', A.hl2_file(DOORM), 104)
nid = [1000]
world = []


def w(lo, hi, mat=BRICK):
    nid[0] += 1
    world.append(A.box(*lo, *hi, mat, nid[0]))


L, Y, H, t = 1536, 1024, 256, 16
w((-t, -t, -t), (L + t, Y + t, 0))
w((-t, -t, H), (L + t, Y + t, H + t))
w((-t, -t, 0), (0, Y + t, H))
w((L, -t, 0), (L + t, Y + t, H))
w((0, -t, 0), (L, 0, H))
w((0, Y, 0), (L, Y + t, H))
# A | B: wall x 512..528, doorway y 400..464, 112 high
w((512, 0, 0), (528, 400, H))
w((512, 464, 0), (528, Y, H))
w((512, 400, 112), (528, 464, H))
# B | C: wall x 1024..1040, doorway y 600..656, 112 high
w((1024, 0, 0), (1040, 600, H))
w((1024, 656, 0), (1040, Y, H))
w((1024, 600, 112), (1040, 656, H))

# the hinged door turned 90°: it runs along +y from the hinge, centred on the origin in height
hinge_y = 602
door_z = 0.5 - hull[2]
ents = (
    'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 300 8"\n\t"angles" "0 0 0"\n}\n'
    'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 500"\n\t"origin" "256 512 200"\n}\n'
    'entity\n{\n\t"id" "102"\n\t"classname" "light"\n\t"_light" "255 240 220 500"\n\t"origin" "768 512 200"\n}\n'
    'entity\n{\n\t"id" "103"\n\t"classname" "light"\n\t"_light" "255 240 220 500"\n\t"origin" "1280 512 200"\n}\n'
    'entity\n{\n\t"id" "200"\n\t"classname" "func_door"\n\t"movedir" "0 90 0"\n\t"speed" "100"\n\t"spawnflags" "256"\n'
    + A.box(518, 402, 0, 522, 462, 110, WOOD, 2001) + '}\n'
    f'entity\n{{\n\t"id" "201"\n\t"classname" "prop_door_rotating"\n\t"targetname" "dver_v_sklad"\n\t"rh_name" "Дверь в склад"\n\t"model" "{DOORM}"\n'
    f'\t"origin" "1032 {hinge_y:g} {door_z:g}"\n\t"angles" "0 90 0"\n\t"spawnpos" "1"\n\t"distance" "90"\n\t"speed" "100"\n\t"hardware" "1"\n}}\n'
    'entity\n{\n\t"id" "202"\n\t"classname" "func_door"\n\t"movedir" "0 90 0"\n\t"speed" "100"\n\t"spawnflags" "256"\n'
    + A.box(200, 100, 0, 204, 160, 110, WOOD, 2021) + '}\n'
)
name = 'portal'
mdir = f'{A.MAPS}/{name}'
os.makedirs(mdir)
vmf = f'{mdir}/{name}.vmf'
text0 = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
         'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world) + '}\n' + ents)
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(text0)
json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{mdir}/{name}.rhproj', 'w'), indent=1)
orig = open(vmf, 'rb').read()


def por(e):
    return e.call(cmd='opt', op='portal')


def reach(e, name, frames=4, click=True):
    """Scrolls the right panel with the wheel until the control is wholly on screen, then clicks it."""
    for _ in range(60):
        r, side = e.rect(name), e.rect('opt:tools')
        if r and side and r[1] >= side[1] + 30 and r[3] <= side[3] - 4:
            break
        down = not r or r[3] > side[3] - 4
        e.inp({'move': [(side[0] + side[2]) / 2, (side[1] + side[3]) / 2]}, {'wheel': -2 if down else 2}, frames=3)
    if click:
        e.click(name, frames=frames)


def wait_portals(e):
    """The portal report once the map's blocks are built."""
    for _ in range(100):
        pp = e.call(cmd='opt', op='portal_problems')
        if pp['portals'] and pp['ready']:
            return pp
        time.sleep(0.2)
    return pp


def entities(path):
    """[(keys dict, solid planes text)] of every entity block in a VMF."""
    out = []
    txt = open(path, encoding='utf-8').read()
    for m in re.finditer(r'(?m)^entity\r?\n\{', txt):
        i, depth = m.end() - 1, 0
        j = i
        while True:
            if txt[j] == '{':
                depth += 1
            elif txt[j] == '}':
                depth -= 1
                if depth == 0:
                    break
            j += 1
        block = txt[i:j]
        top = re.split(r'\n\t(?:solid|connections|editor)\r?\n', block)[0]
        kv = dict(re.findall(r'\n\t"([^"]+)" "([^"]*)"', top))
        out.append((kv, block))
    return out


e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    check(e.call(cmd='ui').get('work_mode') == 'opt', 'Alt+7 → «Оптимизация»')
    e.call(cmd='camera', pos=[300, 700, 300], ang=[35, -30])
    for _ in range(100):
        if e.call(cmd='opt', op='portal_scan')['found'] and all(f['why'] != 'модель двери ещё не загружена' for f in por(e)['found']):
            break
        time.sleep(0.2)
    reach(e, 'opt:portal:scan', frames=6)
    p = por(e)
    by = {f['door']: f for f in p['found']}
    print('  found:', json.dumps(p['found'], ensure_ascii=False)[:900])
    check(set(by) == {200, 201, 202}, f'three doors without a portal: {sorted(by)}')
    ok = {d for d, f in by.items() if f['portal']}
    check(ok == {200, 201}, f'portals offered for the two doors in doorways: {sorted(ok)}')
    check(bool(by.get(202, {}).get('why')), f'the door in the open is refused with a reason: {by.get(202, {}).get("why")}')
    if 200 in ok:
        lo, hi = by[200]['portal']['lo'], by[200]['portal']['hi']
        check(lo[1] == 400 and hi[1] == 464 and lo[2] == 0 and hi[2] == 112 and 512 <= lo[0] < hi[0] <= 528, f'sliding door: the portal fills its doorway {lo} {hi}')
    if 201 in ok:
        lo, hi = by[201]['portal']['lo'], by[201]['portal']['hi']
        check(lo[1] == 600 and hi[1] == 656 and lo[2] == 0 and hi[2] == 112 and 1024 <= lo[0] < hi[0] <= 1040, f'hinged door: the portal fills its doorway {lo} {hi}')
    reach(e, 'opt:portal:apply', click=False)
    e.settle(8)
    check(True, 'shot ' + e.shot('1_found'))
    cam0 = e.call(cmd='status').get('camera')
    reach(e, 'opt:portal:next')
    check(por(e)['cur'] == 1 and e.call(cmd='status').get('camera') != cam0, '› steps and the camera goes to the door')
    e.settle(8)
    check(True, 'shot ' + e.shot('2_step'))
    undo0 = e.call(cmd='status').get('undo') or 0
    reach(e, 'opt:portal:apply', frames=8)
    check((e.call(cmd='status').get('undo') or 0) == undo0 + 1, 'one undo step')
    pp = e.call(cmd='opt', op='portal_problems')
    check(pp['portals'] == 2 and pp['bad'] == [], f'the new portals close their doorways: {pp}')
    p = e.call(cmd='opt', op='portal_scan')
    check(p['count'] == 1 and p['covered'] == 2, f'searched again: only the door in the open is left ({p["count"]}), two have portals')
    e.settle(8)
    check(True, 'shot ' + e.shot('3_applied'))
    e.ctrl('z')
    check(e.call(cmd='opt', op='portal_scan')['covered'] == 0, 'Ctrl+Z: no portals again')
    e.ctrl('y')
    check(e.call(cmd='opt', op='portal_scan')['covered'] == 2, 'Ctrl+Y: both portals back')
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(not e.unsaved(), 'Ctrl+S saved')
finally:
    e.stop()

es = entities(vmf)
names = {kv.get('id'): kv.get('targetname') for kv, _ in es}
portals = [(kv, b) for kv, b in es if kv.get('classname') == 'func_areaportal']
check(len(portals) == 2, f'two func_areaportal in the saved map ({len(portals)})')
check(all('TOOLS/TOOLSAREAPORTAL' in b.upper() and b.upper().count('"MATERIAL"') == b.upper().count('TOOLS/TOOLSAREAPORTAL') for _, b in portals), 'every side of a portal is tools/toolsareaportal')
tg = {kv.get('target'): kv.get('StartOpen') for kv, _ in portals}
n200 = names.get('200')
check(bool(n200) and tg.get(n200) == '0', f'the nameless sliding door got a name «{n200}», its portal aims at it and starts shut')
check(tg.get('dver_v_sklad') == '1', 'the hinged door standing open: its portal aims at it and starts open')

e = A.Ed(tag + 'b', args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    check(not e.unsaved(), 'reopened')
    pp = wait_portals(e)
    check(pp['portals'] == 2 and pp['bad'] == [], f'reopened: the portals still close their doorways: {pp}')
    pr = e.call(cmd='problems')
    check(not [x for x in pr.get('items', []) if x.get('kind') == 'portal'], '«Проблемы» has nothing about portals')
finally:
    e.stop()

# one portal pulled 8 units off the left jamb of the sliding door's doorway
broken = f'{mdir}/broken.vmf'
txt = open(vmf, encoding='utf-8').read()
kv, b = next((kv, b) for kv, b in portals if kv.get('target') == n200)
b2 = re.sub(r'\((\S+) 400 (\S+)\)', r'(\1 408 \2)', b)
check(b2 != b, 'broken copy made')
open(broken, 'w', encoding='utf-8', newline='').write(txt.replace(b, b2))
shutil.copyfile(f'{mdir}/{name}.rhproj', f'{mdir}/broken.rhproj')
e = A.Ed(tag + 'c', args=[broken], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    bad = wait_portals(e)['bad']
    check(len(bad) == 1 and 'стенам' in bad[0]['why'], f'the pulled portal is found: {bad}')
    pr = e.call(cmd='problems')
    items = [x for x in pr.get('items', []) if x.get('kind') == 'portal']
    check(len(items) == 1, f'«Проблемы» lists it: {items}')
finally:
    e.stop()

cdir = A.W + '/compile'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
open(f'{cdir}/before.vmf', 'wb').write(orig)
shutil.copyfile(vmf, f'{cdir}/after.vmf')
areas = {}
for k in ('before', 'after'):
    bsp, log = bspray.compile_map(f'{cdir}/{k}.vmf', vis=False, rad=False)
    low = log.lower()
    check(bsp is not None and 'leaked' not in low, f'{k}: compiled without a leak')
    warn = [l for l in log.splitlines() if 'areaportal' in l.lower() or 'area portal' in l.lower()]
    check(not warn, f'{k}: no areaportal warning {warn[:3]}')
    areas[k] = bspray.Bsp(bsp).areas_n() if bsp else None
print(f'  areas {areas}')
# area 0 is the engine's own; a map in one piece has 2
check(areas['before'] == 2 and areas['after'] == 4, f'the map was one area and is three: {areas["before"]} → {areas["after"]} (with the engine\'s area 0)')
if not A.FAILS:
    shutil.rmtree(cdir, ignore_errors=True)
A.finish()
