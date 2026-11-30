"""The build key of buildmodes.py in memory, seconds instead of the real builds of opt_buildkeys.py: a sandbox copy of
the owner's buildmodes.py with scripts/py/build_resources.py applied (OPT_PY=old: the previous version of the patch),
temporary folders for the search path.

  1  full → model files changed → draft → full: the last full relights;
  2  a packed file put, same name, into a folder ahead of the one it was packed from: the pack key changes;
  3  an .ani added beside a model: the model key changes;
  12 a sprite's material named with folder and extension, its .vmt overridden: the material key changes.

usage: python opt_buildkeys_mem.py"""
import os, shutil, subprocess, sys, tempfile
from pathlib import Path
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as O
from optlib import check

t = Path(tempfile.mkdtemp(prefix='rh_keys_'))
py = t / 'py'
py.mkdir()
shutil.copy2(O.TOOLS + '/buildmodes.py', py / 'buildmodes.py')
patch = os.path.join(HERE, '..', 'py', 'build_resources.py')
if os.environ.get('OPT_PY') == 'old':
    old = subprocess.run(['git', '-C', os.path.join(HERE, '..', '..'), 'show', '242e2ed:scripts/py/build_resources.py'], capture_output=True, text=True, encoding='utf-8').stdout
    patch = str(t / 'old_patch.py')
    open(patch, 'w', encoding='utf-8').write(old)
if 'def resources(' not in (py / 'buildmodes.py').read_text(encoding='utf-8'):
    r = subprocess.run([sys.executable, patch, str(py / 'buildmodes.py')], capture_output=True, text=True)
    check(r.returncode == 0, f'patch applied: {(r.stdout + r.stderr).strip()[-200:]}')
sys.path[:0] = [str(py), O.TOOLS, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen']
import buildmodes as B

# 1: the state a draft leaves after the model files changed, then the plan of a full build on it
prev = dict(ok=True, geom='g', vis='full', rad='full', ents='e', props='p', lights='l', models='m1', mats='x', pack='full')
fp = dict(geom='g', ents='e', props='p', lights='l', models='m2', mats='x')
v, vis, rad, _ = B.plan('draft', fp, prev, py / 'buildmodes.py')
state = dict(prev)
# the patched build()'s own rule, as it stands in the file
src = (py / 'buildmodes.py').read_text(encoding='utf-8')
if "state['rad'] = None" in src and v == 'onlyents' and not rad and (prev.get('props') != fp['props'] or prev.get('models') != fp.get('models')):
    state['rad'] = None
state.update(fp)
_, _, rad2, why = B.plan('full', fp, state, py / 'buildmodes.py')
check(v == 'onlyents' and not rad and rad2 == 'full', f'1: draft vbsp {v} vrad {rad}; the next full relights: vrad {rad2} — «{why}»')

own, shared, final = t / 'own', t / 'shared', t / 'final'
for d in (own / 'sound/amb', shared / 'sound/amb', final):
    d.mkdir(parents=True)
B.search_dirs = lambda: [str(own), str(shared)]

# 2
(shared / 'sound/amb/wind.wav').write_bytes(b'old')
(final / 'pack_list.txt').write_text(f'sound/amb/wind.wav\n{shared / "sound/amb/wind.wav"}\n', encoding='utf-8')
a = B.packed_state(final)
(own / 'sound/amb/wind.wav').write_bytes(b'new!')
check(a != B.packed_state(final), '2: a same-named file ahead of the packed one changes the pack key')

# 3
(shared / 'models').mkdir()
(shared / 'models/x.mdl').write_bytes(b'm')
text = '"model" "models/x.mdl"\n'
r1 = B.resources(text)['models']
(shared / 'models/x.ani').write_bytes(b'a')
check(r1 != B.resources(text)['models'], '3: an added .ani changes the model key')

# 12
(shared / 'materials/sprites').mkdir(parents=True)
(shared / 'materials/sprites/glow01.vmt').write_text('"Sprite" {}', encoding='utf-8')
text = '"material" "sprites/glow01.vmt"\n'
m1 = B.resources(text)['mats']
(own / 'materials/sprites').mkdir(parents=True)
(own / 'materials/sprites/glow01.vmt').write_text('"Sprite" { "$x" "1" }', encoding='utf-8')
check(m1 != B.resources(text)['mats'], '12: a sprite .vmt overridden in a folder ahead changes the material key')

shutil.rmtree(t, ignore_errors=True)
O.done()
