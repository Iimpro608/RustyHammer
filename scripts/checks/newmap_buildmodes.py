"""Build modes of a map of one's own, through real input: «Собрать» offers «Черновик», «Область» and «Полная»;
«Положить в игру» and «Открыть в игре» are off until ticked and say «не проверено в игре». «Область» around the
camera with both ticked: the map is cut to a box sealed with sky, built, copied into the install folder (a sandbox
folder here, WF_INSTALL_DIR) and the game start stops at the dry run (WF_LAUNCH_DRY). «Полная» ticked into the game
only, then the «Открыть в игре» button of the finished build. Nothing reaches the real game folder.
Usage: newmap_buildmodes.py [scale]. Exits nonzero on any failure."""
import os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmbm{int(scale * 10)}'
GAME = W + '/game_maps'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
shutil.rmtree(GAME, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()
REAL = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/maps'


def real_maps():
    return {n: os.path.getmtime(f'{REAL}/{n}') for n in os.listdir(REAL)} if os.path.isdir(REAL) else {}


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def dialog(e):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while time.time() - t0 < 20:
        p = e.call(cmd='compile', op='status').get('plan')
        if e.rect('build:go') and p and 'area' in p:
            return p
        e.settle(3)
    raise RuntimeError('no build dialog')


def wait_job(e, timeout=900):
    t0 = time.time()
    while time.time() - t0 < timeout:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            e.settle(6)
            return e.call(cmd='compile', op='status')['job']
        time.sleep(1)
    raise RuntimeError('build did not finish')


before = real_maps()
e = Ed(tag, scale=scale, extra_env={'WF_INSTALL_DIR': GAME, 'WF_LAUNCH_DRY': '1'})
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Проба сборки'}, frames=4)
    e.click('newmap:size:small') if e.rect('newmap:size:small') else None
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    name = os.path.splitext(os.path.basename(e.app()['map']))[0]
    no_tour(e)
    # high over the flat ground (z 0): the box around the camera alone would not reach it
    e.call(cmd='camera', pos=[300, -200, 1400], ang=[20, 90])
    e.settle(6)

    plan = dialog(e)
    for m in ('draft', 'area', 'full'):
        check(e.rect(f'build:mode:{m}') is not None, f'mode «{m}» offered')
    st = e.call(cmd='compile', op='status')
    check(st['install'] is False and st['launch'] is False, f'into the game is off by default: {st["install"]}, {st["launch"]}')
    check((plan.get('install_to') or '').replace('\\', '/') == f'{GAME}/{name}.bsp', f'install folder from WF_INSTALL_DIR: {plan.get("install_to")}')
    e.click('build:launch', frames=4)
    check(e.call(cmd='compile', op='status')['launch'] is False, '«Открыть в игре» stays off while «Положить в игру» is off')
    print(e.shot('dialog'))

    e.click('build:mode:area')
    e.click('build:install', frames=4)
    e.click('build:launch', frames=4)
    st = e.call(cmd='compile', op='status')
    check(st['mode'] == 'area' and st['install'] and st['launch'], f'area, into the game, open: {st["mode"]} {st["install"]} {st["launch"]}')
    print(e.shot('dialog_area'))
    e.click('build:go', frames=8)
    job = wait_job(e)
    print(e.shot('area_done'))
    fin = job.get('finished') or {}
    print('area job:', {k: job.get(k) for k in ('exit', 'stages', 'done', 'error', 'area', 'launched')})
    check(job['exit'] == 0 and not job['error'], f'area build: exit {job["exit"]}, {job["error"]}')
    check('install' in job['stages'] and 'install' in job['done'], f'install stage: {job["stages"]}')
    inst = (fin.get('installed') or '').replace('\\', '/')
    check(inst == f'{GAME}/{name}.bsp' and os.path.isfile(inst), f'copied into the sandbox install folder: {inst}')
    out = fin.get('out') or ''
    check(os.path.isfile(out) and open(out, 'rb').read() == open(inst, 'rb').read(), 'the copy is the built map')
    check((job.get('launched') or '').startswith('не запускалось (проверка)'), f'game start stopped at the dry run: {job.get("launched")}')
    a = job.get('area') or {}
    sp = a.get('spawn') or [0, 0, 9999]
    check(abs(sp[0] - 300) < 1 and abs(sp[1] + 200) < 1 and 0 <= sp[2] <= 40, f'spawn on the ground under the camera: {sp}')
    check(a['box'][2] < 0, f'the box reaches down to the ground: {a["box"]}')
    check(0 < (a.get('brushes') or 0) < 64 + 6, f'only the squares in the box: {a.get("brushes")}')
    b = B.read(out)
    print('bsp:', {k: v for k, v in b.items() if k != 'classes'})
    check(b['classes'].count('info_player_start') == 1, 'one spawn')
    check(all(abs(x - y) < 1 for x, y in zip(b['spawn_origin'], sp)), f'the spawn in the BSP stands there: {b["spawn_origin"]}')
    check(b['sky_faces'] >= 6 and b['dispinfo'] > 0 and b['lighting_ldr'] > 0, f'sealed with sky, ground, light: {b["sky_faces"]} {b["dispinfo"]} {b["lighting_ldr"]}')
    vlog = open(os.path.dirname(out) + '/vbsp.log', encoding='latin1').read()
    check('leaked' not in vlog.lower(), 'area: no leak')
    e.key('Escape', frames=4)

    # «Полная» into the game only, then «Открыть в игре» on the finished build
    plan = dialog(e)
    st = e.call(cmd='compile', op='status')
    check(st['install'] is False and st['launch'] is False, 'into the game is off again for the next build')
    check(plan.get('install_exists') is True, 'the dialog knows a map lies there already')
    check(st.get('job_window') is False, 'the window of the last build closed when the dialog opened again')
    e.click('build:mode:full')
    e.click('build:install', frames=4)
    e.click('build:gentle', frames=4)
    check(e.call(cmd='compile', op='status')['gentle'] is True, '«Щадящий режим» ticked')
    print(e.shot('dialog_full'))
    e.click('build:go', frames=8)
    # the compilers of this build, seen while they run: idle priority (4) and a quarter of the cores
    want = str(max(2, (os.cpu_count() or 8) // 4))
    seen = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        r = subprocess.run(['powershell', '-NoProfile', '-Command',
                            "Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(vbsp|vvis|vrad)' } | ForEach-Object { \"$($_.Name)|$($_.Priority)|$($_.CommandLine)\" }"],
                           capture_output=True, text=True)
        for line in r.stdout.splitlines():
            name, prio, cmdline = (line.split('|', 2) + ['', ''])[:3]
            if (W + '/out').replace('/', '\\').lower() in cmdline.replace('/', '\\').lower():
                seen[name.split('.')[0].lower().rstrip('+')] = (prio, cmdline)
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(0.3)
    print('gentle compilers seen:', {k: (v[0], v[1][-120:]) for k, v in seen.items()}, flush=True)
    check(seen and all(p == '4' and f'-threads {want} ' in c for p, c in seen.values()),
          f'gentle: compilers at idle priority with -threads {want}: {[(k, v[0]) for k, v in seen.items()]}')
    job = wait_job(e)
    check(job['exit'] == 0 and not job['error'] and not job.get('launched'), f'full build, not opened: exit {job["exit"]} {job.get("launched")}')
    b = B.read(job['finished']['out'])
    check(b['dispinfo'] == 64, f'the whole ground: {b["dispinfo"]}')
    e.wait_rect('build:open_game')
    print(e.shot('full_done'))
    e.click('build:open_game', frames=10)
    job = e.call(cmd='compile', op='status')['job']
    check((job.get('launched') or '').startswith('не запускалось (проверка)'), f'«Открыть в игре» button: {job.get("launched")}')
    check(e.rect('build:open_game') is None, 'the button goes once used')
    print(e.shot('opened_game'))
finally:
    e.stop()
check(real_maps() == before, 'the real game maps folder is untouched')
finish()
