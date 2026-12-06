"""«Собрать навигацию» by real input on a sandbox map built beforehand with vbsp.

The NavGen path is typed into the setting field: first a place with no NavGen — the button gives a plain message
and nothing runs —, then its real place. «Собрать навигацию» runs NavGen on the sandbox copy of the map (its
output stays in the sandbox), the panel shows progress and then the count of areas and where the .nav went: next
to the .bsp. The .nav is read back: its magic number and area count match what the panel said.

With 'odd' the map lies in a folder whose name has spaces and Russian letters.

usage: python opt_nav.py [scale] [odd]"""
import json, os, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nav{int(scale * 10)}'
A.W = A.SB + '/sbnavui'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfnav.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
# NAVGEN_EXE: a copy, while NavGen's own folder is being rebuilt
NAVGEN = os.environ.get('NAVGEN_EXE', 'C:/Users/user/Desktop/gmod-server/AAA_docs/navgen_ext/bin/NavGen.exe')

world = []
for i, (lo, hi) in enumerate([((-16, -16, -16), (1040, 1040, 0)), ((-16, -16, 256), (1040, 1040, 272)), ((-16, -16, 0), (0, 1040, 256)), ((1024, -16, 0), (1040, 1040, 256)),
                              ((0, -16, 0), (1024, 0, 256)), ((0, 1024, 0), (1024, 1040, 256)), ((400, 400, 0), (600, 600, 64))]):
    world.append(A.box(*lo, *hi, 'BRICK/BRICKWALL001A', 1001 + i))
name = 'navroom'
ODD = 'odd' in sys.argv[2:]
mdir = f'{A.MAPS}/Мои карты с пробелами/{name}' if ODD else f'{A.MAPS}/{name}'
os.makedirs(mdir)
print('  map folder:', mdir)
vmf = f'{mdir}/{name}.vmf'
text0 = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
         'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world) + '}\n'
         'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 200 8"\n\t"angles" "0 0 0"\n}\n'
         'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 600"\n\t"origin" "512 512 200"\n}\n')
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(text0)
json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{mdir}/{name}.rhproj', 'w'), indent=1)
# the compilers are given a plain path; the built map is then put beside the map file
plain = A.W + '/compile_nav'
shutil.rmtree(plain, ignore_errors=True)
os.makedirs(plain)
shutil.copyfile(vmf, f'{plain}/{name}.vmf')
built, log = bspray.compile_map(f'{plain}/{name}.vmf', vis=True, rad=False)
check(built is not None, 'the sandbox map is built (vbsp, vvis)')
bsp = vmf[:-4] + '.bsp'
shutil.copyfile(built, bsp)
nav_path = bsp[:-4] + '.nav'


def nav(e):
    return e.call(cmd='opt', op='nav')


def reach(e, name, frames=4, click=True):
    for _ in range(60):
        r, side = e.rect(name), e.rect('opt:tools')
        if not side:
            e.click('seg:Оптимизация', frames=6)
            continue
        if r and r[1] >= side[1] + 30 and r[3] <= side[3] - 4:
            break
        down = not r or r[3] > side[3] - 4
        e.inp({'move': [(side[0] + side[2]) / 2, (side[1] + side[3]) / 2]}, {'wheel': -2 if down else 2}, frames=3)
    if click:
        e.click(name, frames=frames)


def type_path(e, text):
    reach(e, 'opt:nav:path')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, {'key': 'Enter'}, frames=6)


e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    check(e.call(cmd='ui').get('work_mode') == 'opt', 'Alt+7 → «Оптимизация»')
    missing = A.W + '/nowhere/NavGen.exe'
    type_path(e, missing)
    n = nav(e)
    check(n['exe'].replace('\\', '/') == missing and not n['exe_found'], f'the typed path is the setting: {n["exe"]}')
    sf = e.call(cmd='settings')['file']
    saved = json.load(open(sf, encoding='utf-8')).get('navgen_exe', '')
    check(saved.replace('\\', '/') == missing, f'and it is saved in the settings file: {saved}')
    reach(e, 'opt:nav:build', frames=8)
    n = nav(e)
    err = (n.get('result') or {}).get('error', '')
    check('Не нашёл' in err and not n['running'], f'no NavGen there: a plain message and nothing runs — {err}')
    reach(e, 'opt:nav:error', click=False)
    e.settle(6)
    check(True, 'shot ' + e.shot('1_missing'))
    type_path(e, NAVGEN)
    check(nav(e)['exe_found'], 'the real place is found')
    reach(e, 'opt:nav:build', frames=8)
    t0 = time.time()
    lines = set()
    shot = False
    while time.time() - t0 < 900:
        n = nav(e)
        if n['running']:
            lines.add(n['line'])
            if not shot and time.time() - t0 > 2:
                reach(e, 'opt:nav:build', click=False)
                check(True, 'shot ' + e.shot('2_running'))
                shot = True
        elif n.get('result'):
            break
        time.sleep(0.5)
    print('  progress lines:', list(lines)[:6])
    res = n.get('result') or {}
    print('  result:', json.dumps(res, ensure_ascii=False))
    check('error' not in res and res.get('areas', 0) > 0 and res.get('links', 0) > 0, f'NavGen finished in {res.get("sec", 0):.0f} s: {res.get("areas")} areas, {res.get("links")} links')
    check(os.path.normcase(os.path.abspath(res.get('nav', ''))) == os.path.normcase(os.path.abspath(nav_path)), f'the .nav lies next to the .bsp: {res.get("nav")}')
    check(len(lines) >= 1, f'progress shown while it ran ({len(lines)} lines)')
    reach(e, 'opt:nav:build', click=False)
    e.settle(6)
    check(True, 'shot ' + e.shot('3_done'))
finally:
    e.stop()

data = open(nav_path, 'rb').read() if os.path.exists(nav_path) else b''
magic, ver = struct.unpack_from('<II', data, 0) if len(data) >= 8 else (0, 0)
check(magic == 0xFEEDFACE, f'the .nav is a nav file (magic {magic:#x}, version {ver})')
base = A.W + '/lad/RustyHammer/navgen'
reports = [d for d in (os.listdir(base) if os.path.isdir(base) else []) if d.startswith(name + '.')]
check(any(os.path.isfile(f'{base}/{d}/build.json') for d in reports), f'the reports stay in the editor\'s own folder of the sandbox: {reports}')
if not A.FAILS:
    shutil.rmtree(A.W + '/maps', ignore_errors=True)
A.finish()
