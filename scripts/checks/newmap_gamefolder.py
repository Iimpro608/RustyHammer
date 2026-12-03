"""A draft with the game's own compilers sees what the editor sees, and a map left without light is not «готово».
  A) a new map with its own ground material, plus a brush of a stock HL2 VPK material, one of garrysmod.vpk, one of
     an addon under garrysmod/addons, a prop_static of an addon model and one of a stock model: vbsp finds them all,
     the BSP has light, the stand-in game folder is gone after the build and the game's addons are whole;
  B) the ground's material switched to one that exists nowhere: vrad writes no light, the build fails and says
     «Свет не посчитан» naming the material.
Needs a build without tools++ beside it (the vrad log says «Garry's Mod Edition»). Usage: newmap_gamefolder.py"""
import glob, hashlib, os, re, shutil, sys, tempfile, time

sys.path.insert(0, os.path.dirname(__file__))
# the game's own compilers even where tools++ lies beside the tree
os.environ.setdefault('WF_TOOLSPP', 'none')
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

GM = r'C:\Program Files (x86)\Steam\steamapps\common\GarrysMod\garrysmod'
HL2_VPK = 'NATURE/SNOWFLOOR001A'
GM_VPK = 'phoenix_storms/trains/track_plate'


def addon_pick():
    """An addon's material (and the addon it is in) and model, the first found."""
    mat = mdl = home = None
    for a in sorted(os.listdir(GM + r'\addons')):
        root = os.path.join(GM, 'addons', a)
        for f in glob.glob(root + r'\materials\**\*.vmt', recursive=True):
            if not mat:
                mat, home = os.path.relpath(f, root + r'\materials')[:-4].replace('\\', '/'), a
        for f in glob.glob(root + r'\models\**\*.mdl', recursive=True):
            mdl = mdl or os.path.relpath(f, root).replace('\\', '/')
    return mat, mdl, home


def box(i, lo, hi, mat):
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    planes = [((x0, y1, z1), (x1, y1, z1), (x1, y0, z1)), ((x0, y0, z0), (x1, y0, z0), (x1, y1, z0)),
              ((x0, y1, z1), (x0, y0, z1), (x0, y0, z0)), ((x1, y1, z0), (x1, y0, z0), (x1, y0, z1)),
              ((x1, y1, z1), (x0, y1, z1), (x0, y1, z0)), ((x1, y0, z0), (x0, y0, z0), (x0, y0, z1))]
    axes = [('[1 0 0 0] 0.25', '[0 -1 0 0] 0.25')] * 2 + [('[0 1 0 0] 0.25', '[0 0 -1 0] 0.25')] * 2 + [('[1 0 0 0] 0.25', '[0 0 -1 0] 0.25')] * 2
    s = f'\tsolid\n\t{{\n\t\t"id" "{i}"\n'
    for k, (p, ax) in enumerate(zip(planes, axes)):
        pl = ' '.join('(%g %g %g)' % q for q in p)
        s += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{i * 10 + k}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{mat}"\n\t\t\t"uaxis" "{ax[0]}"\n'
              f'\t\t\t"vaxis" "{ax[1]}"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')
    return s + '\t}\n'


def prop(i, mdl, x):
    return f'entity\n{{\n\t"id" "{i}"\n\t"classname" "prop_static"\n\t"model" "{mdl}"\n\t"solid" "6"\n\t"origin" "{x} 512 0"\n\t"angles" "0 0 0"\n}}\n'


def build(e, size):
    e.call(cmd='compile', op='start', mode='draft')
    t0 = time.time()
    while True:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            return job, time.time() - t0
        time.sleep(1)


def logs(name):
    out = f'{W}/out/{name}'
    read = lambda f: open(f'{out}/{f}', 'rb').read().decode('latin1') if os.path.exists(f'{out}/{f}') else ''
    return out, read('vbsp.log'), read('vrad.log')


shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
install_copy()
addon_mat, addon_mdl, addon_root = addon_pick()
print('addon material', addon_mat, 'model', addon_mdl)
addons_before = sorted(os.listdir(GM + r'\addons'))


def fingerprint(path):
    """Size, modified time and a hash of the first and last MB: a write through a hard link or a junction shows."""
    st = os.stat(path)
    with open(path, 'rb') as f:
        head = f.read(1 << 20)
        f.seek(max(0, st.st_size - (1 << 20)))
        tail = f.read()
    return st.st_size, st.st_mtime_ns, hashlib.sha256(head + tail).hexdigest()


# a VPK the stand-in hard-links and a file of an addon it reaches through a junction
WATCH = [os.path.join(GM, 'garrysmod_000.vpk'), os.path.join(GM, 'addons', addon_root, 'materials', *addon_mat.split('/')) + '.vmt']
prints = {w: fingerprint(w) for w in WATCH}


def game_whole(tag):
    check(sorted(os.listdir(GM + r'\addons')) == addons_before, f"{tag}: the game's addons are all there")
    for w in WATCH:
        check(fingerprint(w) == prints[w], f'{tag}: {os.path.basename(w)} unchanged (size, time, first and last MB)')
    left = glob.glob(os.path.join(tempfile.gettempdir(), 'rh_gameview', f'g{e.proc.pid}-*'))
    check(not left, f'{tag}: the stand-in game folder is gone: {left}')
    check(not glob.glob(f'{W}/out/*/.rh_build/*'), f'{tag}: no work folder left')
e = Ed('nmgf')
try:
    e.settle(5)
    e.call(cmd='new_map', name='проба папка', size='medium', ground='snow', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    vmf = glob.glob(MAPS + '/*/*.vmf')[0]
    name = os.path.basename(vmf)[:-4]
    t = open(vmf, encoding='utf-8').read()
    own = re.search(r'"material" "(rh_[^"]+)"', t).group(1)
    check(os.path.isfile(os.path.join(os.path.dirname(vmf), 'content', 'materials', own + '.vmt')), f'A: the map has its own ground material {own}')
    orig = t
    i = t.index('\tsolid\n')
    t = t[:i] + box(90001, (0, 512, 0), (64, 576, 64), addon_mat) + box(90002, (128, 512, 0), (192, 576, 64), HL2_VPK) + box(90003, (-192, 512, 0), (-128, 576, 64), GM_VPK) + t[i:]
    j = t.index('cameras\n')
    t = t[:j] + prop(99001, addon_mdl, 256) + prop(99002, 'models/props_docks/dock_broken01a.mdl', -512) + t[j:]
    open(vmf, 'w', encoding='utf-8').write(t)
    e.call(cmd='open', path=vmf, force=True)
    e.wait_loaded()
    e.settle(5)
    job, sec = build(e, 'medium')
    out, vbsp, vrad = logs(name)
    print(e.shot('A_built'))
    check(job['exit'] == 0 and not job['error'], f'A: draft built in {sec:.0f} s, error {job["error"]}')
    check("Garry's Mod Edition" in vrad, 'A: built by the game\'s own vrad')
    for what, m in (('own', own), ('HL2 VPK', HL2_VPK), ('garrysmod.vpk', GM_VPK), ('addon', addon_mat)):
        check(not re.search(r'material "%s" not found|material on disk: %s' % (re.escape(m), re.escape(m)), vbsp, re.I), f'A: vbsp found the {what} material {m}')
    # an addon model that is read but not made for prop_static says «must be compiled with $staticprop»; one not
    # found says only «Error loading studio model»
    said = [l for l in vbsp.splitlines() if addon_mdl.lower() in l.lower()]
    check(not said or any('$staticprop' in l for l in said), f'A: vbsp read the addon model {addon_mdl}: {said}')
    check('dock_broken01a' not in vbsp, 'A: the stock model is there')
    b = B.read(f'{out}/{name}.bsp')
    check(b['lighting_ldr'] > 100_000, f'A: light data {b["lighting_ldr"]}')
    check(not glob.glob(f'{out}/.rh_build/*/.rh_game') and not glob.glob(f'{out}/.rh_build/*'), f'A: no work folder left: {glob.glob(out + "/.rh_build/*")}')
    game_whole('A')

    # the bare new map: only the ground takes light
    t = orig.replace(own, 'rh_nowhere/ground')
    open(vmf, 'w', encoding='utf-8').write(t)
    e.call(cmd='open', path=vmf, force=True)
    e.wait_loaded()
    e.settle(5)
    job, sec = build(e, 'medium')
    e.settle(10)
    print(e.shot('B_unlit'))
    ru = (job['error'] or {}).get('ru', '')
    check(job['exit'] not in (0, None) and ru.startswith('Свет не посчитан') and 'rh_nowhere/ground' in ru, f'B: exit {job["exit"]}, said: {ru}')
    check(not (job.get('finished') or {}), 'B: not «Карта собрана»')
    game_whole('B')
finally:
    e.stop()
finish()
