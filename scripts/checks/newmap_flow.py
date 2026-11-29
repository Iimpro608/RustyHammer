"""A new map all the way through real input: «Новая карта» on the start screen, a «Рельеф» dab, a light put on the
ground, Ctrl+S, close, reopen from the recent list, «Собрать» → «Черновик» built in the sandbox (vbsp with no
leak, vvis, vrad), then the BSP read back: ground displacements, sky faces, spawn and sun, lighting.
Usage: newmap_flow.py [scale]. Exits nonzero on any failure."""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmf{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def view_centre(e):
    r = e.rects()
    return max(v[2] for v in r.values()) / 2, max(v[3] for v in r.values()) / 2


def no_tour(e):
    # the tour comes up a moment after the first map opens; Esc closes it like «Пропустить»
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


e = Ed(tag, scale=scale)
path = None
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Поляна у реки'}, frames=4)
    e.click('newmap:ground:grass')
    e.click('newmap:time:day')
    print(e.shot('card'))
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    a = e.app()
    path = a['map']
    check(a['mode'] == 'plain' and path.replace('\\', '/').endswith('polyana_u_reki/polyana_u_reki.vmf'), f'created and opened: {path}')
    no_tour(e)
    print(e.shot('opened'))

    # a «Рельеф» dab in front of the camera
    cx, cy = view_centre(e)
    e.call(cmd='camera', pos=[-900, 0, 700], ang=[38, 0])
    e.settle(10)
    undo0 = e.call(cmd='status')['undo']
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui().get('tool') == 'Terrain', f'sculpt tool: {e.ui().get("tool")}')
    # the brush finds the ground under a pointer that has moved over it
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    check((e.ui().get('terrain_tool') or {}).get('at') is not None, 'brush on the ground under the cursor')
    e.call(cmd='input', steps=[{'move': [cx - 40, cy]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + 40, cy], 'frames': 30}}, {'wait': 4}, {'release': 'left'}])
    e.settle(10)
    check(e.call(cmd='status')['undo'] == undo0 + 1, 'the dab is one undo step')
    e.key('Escape', frames=4)

    # a light put on the ground: L, click
    n_lights0 = len(e.call(cmd='list', expr='class=light', limit=100)['entities'])
    e.inp({'move': [cx + 120, cy + 80]}, {'key': 'l'}, frames=6)
    e.inp({'click': 'left'}, frames=8)
    lights = e.call(cmd='list', expr='class=light', limit=100)['entities']
    check(len(lights) == n_lights0 + 1, f'a light placed: {len(lights)}')
    e.key('Escape', frames=4)
    print(e.shot('edited'))

    s = save(e)
    t = open(path, encoding='utf-8').read()

    check('"classname" "light"' in t, 'the light is in the saved file')
    rows = [r for m in re.finditer(r'distances\s*\{([^}]*)\}', t) for r in re.findall(r'"row\d+" "([^"]+)"', m.group(1))]
    check(any(abs(float(x)) > 0.5 for r in rows for x in r.split()), 'the dab is in the saved file')

    # close, then reopen from the recent list
    e.click('menu:Файл', frames=6)
    e.click('file:file.close', frames=10)
    t0 = time.time()
    while not e.app().get('start_screen') and time.time() - t0 < 30:
        e.settle(3)
    check(e.app().get('start_screen'), 'back on the start screen')
    e.settle(10)
    print(e.shot('start_after'))
    e.click('recent:0', frames=6)
    e.wait_loaded()
    check(e.app()['map'] == path, 'reopened from the recent list')
    no_tour(e)

    # «Собрать» → Черновик, through the tool strip
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    check(e.rect('build:mode:area') is None, 'no «Область» for a plain map')
    check(e.rect('build:install') is None, 'no «Положить в игру» for a plain map')
    e.click('build:mode:draft')
    print(e.shot('build_dialog'))
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    print(e.shot('build_done'))
    print('job:', {k: job.get(k) for k in ('exit', 'done', 'error', 'finished')})
    check(job and job['exit'] == 0 and not job['error'], f'draft build finished: exit {job and job["exit"]}, error {job and job["error"]}')
    out = (job.get('finished') or {}).get('out') or ''
    check(out.replace('\\', '/').startswith(W + '/out/'), f'built inside the sandbox: {out}')
    vlog = open(W + '/out/polyana_u_reki/vbsp.log', encoding='latin1').read() if os.path.exists(W + '/out/polyana_u_reki/vbsp.log') else ''
    check(vlog and 'leaked' not in vlog.lower(), 'vbsp: no leak')
    check(os.path.exists(W + '/out/polyana_u_reki/vvis.log') and os.path.exists(W + '/out/polyana_u_reki/vrad.log'), 'vvis and vrad ran')
    if os.path.exists(out):
        b = B.read(out)
        print('bsp:', {k: v for k, v in b.items() if k != 'classes'})
        check(b['dispinfo'] == 64 and b['disp_faces'] == 64, f'64 ground displacements: {b["dispinfo"]} / {b["disp_faces"]}')
        check(b['sky_faces'] >= 5, f'sky faces: {b["sky_faces"]}')
        check(b['skyname'] == 'sky_day01_01', f'skyname: {b["skyname"]}')
        for c in ('info_player_start', 'light_environment', 'env_fog_controller', 'shadow_control'):
            check(c in b['classes'], f'{c} in the BSP')
        check(b['lighting_ldr'] > 0, f'lightmaps: {b["lighting_ldr"]} bytes')
        check(b['worldlights'] >= 2, f'world lights (sun + the placed light): {b["worldlights"]}')
        sp = b['spawn_origin']
        # the dab is under the spawn and the spawn rides up with the ground
        check(sp and 8 <= sp[2] < 200 and abs(sp[0]) < 1 and abs(sp[1]) < 1, f'spawn on the ground: {sp}')
finally:
    e.stop()
finish()
