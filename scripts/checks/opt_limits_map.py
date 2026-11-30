"""Limits belong to the open map. A Widows Field build with 64 959 t-junction indices (99 % of the limit) sits in the
shared output, as on the owner's machine; then, by real input:

  «Новая карта» from the start screen: the limits read nothing of Widows Field — no build yet, the t-junction figure
  is the new map's own estimate (a few percent at most), nothing close to or over a limit, the status line quiet;
  a draft build of the new map: the limits read its own BSP, and the t-junction number equals lump 39 of that file;
  the Widows Field working copy still reads its own build: 64 959.

usage: python opt_limits_map.py [scale]"""
import os, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lim{int(scale * 10)}'
A.W = A.SB + '/sblimits'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wflim.exe'
WF_OUT = A.SB + '/sbopt/out'
for d in ('maps', 'out', 'lad', 'autosave'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(A.W + '/out')
for f in ('rp_wf_edit.bsp', 'vbsp.log'):
    shutil.copy2(f'{WF_OUT}/{f}', f'{A.W}/out/{f}')
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
LIMIT = 65536


def lump39(bsp):
    d = open(bsp, 'rb').read()
    return struct.unpack_from('<ii', d, 8 + 16 * 39)[1] // 2


def tj(e):
    return next(x for x in e.call(cmd='limits')['limits'] if x['id'] == 'primindices')


check(lump39(f'{A.W}/out/rp_wf_edit.bsp') == 64959, 'the Widows Field build in the shared output has 64 959 indices')

e = A.Ed(tag, args=['--start'], scale=scale, size=SIZE)
try:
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
    time.sleep(3)
    e.settle(10)
    lim = e.call(cmd='limits')
    r = tj(e)
    check('rp_wf_edit' not in (lim.get('bsp') or ''), f'the limits do not read the Widows Field build: {lim.get("bsp")}')
    check(r.get('last_build') is None, f'no build of the new map yet: last build {r.get("last_build")}')
    check((r.get('percent') or 0) < 5, f't-junction indices: estimate {r.get("estimate")}, {r.get("percent")} %')
    check(not lim.get('over') and not lim.get('close'), f'nothing close to or over a limit: over {lim.get("over")}, close {lim.get("close")}')
    worst = max((x.get('percent') or 0, x['id']) for x in lim['limits'])
    check(worst[0] < 50, f'the fullest limit in the status line is calm: {worst[1]} {worst[0]} %')
    check(True, 'shot ' + e.shot('1_new'))

    e.call(cmd='compile', op='start', mode='draft')
    t0 = time.time()
    j = {}
    while time.time() - t0 < 600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(1)
    bsp = (j.get('finished') or {}).get('out')
    check(j.get('exit') == 0 and bsp, f'draft build of the new map: {j.get("exit")} {j.get("error")}')
    got = None
    for _ in range(20):
        lim = e.call(cmd='limits')
        if lim.get('bsp') and os.path.normcase(os.path.abspath(lim['bsp'])) == os.path.normcase(os.path.abspath(bsp)):
            got = tj(e)
            break
        time.sleep(0.5)
    check(got is not None, f'the limits read the new map\'s own build: {lim.get("bsp")}')
    if got:
        want = lump39(bsp)
        check(got.get('last_build') == want, f't-junction indices of that build: {got.get("last_build")} = lump 39 {want}')
        check(not lim.get('over') and not lim.get('close'), f'still nothing close: {lim.get("over")} {lim.get("close")}')
    e.settle(6)
    check(True, 'shot ' + e.shot('2_built'))
finally:
    e.stop()

import optlib as L
L.prepare()
w = L.Ed(tag + 'wf', 1.0)
try:
    w.wait_loaded()
    w.settle(10)
    lim = w.call(cmd='limits', refresh=True)
    r = next(x for x in lim['limits'] if x['id'] == 'primindices')
    check((lim.get('bsp') or '').replace('\\', '/').endswith('/out/rp_wf_edit.bsp'), f'Widows Field reads its own build: {lim.get("bsp")}')
    check(r.get('last_build') == 64959, f'and its 64 959 indices: {r.get("last_build")}')
finally:
    w.stop()
A.finish()
