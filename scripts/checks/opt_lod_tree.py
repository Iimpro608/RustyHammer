"""«Сделать LOD» on the tree a beginner meets first: models/props_foliage/urban_tree_giant02.mdl, the heaviest model
of the «Лес» set on the lesson map. Its file lists a material no triangle uses (named ","), and it has four skins.

  the tree is the first row of «Модели» and «Сделать LOD» is offered for it;
  «Собрать уровни» ends with levels, not an error; any text the panel shows has no Latin words;
  every skin of the new model shows the same textures on the same triangles as the source;
  «Поставить на карту» is enabled and switches the copies in one undo step.

usage: python opt_lod_tree.py [scale]"""
import json, os, re, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'tree{int(scale * 10)}'
A.W = A.SB + '/sblodtree'
A.SHOTS, A.MAPS, A.FILES = A.W + '/shots', A.W + '/maps', A.W + '/files'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wflodtree.exe'
A.install_copy(A.BUILT)

TREE = 'models/props_foliage/urban_tree_giant02.mdl'
LATIN = re.compile(r'[A-Za-z]{2,}')


def prop(i, model, x, y):
    return f'entity\n{{\n\t"id" "{i}"\n\t"classname" "prop_static"\n\t"model" "{model}"\n\t"origin" "{x} {y} 0"\n\t"angles" "0 {i * 37 % 360} 0"\n}}\n'


vmf = A.make_map('lodtree', ''.join(prop(200 + k, TREE, 128 + 256 * k, 256) for k in range(2)), roof=False)


def models(e):
    return e.call(cmd='opt', op='models', top=20)


def wait(e, pred, what, timeout=300):
    t0 = time.time()
    while time.time() - t0 < timeout:
        m = models(e)
        if pred(m):
            return m
        time.sleep(0.5)
    raise RuntimeError(f'timed out: {what}')


def skins_by_name(meta, used):
    """For each skin: material shown on each used slot, by name."""
    mats = [m.lower() for m in meta['materials']]
    return [{mats[j]: mats[row[j]] for j in range(len(row)) if mats[j] in used} for row in meta['skins']]


SIZE = '2560x1440' if scale > 1.2 else None
e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded()
    e.key('Escape', frames=6)
    import optnav
    optnav.open_heavy(e)
    e.click('opt:part:models', frames=8)
    m = wait(e, lambda m: m.get('ready') and m.get('rows'), 'models listed', 60)
    rows = m['rows']
    check(rows and rows[0]['model'] == TREE, f'the tree is the first row: {[r["model"] for r in rows[:3]]}')
    check(TREE in (m.get('lod_can') or []), '«Сделать LOD» offered for it')
    e.click('opt:model:0:lod', frames=8)
    check(((models(e).get('lod') or {}).get('src')) == TREE, 'the LOD panel opens for the tree')
    check(True, 'shot ' + e.shot('1_panel'))
    e.click('opt:lod:make', frames=8)
    m = wait(e, lambda m: (m.get('lod') or {}).get('made') is not None, 'levels made', 600)
    made = m['lod']['made']
    check(True, 'shot ' + e.shot('2_made'))
    err = made.get('error')
    check(err is None, f'levels made: {err}')
    if err:
        check(not LATIN.search(err), f'the message has no Latin words: {err}')
    else:
        tris = [x['tris'] for x in made['levels']]
        check(len(tris) >= 2 and all(tris[i] > tris[i + 1] for i in range(len(tris) - 1)), f'each level has fewer triangles: {tris}')
        work = os.path.dirname(os.path.dirname(made['levels'][0]['close']))
        src = json.load(open(f'{work}/dump/src.json', encoding='utf-8'))
        got = json.load(open(f'{work}/verify/lod0.json', encoding='utf-8'))
        import numpy as np
        used = {src['materials'][i].lower() for i in np.unique(np.load(f'{work}/dump/src.npz')['M'])}
        a, b = skins_by_name(src, used), skins_by_name(got, used)
        check(len(a) == len(b) == 4 and a == b, f'every skin shows the same textures: {b}')
        ui = e.call(cmd='ui')['rects']
        check('opt:lod:apply' in ui, '«Поставить на карту» shown')
        u = e.call(cmd='status')['undo']
        e.click('opt:lod:apply', frames=12)
        m = wait(e, lambda m: m.get('ready') and m.get('lod') is None and m.get('note'), 'applied', 60)
        check(e.call(cmd='status')['undo'] == u + 1, f'applied in one undo step: {m.get("note")}')
        rows = m['rows']
        check(rows and rows[0]['model'] == made['model'] and rows[0]['lods'] == len(tris), f'the copies use the new model with its levels: {rows[0]}')
        check(True, 'shot ' + e.shot('3_applied'))
finally:
    e.stop()
A.finish()
