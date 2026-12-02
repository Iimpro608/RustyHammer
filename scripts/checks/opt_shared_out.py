"""Two maps of one folder build into the same output folder (`out` beside them, no project output set): «Модели»
of each judge that map's own build, not the last vbsp.log of the folder. By real input:

  a new map made with «Новая карта», copied as a.vmf (plus one static prop of a model that is nowhere) and b.vmf;
  a.vmf: draft (F9 → «Черновик» → «Собрать»); b.vmf: draft a few seconds later — vbsp.log of the folder is b's now;
  a.vmf opened again: «Что тяжёлое» → «Модели» name exactly a's missing model and show the warning;
  b.vmf opened again: no warning.

usage: python opt_shared_out.py [scale]"""
import os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import nmlib as N
from nmlib import check
import optlib as O
import optnav

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'so{int(scale * 10)}'
N.W = N.SB + '/sbshared'
N.SHOTS, N.MAPS = N.SB + '/sbopt/shots', N.W + '/maps'
N.BUILT = os.environ.get('OPT_EXE', N.SB + '/opttarget/release/rusty-hammer.exe')
N.EXE = N.W + '/bin/wfshared.exe'
shutil.rmtree(N.W, ignore_errors=True)
os.makedirs(N.MAPS)
N.install_copy(N.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
S = N.W + '/shared'
GONE = 'models/rh_check/nowhere_barrel.mdl'


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)


def opened(vmf, n):
    e = N.Ed(f'{tag}_{n}', args=[vmf], scale=scale, size=SIZE, extra_env={'WF_OUT_DIR': None})
    e.wait_loaded()
    no_tour(e)
    e.settle(6)
    return e


def build(e, n):
    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    t0, j = time.time(), {}
    while time.time() - t0 < 600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(0.5)
    check(j.get('exit') == 0, f'{n}: draft built: exit {j.get("exit")} {j.get("error") or ""}')
    e.key('Escape', frames=6)
    return (j.get('finished') or {}).get('out') or ''


def models(e):
    optnav.open_heavy(e)
    e.click('opt:part:models', frames=8)
    return O.wait(e, lambda e: e.call(cmd='opt', op='models', top=20), lambda m: m.get('ready') and m.get('built'), 'the window read the build', 300)


e = N.Ed(tag + '_new', scale=scale, size=SIZE)
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:size:small')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    src = e.app()['map']
finally:
    e.stop()
os.makedirs(S)
text = open(src, encoding='utf-8').read()
open(S + '/b.vmf', 'w', encoding='utf-8', newline='').write(text)
open(S + '/a.vmf', 'w', encoding='utf-8', newline='').write(
    text + 'entity\n{\n\t"id" "99999003"\n\t"classname" "prop_static"\n\t"model" "' + GONE + '"\n\t"solid" "6"\n\t"angles" "0 0 0"\n\t"origin" "0 0 32"\n}\n')

try:
    e = opened(S + '/a.vmf', 'a1')
    try:
        out_a = build(e, 'a')
    finally:
        e.stop()
    # b's run comes clearly later than a's map
    time.sleep(7)
    e = opened(S + '/b.vmf', 'b1')
    try:
        out_b = build(e, 'b')
    finally:
        e.stop()
    out = S + '/out'
    check(os.path.normcase(os.path.dirname(out_a)) == os.path.normcase(os.path.normpath(out)) == os.path.normcase(os.path.dirname(out_b)),
          f'both maps built into one folder: {out_a}, {out_b}')
    vlog = open(out + '/vbsp.log', encoding='utf-8', errors='replace').read()
    check('b.vmf' in vlog and GONE not in vlog.lower(), 'the folder\'s vbsp.log is b\'s run now')
    check(GONE in open(out + '/a.vbsp.log', encoding='utf-8', errors='replace').read().lower().replace('\\', '/'), 'a.vbsp.log keeps a\'s run with the failure')

    e = opened(S + '/a.vmf', 'a2')
    try:
        m = models(e)
        check(m['lost'] == [GONE], f'a: «Модели» name a\'s missing model: {m["lost"]}')
        r = O.into_view(e, 'opt:models:lost') or e.rect('opt:models:lost')
        check(r is not None, 'a: the warning is on screen')
        print('  shot', e.shot('a_lost'))
    finally:
        e.stop()
    e = opened(S + '/b.vmf', 'b2')
    try:
        m = models(e)
        check(m['lost'] == [] and e.rect('opt:models:lost') is None, f'b: no warning: {m["lost"]}')
        print('  shot', e.shot('b_clean'))
    finally:
        e.stop()
except Exception as ex:
    check(False, f'stopped: {type(ex).__name__}: {ex}')
if not N.FAILS:
    shutil.rmtree(N.W, ignore_errors=True)
N.finish()
