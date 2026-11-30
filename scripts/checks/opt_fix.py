"""«Облегчить» → «Отдельной моделью» in the «Что тяжёлое» window, driven by real input at one display scale.

In a fresh sandbox (the generator output plus a copy of the owner's records if he has any, opened by edits.py; the copy of the
last build for the list):
  the top seam row offers «Облегчить»; its panel shows the expected gain; «Проверить сборкой» compiles the map
  before and after with vbsp++ and shows fewer seams, more faces, no leak; «Применить» is one undo step;
  Ctrl+Z gives the map back byte for byte; Ctrl+Y and Ctrl+S write the records, and the records replayed
  onto the generator output compile to the same seams and faces as the check build.

usage: python opt_fix.py [scale]"""
import json, os, shutil, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as L
from optlib import check, done

GEN_VMF = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'
GEN = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
REAL_RECORDS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/owner_edits_rp_widowsfield_a1.json'
# edits.py with the `check` command and to_entity records: the sandbox stand-in runs the patched copies until merged
EDITS_PY = os.environ.get('OPT_EDITS_PY', L.W + '/edits_wrap.py')
# the edits.py / owner_edits.py under test (the patched copies until merged); replay must use the same owner_edits
PY = os.environ.get('OPT_PY', L.W + '/pyfix')
sys.path[:0] = [PY, GEN, TOOLS]

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'fix{int(scale * 10)}'
W = f'{L.W}/{tag}'
if os.path.exists(W):
    shutil.rmtree(W, onexc=lambda f, p, e: (os.chmod(p, 0o666), f(p)))
for d in ('base', 'edit', 'out', 'bin', 'shots', 'lad', 'autosave'):
    os.makedirs(f'{W}/{d}')
shutil.copyfile(GEN_VMF, W + '/base/rp_widowsfield_a1.gen.vmf')
if os.path.exists(REAL_RECORDS):
    shutil.copyfile(REAL_RECORDS, W + '/owner_edits.json')
for f in ('rp_wf_edit.bsp', 'vbsp.log'):
    shutil.copy2(f'{L.REAL_OUT}/{f}', f'{W}/out/{f}')
L.W, L.SHOTS, L.EXE = W, W + '/shots', W + '/bin/wfopt.exe'
shutil.copy2(L.BUILT, L.EXE)
r = subprocess.run([sys.executable, TOOLS + '/edits.py', 'open', '--no-launch'], capture_output=True, text=True, encoding='utf-8', env=L.env())
EDIT = W + '/edit/rp_widowsfield_a1.vmf'
check(r.returncode == 0 and os.path.exists(EDIT), f'working copy made by edits.py open: {(r.stdout + r.stderr).strip()[-160:]}')

# the palette imports its scripts from beside edits.py: keep them findable when the stand-in is used
e = L.Ed(tag, scale, extra_env={'WF_EDITS_PY': EDITS_PY, 'PYTHONPATH': TOOLS + os.pathsep + GEN})


def heavy():
    return e.call(cmd='opt', op='heavy', top=5)


def snap(name):
    p = f'{W}/{name}.vmf'
    if os.path.exists(p):
        os.remove(p)
    e.call(cmd='save', path=p)
    return open(p, 'rb').read()


try:
    e.wait_loaded()
    log = open(W + '/lad/RustyHammer/rusty-hammer.log', encoding='utf-8', errors='replace').read()
    check(f'127.0.0.1:{e.port}' in log, f'editor pid {e.proc.pid} answers on its own port {e.port}')
    e.key('Escape', frames=6)
    t0 = snap('t0')
    e.click('tool:Ещё', frames=6)
    e.click('more:view.heavy', frames=8)
    h = heavy()
    for _ in range(300):
        if h.get('rows') and not h['busy']:
            break
        e.settle(6)
        h = heavy()
    top = h['rows'][0]
    check(top['tj'] > 1000 and top['brushes'] > top['world'], f"top seam row «{top['title']}»: {top['tj']}, {top['brushes']} brushes ({top['world']} world)")

    e.click('opt:fix:0', frames=6)
    h = heavy()
    f = h.get('fix') or {}
    check(f.get('piece') == top['piece'] and f.get('brushes') == top['brushes'] - top['world'] and f.get('est') == round(top['tj']),
          f"«Облегчить» opens the panel for that row: {f}")
    check(e.rect('opt:fix:panel') is not None and e.rect('opt:fix:check') is not None, 'panel and its buttons are on screen')
    L.check(True, 'shot ' + e.shot('1_panel'))
    u_pre = e.call(cmd='status')['undo']
    e.click('opt:fix:apply', frames=6)
    f = heavy().get('fix') or {}
    check(f.get('ready') and e.call(cmd='status')['undo'] == u_pre, f"«Применить» refused before the check: {f.get('ready')}")

    e.click('opt:fix:check', frames=6)
    t = time.time()
    c = None
    while time.time() - t < 600:
        f = heavy().get('fix') or {}
        if f.get('checked'):
            c = f['checked']
            break
        time.sleep(2)
    check(c is not None and 'error' not in c, f'check build finished in {time.time() - t:.0f} s: {c and c.get("error")}')
    b, a = c['before'], c['after']
    check(b['primindices'] > 60000 and a['primindices'] < b['primindices'] - 3000, f"seams {b['primindices']} -> {a['primindices']}")
    check(a['faces'] > b['faces'] and a['models'] == b['models'] + 1, f"faces {b['faces']} -> {a['faces']}, models {b['models']} -> {a['models']}")
    check(c['leaked'] is False, 'no leak with the change')
    f = heavy().get('fix') or {}
    check(f.get('ready') == '' and f.get('refuse') is None, f"after the check «Применить» is open; near the limit: {f.get('near')}")
    e.settle(4)
    L.check(True, 'shot ' + e.shot('2_checked'))

    u0 = e.call(cmd='status')['undo']
    e.click('opt:fix:apply', frames=8)
    h = heavy()
    u1 = e.call(cmd='status')['undo']
    check(u1 == u0 + 1 and top['piece'] in h['done'] and h.get('fix') is None and h.get('note'), f'«Применить» is one undo step ({u0} -> {u1}), row marked done: {h.get("note")}')
    t1 = snap('t1')
    txt = t1.decode('utf-8')
    check(txt.count('"classname" "func_brush"') >= 1 and t1 != t0, 'the map now has the func_brush')
    L.check(True, 'shot ' + e.shot('3_applied'))

    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    tz = snap('tz')
    check(tz == t0, f'Ctrl+Z gives the map back byte for byte ({len(tz)} vs {len(t0)} bytes)')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=6)
    ty = snap('ty')
    check(ty == t1, 'Ctrl+Y makes it again, byte for byte')

    rec = W + '/owner_edits.json'
    m0 = os.path.getmtime(rec) if os.path.exists(rec) else 0
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
    t = time.time()
    while time.time() - t < 300 and (os.path.getmtime(rec) if os.path.exists(rec) else 0) == m0:
        time.sleep(0.5)
    time.sleep(2)
    data = json.load(open(rec, encoding='utf-8'))
    import owner_edits as OE
    new = [x for x in data['edits'] if x['op'] in ('add_solid', 'remove_solid') and x.get('id') not in {y.get('id') for y in (json.load(open(REAL_RECORDS, encoding='utf-8'))['edits'] if os.path.exists(REAL_RECORDS) else [])}]
    ops = {}
    for x in new:
        ops[x['op']] = ops.get(x['op'], 0) + 1
    te = [x for x in data['edits'] if x['op'] == 'to_entity']
    check(ops == {} and len(te) == 1 and len(te[0]['keys']) == f['brushes'], f"Ctrl+S recorded the move as one to_entity record of {len(te[0]['keys']) if te else 0} brushes (other brush records {ops})")
    out, rep = OE.apply_text(open(W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read(), data['edits'])
    check(not rep['stale'], f"records replay without stale ones ({len(rep['stale'])})")
    rp = W + '/replayed.vmf'
    open(rp, 'w', encoding='utf-8', newline='\n').write(out)
    lumps, leaked, sec, _ = L.compile_vmf(rp, W + '/replay', 'replayed')
    check(lumps is not None and not leaked and lumps['primindices'] == a['primindices'] and lumps['faces'] == a['faces'],
          f"replayed records compile like the check build: seams {lumps and lumps['primindices']} vs {a['primindices']}, faces {lumps and lumps['faces']} vs {a['faces']}, leak {leaked}, {sec} s")
finally:
    e.stop()
done()
