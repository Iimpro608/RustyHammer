"""The catalogue shows no tile for a model whose file the mounted content lacks (wf-ux's lesson: «бочка» gave
barrel_1_oc, placing it gave a magenta box). The sandbox's cached catalogue gets one such entry for the run; typing
its name in the catalogue search (Ctrl+F) finds nothing, a model with its file is still found. Usage: assets_catmiss.py [scale]"""
import glob, json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'catmiss_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhcat', '', roof=True)
CAT = W + '/lad/RustyHammer/catalog.json'
FAKE = 'models/rhnofile/rhnofile_barrel.mdl'
shutil.copy2(CAT, CAT + '.bak')
c = json.load(open(CAT, encoding='utf-8'))
it = dict(c['items'][0])
it.update(path=FAKE, on_map=False)
c['items'].insert(0, it)
json.dump(c, open(CAT, 'w', encoding='utf-8'), ensure_ascii=False)
os.utime(CAT, (os.path.getatime(CAT + '.bak'), os.path.getmtime(CAT + '.bak')))


def tiles(ed):
    return [k for k in ed.rects() if k.startswith('model:')]


def search(ed, text):
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'wait': 2},
           {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=3)
    ed.inp(*[{'text': ch} for ch in text], frames=3)
    ed.settle(12)


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    t0 = time.time()
    while not (ed.call(cmd='status').get('catalog') or {}).get('ready') and time.time() - t0 < 120:
        time.sleep(0.5)
    ed.settle(10)
    search(ed, 'rhnofile')
    found = tiles(ed)
    check(not found, f'no tile for a model without its file: {found}')
    q = ed.call(cmd='catalog', query='rhnofile')
    check(FAKE not in json.dumps(q), 'the catalogue does not list it')
    ed.shot('1_missing')
    import re
    real = re.findall(r'models/[^"]+?\.mdl', json.dumps(ed.call(cmd='catalog', limit=5)))
    stem = real[0].rsplit('/', 1)[-1][:-4] if real else 'none'
    search(ed, stem)
    check(len(tiles(ed)) >= 1, f'a model with its file is still found ({stem}): {len(tiles(ed))}')
    log = ''.join(open(p, encoding='utf-8', errors='replace').read() for p in glob.glob(W + '/lad/**/rusty-hammer.log', recursive=True))
    check('без файла модели' in log, 'the log says how many went')
    ed.shot('2_stock')
finally:
    ed.stop()
    shutil.move(CAT + '.bak', CAT)
finish()
