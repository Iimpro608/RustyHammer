"""«Что тяжёлое» on a map made elsewhere (a sandbox copy), by real input: opened as a plain map, a draft build from the
build window, then the window reads it, says in one sentence what is heaviest and offers its fixes; the models part
lists the models. Nothing assumes Widows Field.

usage: python opt_foreign.py <map.vmf> [scale]"""
import json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

src = sys.argv[1]
scale = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
name = os.path.splitext(os.path.basename(src))[0].lower()
if name == 'm':
    name = 'foreign'
tag = f'fgn{int(scale * 10)}_{name}'[:24]
A.W = A.SB + '/sbforeign'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wffgn.exe'
for d in (f'maps/{name}', f'out/{name}', 'lad'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(f'{A.MAPS}/{name}', exist_ok=True)
vmf = f'{A.MAPS}/{name}/{name}.vmf'
shutil.copyfile(src, vmf)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None

e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    st = e.call(cmd='status')
    check(st.get('loaded'), f'opened: {st.get("brushes")} brushes, {st.get("entities")} entities')
    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    e.click('build:cost', frames=8)
    check(True, 'shot ' + e.shot('1_cost'))
    e.click('build:go', frames=8)
    t0 = time.time()
    j = {}
    while time.time() - t0 < 3600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(2)
    check(j.get('exit') == 0 and not j.get('error'), f'draft build: exit {j.get("exit")} {j.get("error")} in {time.time() - t0:.0f} s, stages {j.get("done")}')
    e.key('Escape', frames=6)

    e.click('tool:Ещё', frames=6)
    e.click('more:view.heavy', frames=8)
    w = {}
    for _ in range(600):
        w = e.call(cmd='opt', op='wait', top=8)
        if w.get('rows') or w.get('error'):
            break
        time.sleep(0.5)
    check(bool(w.get('rows')) and not w.get('error'), f'the window read the build: {len(w.get("rows") or [])} rows, {w.get("error")}')
    for i, x in enumerate(w.get('rows') or []):
        print(f"  {i + 1:2d}. {x['value']:8.1f}  {x['title']} — {x['sub']}")
    d = e.call(cmd='opt', op='disp')
    check(bool(d.get('verdict')) and e.rect('opt:verdict') is not None, f'one plain sentence on top: «{d.get("verdict")}»')
    check('Вдов' not in (d.get('verdict') or ''), 'nothing about Widows Field')
    over = e.call(cmd='limits').get('over')
    print('  over the limit:', d.get('over'), '| limits:', over)
    check(bool(d.get('over')) == bool(over), 'a limit the map is over is named on top')
    print('  relief:', d.get('plan'))
    print('  fixes:', json.dumps(w.get('fixes'), ensure_ascii=False)[:600])
    e.settle(6)
    check(True, 'shot ' + e.shot('2_heavy'))
    e.click('opt:part:models', frames=8)
    m = {}
    for _ in range(240):
        m = e.call(cmd='opt', op='models', top=8)
        if m.get('ready'):
            break
        time.sleep(0.5)
    check(m.get('ready'), f'models listed: {len(m.get("rows") or [])} rows, LOD offered for {len(m.get("lod_can") or [])}')
    for x in (m.get('rows') or [])[:8]:
        print(f"     {x['copies']:4d} × {x['tris_one']:6d}  lods {x['lods']}  {x['model']}")
    e.settle(6)
    check(True, 'shot ' + e.shot('3_models'))
finally:
    e.stop()
A.finish()
