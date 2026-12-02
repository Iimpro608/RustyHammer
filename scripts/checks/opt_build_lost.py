"""«Сборка готова» says which models the compiler could not load, and «Что тяжёлое» opened from it does not cover it.

A sandbox room with one static prop of a model that is nowhere, by input: F9 «Черновик» → «Собрать». The finished
build window names that model (job:lost) and the job state lists exactly it; its button opens «Что тяжёлое» on
«Модели», which names the same model; the two windows do not overlap and the build window's buttons stay
clickable («Закрыть» closes it). A room without such a prop: no line.

usage: python opt_build_lost.py"""
import os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

A.W = A.SB + '/sblost'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wflost.exe'
GONE = 'models/rh_check/nowhere_tree.mdl'
for d in ('maps', 'out', 'lad', 'autosave'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
A.install_copy(A.BUILT)

PROP = ('entity\n{\n\t"id" "300"\n\t"classname" "prop_static"\n\t"model" "' + GONE +
        '"\n\t"solid" "6"\n\t"angles" "0 0 0"\n\t"origin" "128 128 8"\n}\n')


def build(e):
    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    if e.call(cmd='compile', op='status').get('install'):
        e.click('build:install', frames=4)
    e.click('build:go', frames=8)
    t0, j = time.time(), {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(0.3)
    e.settle(8)
    return j


def apart(a, b):
    return a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] or b[3] <= a[1]


vmf = A.make_map('lostroom', extra=PROP)
e = A.Ed('lost', args=[vmf])
try:
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    j = build(e)
    check(j.get('exit') == 0, f'the room builds: exit {j.get("exit")} {j.get("error") or ""}')
    check(j.get('lost') == [GONE], f'the build knows the model it could not load: {j.get("lost")}')
    r = e.rect('job:lost')
    check(r is not None and e.rect('job:win') is not None, '«Сборка готова» says it')
    print('  shot', e.shot('1_done'))
    e.click('job:lost:show', frames=12)
    heavy, job = e.wait_rect('opt:win'), e.rect('job:win')
    check(e.rect('opt:part:models') is not None, '«Какие модели…» opens «Что тяжёлое»')
    m = {}
    t0 = time.time()
    while time.time() - t0 < 120:
        m = e.call(cmd='opt', op='models', top=20)
        if m.get('ready') and m.get('lost') is not None:
            break
        time.sleep(0.5)
    check(m.get('lost') == [GONE], f'on «Модели», naming the same model: {m.get("lost")}')
    check(e.rect('opt:models:lost') is not None, 'its warning line is in the window')
    check(job is not None and apart(heavy, job), f'the two windows do not overlap: heavy {heavy}, build {job}')
    view = e.rect('view')
    inside = lambda r: r and view and r[0] >= view[0] - 1 and r[2] <= view[2] + 1
    check(inside(heavy) and inside(job), f'and both stay over the 3D view, off the tool column and the side panel: view {view}')
    print('  shot', e.shot('2_both'))
    e.click('job:close', frames=8)
    check(e.rect('job:win') is None and e.rect('opt:win') is not None, 'the build window still takes its own clicks: «Закрыть» closed it')
finally:
    e.stop()

vmf = A.make_map('cleanroom')
e = A.Ed('clean', args=[vmf])
try:
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    j = build(e)
    check(j.get('exit') == 0 and j.get('lost') == [] and e.rect('job:lost') is None, f'a room without it: no line ({j.get("lost")})')
finally:
    e.stop()
if not A.FAILS:
    shutil.rmtree(A.W + '/out', ignore_errors=True)
A.finish()
