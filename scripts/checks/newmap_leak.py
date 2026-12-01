"""Leak trail through real input. A new map; its east sky wall lifted 256 units opens a slit to the void along the
ground. «Собрать» → «Черновик»: the build window says «дыра наружу» and offers «Показать, где»; the click draws
the trail and stands the view at the slit (asserted: the hole point lies in the slit, the camera within 300 units of
it, the trail's pink on screen). The window closed, the trail stays with its card; «К дыре» in it brings the view back, «Скрыть»
hides it. Ctrl+Z closes the slit, Ctrl+S, the next build has no leak and no trail; close → reopen.
Usage: newmap_leak.py [scale]. Exits nonzero on any failure."""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
from PIL import Image

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nml{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()
LIFT = 256


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def build(e, shot):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(0.5)
    e.settle(6)
    print(e.shot(shot))
    return job


def pink(path):
    """Pixels of the trail's colour (strong red and blue, little green) in the shot."""
    im = Image.open(path).convert('RGB')
    n = 0
    for r, g, b in im.get_flattened_data():
        if r > 200 and g < 70 and 70 < b < 200:
            n += 1
    return n


def yellow(path):
    """The hole marker's yellow in the middle third of the window, where the view looks."""
    im = Image.open(path).convert('RGB')
    w, h = im.size
    box = (w // 3, h // 3, w - w // 3, h - h // 3)
    return sum(1 for r, g, b in im.crop(box).get_flattened_data() if r > 200 and g > 190 and b < 90)


def dist(a, b):
    return math.sqrt(sum((a[k] - b[k]) ** 2 for k in range(3)))


e = Ed(tag, scale=scale)
try:
    e.settle(10)
    e.call(cmd='new_map', name='дыра', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    path = e.app()['map']
    no_tour(e)
    bx = e.call(cmd='bounds')['box']
    lo, hi, wall = bx['lo'], bx['hi'], bx['wall']
    print('box', lo, hi, wall)
    # the east sky wall, lifted: a slit along the ground on the east side
    east = None
    for m in re.finditer(r'\tsolid\n\t\{\n\t\t"id" "(\d+)"(.*?)\n\t\}', open(path, encoding='utf-8').read().replace('\r\n', '\n'), re.S):
        xs = [float(v) for v in re.findall(r'\(([-\d.]+) [-\d.]+ [-\d.]+\)', m.group(2))]
        if 'TOOLSSKYBOX' in m.group(2) and xs and min(xs) >= hi[0] - 0.5:
            east = int(m.group(1))
    check(east is not None, f'the east sky wall: {east}')
    e.call(cmd='brush', op='select', brush=east)
    e.call(cmd='brush', op='move', delta=[0, 0, LIFT])
    e.call(cmd='brush', op='clear')
    save(e)

    job = build(e, 'leak_built')
    err = (job or {}).get('error') or {}
    print('error', {k: err.get(k) for k in ('ru', 'hole', 'trail', 'thing', 'thing_class', 'portal')})
    check(job and job['exit'] != 0, f'the build stops on the leak: exit {job and job["exit"]}')
    check('дыра наружу' in (err.get('ru') or ''), 'the window says «дыра наружу»')
    check((err.get('trail') or 0) >= 2, f'a trail of {err.get("trail")} points')
    lk = e.call(cmd='leak')
    check(lk['trail'] and not lk['shown'], f'trail kept, not drawn until asked: {lk.get("trail")}, {lk.get("shown")}')
    hole = lk.get('hole') or [0, 0, 0]
    # the slit: east of the playable box, in the wall's thickness, between the ground floor and the lifted wall
    in_slit = hi[0] - 2 <= hole[0] <= hi[0] + wall + 2 and hole[2] <= lo[2] + LIFT + 2
    check(in_slit, f'the hole point lies in the slit: {hole} (east wall x {hi[0]}..{hi[0] + wall}, z below {lo[2] + LIFT})')

    e.click('job:leak_show', frames=10)
    cam = e.call(cmd='camera')
    d = dist(cam['pos'], hole)
    check(d < 300, f'the view stands {d:.0f} units from the hole: {cam["pos"]}')
    lk = e.call(cmd='leak')
    check(lk['shown'], 'the trail is drawn')
    check(e.rect('job:close') is None, 'the build window steps aside so the hole is seen')
    check(e.rect('leak:note') is not None, 'the trail card over the view')
    shot = e.shot('leak_shown')
    n_shown = pink(shot)
    check(n_shown > 300, f'the trail on screen: {n_shown} pink pixels')
    n_hole = yellow(shot)
    check(not any(k.startswith('starter:') for k in e.rects()), 'the starter tiles step aside while the trail is shown')
    check(n_hole > 200, f'the hole marker in the middle of the view: {n_hole} yellow pixels')
    e.click('leak:job', frames=8)
    check(e.rect('job:close') is not None, '«Окно сборки» on the card brings the build result back')
    e.click('job:close', frames=8)
    check(e.call(cmd='leak')['shown'] and e.rect('leak:note') is not None, 'the trail and its card stay with the build window closed')
    e.call(cmd='camera', pos=[-1500, 1500, 900], ang=[30, -45])
    e.click('leak:go', frames=8)
    d2 = dist(e.call(cmd='camera')['pos'], hole)
    check(d2 < 300, f'«К дыре» in the card brings the view back: {d2:.0f} units')
    e.click('leak:hide', frames=8)
    check(not e.call(cmd='leak')['shown'] and e.rect('leak:note') is None, '«Скрыть» hides the trail and its card')
    check(pink(e.shot('leak_hidden')) < n_shown / 10, 'no trail on screen after «Скрыть»')

    # close the slit: undo the lift with the keys, then save and build again
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    save(e)
    job = build(e, 'sealed_built')
    check(job and job['exit'] == 0 and not job['error'], f'sealed: the build goes through: exit {job and job["exit"]}, {job and job["error"]}')
    lk = e.call(cmd='leak')
    check(not lk['trail'], 'no trail after the sealed build')
    vlog = open(W + '/out/dyra/vbsp.log', encoding='latin1').read() if os.path.exists(W + '/out/dyra/vbsp.log') else ''
    check(vlog and 'leaked' not in vlog.lower(), 'vbsp: no leak')
    e.click('job:close', frames=6)
    check(pink(e.shot('sealed_view')) < 50, 'no trail on screen')

    e.click('menu:Файл', frames=6)
    e.click('file:file.close', frames=10)
    t0 = time.time()
    while not e.app().get('start_screen') and time.time() - t0 < 30:
        e.settle(3)
    e.click('recent:0', frames=6)
    e.wait_loaded()
    check(e.app()['map'] == path, 'reopened')
    check(not e.call(cmd='leak')['trail'], 'no trail on the reopened map')
finally:
    e.stop()
finish()
