"""A build is reused only while the files it reads are the same, and «Модели» judges the build that exists.
On a sandbox copy of the Widows Field working map, builds started by input (F9 → «Черновик» → «Собрать»):

  1  first draft;
  2  «Что тяжёлое» → «Модели» → «Сделать LOD» → «Собрать уровни» → «Поставить на карту», geometry untouched;
     draft again: the new model is in the static props of the new BSP with all its copies, its files in the pak;
  3  the model's files taken out of the project's content, the map not touched; draft: the build notices,
     the BSP has no copies of it and «Модели» names exactly this model as not found;
  4  the files put back, the map not touched; draft: the copies are in the BSP again and the warning is gone,
     though the compilers' appended log still holds the failure of build 3;
  5  nothing changed; draft: nothing is rebuilt.

The build's Python is the owner's, except buildmodes.py: a sandbox copy with scripts/py/build_resources.py applied
(left as it is when the owner's file already has the patch). OPT_PY=plain runs the owner's file unpatched.

usage: python opt_resbuild.py [scale]"""
import glob, json, os, shutil, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as O
from optlib import check, wait, click_seen
import optnav

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'res{int(scale * 10)}'
O.W = O.SB + '/sbres'
O.SHOTS = O.SB + '/sbopt/shots'
O.EXE = O.W + '/bin/wfres.exe'
OUT = O.W + '/out'
RAW, FINAL = OUT + '/rp_wf_edit.bsp', OUT + '/final/rp_wf_edit.bsp'
PY = O.W + '/py'

if os.path.isdir(O.W):
    shutil.rmtree(O.W)
free = shutil.disk_usage(O.SB).free / 2 ** 30
if free < 20:
    sys.exit(f'{free:.0f} GB free: not copying the map')
os.makedirs(PY)
os.makedirs(O.SHOTS, exist_ok=True)
O.prepare(fresh_map=True)
# no build of its own yet: the first one runs in full
for f in os.listdir(OUT):
    os.remove(f'{OUT}/{f}')
# the build records the edits against the snapshot kept beside the working copy
for f in ('.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(os.path.dirname(O.REAL_EDIT) + '/' + f, O.W + '/edit/' + f)

shutil.copy2(O.TOOLS + '/buildmodes.py', PY + '/buildmodes.py')
patched = 'def resources(' in open(PY + '/buildmodes.py', encoding='utf-8').read()
if not patched and os.environ.get('OPT_PY') != 'plain':
    r = subprocess.run([sys.executable, os.path.join(HERE, '..', 'py', 'build_resources.py'), PY + '/buildmodes.py'], capture_output=True, text=True)
    check(r.returncode == 0, f'patch applied to the sandbox copy of buildmodes.py: {(r.stdout + r.stderr).strip()[-200:]}')
    patched = r.returncode == 0
print('  buildmodes.py:', 'with the resources patch' if patched else 'as the owner has it, unpatched')
# the owner's edits.py with the sandbox buildmodes.py in front of his
open(PY + '/edits.py', 'w', encoding='utf-8').write(
    'import runpy, sys\n'
    f'sys.path[:0] = [{PY!r}, {O.TOOLS!r}]\n'
    f'sys.argv[0] = {O.TOOLS + "/edits.py"!r}\n'
    'runpy.run_path(sys.argv[0], run_name="__main__")\n')


def state():
    return json.load(open(OUT + '/.buildstate.json', encoding='utf-8'))


def build(e, n):
    """A draft by input; the finished job."""
    w = e.rect('opt:win')
    if w:
        e.inp({'move': [w[0] + 60, w[1] + 12]}, {'key': 'Escape'}, frames=6)
    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    j = wait(e, lambda e: e.call(cmd='compile', op='status')['job'] or {}, lambda j: j and not j.get('running', True), f'build {n}', 3600, 1.0)
    e.settle(6)
    check(j.get('exit') == 0, f'build {n}: exit {j.get("exit")} in {j.get("elapsed_s")} s, stages {j.get("stages")} — «{j.get("why")}» {j.get("error") or ""}')
    print('  shot', e.shot(f'{n}_built'))
    e.click('job:close', frames=6)
    return j


def models(e):
    """«Модели» opened by input, once the window has read the build that is on disk now."""
    if not e.rect('opt:win'):
        optnav.open_heavy(e)
    e.click('opt:part:models', frames=8)
    newest = max(os.path.getmtime(p) for p in (RAW, FINAL))
    return wait(e, lambda e: e.call(cmd='opt', op='models', top=60), lambda m: m.get('ready') and m.get('built') and abs(m['built'] - newest) < 1.0, 'the window read the new build', 600)


def vbsp_failed():
    return [l.split(':', 1)[1].strip().lower().replace('\\', '/') for l in open(OUT + '/vbsp.log', encoding='utf-8', errors='replace') if 'Failed to load studio model' in l]


e = O.Ed(tag, scale, extra_env={'WF_EDITS_PY': PY + '/edits.py'})
try:
    e.wait_loaded()
    e.key('Escape', frames=6)

    # 1
    j = build(e, 1)
    base = O.static_props(RAW)
    total = sum(base.values())
    check(total > 8000, f'build 1: {total} static props of {len(base)} models')
    geom = state()['geom']

    # 2
    m = models(e)
    check(not m['lost'] and e.rect('opt:models:lost') is None, f'build 1: no model reported as not found: {m["lost"]}')
    src = next(r for r in m['rows'] if r['model'] in set(m.get('lod_can') or []))
    k = m['rows'].index(src)
    click_seen(e, f'opt:model:{k}:lod')
    click_seen(e, 'opt:lod:make')
    made = wait(e, lambda e: e.call(cmd='opt', op='models', top=60), lambda m: (m.get('lod') or {}).get('made') is not None, 'levels made', 900, 2)['lod']['made']
    check('error' not in made, f'«Собрать уровни» for {src["model"]}: {made.get("error") or [x["tris"] for x in made["levels"]]}')
    undo = e.call(cmd='status')['undo']
    click_seen(e, 'opt:lod:apply', 12)
    wait(e, lambda e: e.call(cmd='opt', op='models', top=60), lambda m: m.get('lod') is None and m.get('note'), 'put on the map', 120)
    new = made['model'].lower()
    check(e.call(cmd='status')['undo'] == undo + 1, f'«Поставить на карту»: {src["copies"]} copies of {src["model"]} -> {new}, one undo step')
    print('  shot', e.shot('2_put'))
    files = [f.replace('\\', '/') for f in glob.glob(O.W + '/**/' + new[:-4] + '.*', recursive=True)]
    check(any(f.endswith('.mdl') for f in files), f'the new model lies in the project content: {[os.path.basename(f) for f in files]}')
    check(new not in base, 'the first build has no such model')

    j = build(e, 2)
    check(state()['geom'] == geom and 'vvis' not in (j.get('stages') or []), f'build 2 kept the geometry: stages {j.get("stages")}')
    sp = O.static_props(RAW)
    check(sp.get(new) == src['copies'], f'build 2: the new BSP has {sp.get(new)} copies of {new}, the map has {src["copies"]}')
    check(sum(sp.values()) == total, f'build 2: every static prop is there, {sum(sp.values())} of {total}')
    check(O.static_props(FINAL).get(new) == src['copies'] and new in O.pak_names(FINAL), 'build 2: the packed map has the copies and the model file')
    m = models(e)
    check(not m['lost'] and e.rect('opt:models:lost') is None, f'build 2: no model reported as not found: {m["lost"]}')
    saved = open(O.W + '/edit/rp_widowsfield_a1.vmf', 'rb').read()

    # 3
    away = O.W + '/away'
    os.makedirs(away)
    for f in files:
        shutil.move(f, away + '/' + os.path.basename(f))
    j = build(e, 3)
    check(open(O.W + '/edit/rp_widowsfield_a1.vmf', 'rb').read() == saved, 'the map file is the one build 2 compiled')
    sp = O.static_props(RAW)
    check(vbsp_failed() == [new] and new not in sp, f'build 3 noticed the missing files: the compiler could not load {vbsp_failed()}, copies in the BSP {sp.get(new)}')
    m = models(e)
    check(m['lost'] == [new], f'build 3: «Модели» names the model the build lacks: {m["lost"]}')
    r = O.into_view(e, 'opt:models:lost') or e.rect('opt:models:lost')
    check(r is not None, 'and the warning is on screen')
    print('  shot', e.shot('3_lost'))

    # 4
    for f in files:
        shutil.move(away + '/' + os.path.basename(f), f)
    j = build(e, 4)
    check(open(O.W + '/edit/rp_widowsfield_a1.vmf', 'rb').read() == saved, 'the map file is still the one build 2 compiled')
    sp = O.static_props(RAW)
    check(sp.get(new) == src['copies'] and sum(sp.values()) == total, f'build 4 noticed the files are back: {sp.get(new)} copies of {src["copies"]}, {sum(sp.values())} of {total} props')
    check(O.static_props(FINAL).get(new) == src['copies'] and new in O.pak_names(FINAL), 'build 4: the packed map has the copies and the model file')
    old = open(OUT + '/rp_wf_edit.log', encoding='utf-8', errors='replace').read().lower().replace('\\', '/')
    check(('failed to load studio model: ' + new) in old and not vbsp_failed(), 'the appended log still holds the failure of build 3, the last run has none')
    m = models(e)
    check(m['lost'] == [] and e.rect('opt:models:lost') is None, f'build 4: the old failure is not reported: {m["lost"]}')
    print('  shot', e.shot('4_back'))

    # 5
    before = os.path.getmtime(RAW), os.path.getmtime(FINAL)
    j = build(e, 5)
    check(not [s for s in (j.get('stages') or []) if s != 'install'] and (os.path.getmtime(RAW), os.path.getmtime(FINAL)) == before,
          f'build 5, nothing changed: nothing rebuilt (stages {j.get("stages")}) — «{j.get("why")}»')
finally:
    e.stop()
if not O.FAILS:
    shutil.rmtree(O.W, ignore_errors=True)
O.done()
