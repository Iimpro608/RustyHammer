"""A beginner's walk through «Что тяжёлое», «Сделать LOD», «Облегчить рельеф» and the build window, by real input, with a
shot after every step for a person to look at. Asserts only that each step could be done; the judgement is in the shots.

usage: python opt_walk.py new|<map.vmf> [scale]"""
import os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

which = sys.argv[1] if len(sys.argv) > 1 else 'new'
scale = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
name = 'new' if which == 'new' else os.path.splitext(os.path.basename(which))[0].lower()
tag = f'wk{int(scale * 10)}{name[:6]}'
A.W = A.SB + '/sbwalk'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wfwalk.exe'
for d in ('maps', 'out', 'lad', 'autosave'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
step = [0]


def shot(e, what):
    step[0] += 1
    p = e.shot(f'{step[0]:02d}_{what}')
    marks = sorted(n for n in e.call(cmd='ui')['rects'] if n.startswith(('opt:', 'build:')))
    print(f'  [{step[0]:02d}] {what}: {p}\n       marks: {" ".join(marks)[:600]}')


def heavy(e):
    e.click('tool:Ещё', frames=6)
    for _ in range(8):
        r = e.wait_rect('more:view.heavy')
        if r[3] < (1400 if SIZE else 850):
            break
        a = e.wait_rect('more:tool.light')
        e.inp({'move': [(a[0] + a[2]) / 2, (a[1] + a[3]) / 2]}, {'wheel': -4}, frames=6)
    e.click('more:view.heavy', frames=8)
    e.settle(8)
    time.sleep(1)


def close_heavy(e):
    w = e.rect('opt:win')
    if w:
        e.click_at(w[2] - 22 * scale, w[1] + 22 * scale, frames=6)
        if e.rect('opt:win'):
            e.inp({'move': [w[0] + 40, w[1] + 40]}, {'key': 'Escape'}, frames=6)


def wait_models(e, timeout=120):
    t0 = time.time()
    while time.time() - t0 < timeout:
        m = e.call(cmd='opt', op='models', top=20)
        if m.get('ready'):
            return m
        time.sleep(0.5)
    return {}


if which == 'new':
    args = ['--start']
else:
    os.makedirs(f'{A.MAPS}/{name}', exist_ok=True)
    vmf = f'{A.MAPS}/{name}/{name}.vmf'
    shutil.copyfile(which, vmf)
    args = [vmf]

e = A.Ed(tag, args=args, scale=scale, size=SIZE)
try:
    if which == 'new':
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
    else:
        e.wait_loaded(timeout=900)
    e.settle(10)
    time.sleep(2)

    heavy(e)
    check(e.rect('opt:win') is not None, '«Что тяжёлое» opens')
    shot(e, 'heavy_nobuild')
    e.click('opt:part:models', frames=8)
    wait_models(e)
    e.settle(6)
    shot(e, 'models_nobuild')
    close_heavy(e)

    e.key('F9', frames=8)
    shot(e, 'build_dialog')
    if e.rect('build:cost'):
        e.click('build:cost', frames=10)
        time.sleep(0.6)
        shot(e, 'build_cost')
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    t0, mid = time.time(), False
    j = {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if not mid and j.get('current') == 'vrad':
            shot(e, 'build_light')
            mid = True
        if j and not j.get('running', True):
            break
        time.sleep(0.4)
    e.settle(6)
    shot(e, 'build_done')
    print('  build:', j.get('exit'), j.get('done'), j.get('error'))
    # a beginner closes a finished build with its own button
    for n in [n for n in e.call(cmd='ui')['rects'] if n == 'build:close']:
        e.click(n, frames=6)
    if not e.rect('build:close'):
        e.key('Escape', frames=6)

    heavy(e)
    if e.rect('opt:part:brushes'):
        e.click('opt:part:brushes', frames=8)
    if e.rect('opt:refresh'):
        e.click('opt:refresh', frames=8)
    for _ in range(120):
        w = e.call(cmd='opt', op='wait', top=5)
        if w.get('rows') or w.get('error'):
            break
        time.sleep(0.5)
    e.settle(6)
    shot(e, 'heavy_built')
    if e.rect('opt:fix:0'):
        e.click('opt:fix:0', frames=8)
        shot(e, 'fix_panel')
    e.click('opt:part:models', frames=8)
    m = wait_models(e)
    e.settle(6)
    shot(e, 'models_built')
    can = m.get('lod_can') or []
    print('  lod_can:', can[:5])
    if can:
        k = next((i for i, r in enumerate(m.get('rows') or []) if r.get('model') == can[0]), None)
        if k is not None and e.rect(f'opt:model:{k}:lod'):
            e.click(f'opt:model:{k}:lod', frames=8)
            shot(e, 'lod_panel')
            if e.rect('opt:lod:make'):
                e.click('opt:lod:make', frames=8)
                t0 = time.time()
                while time.time() - t0 < 600:
                    l = e.call(cmd='opt', op='models', top=20).get('lod') or {}
                    if l.get('made') is not None:
                        break
                    time.sleep(1)
                e.settle(8)
                shot(e, 'lod_made')
    close_heavy(e)
    shot(e, 'end')
finally:
    e.stop()
A.finish()
