"""A word typed into the catalogue search on a new map puts that thing in the first row: «стол» gives tables, not trees
whose tags share letters, «бочка» barrels before «тумбочка», «забор» fences, «дерево» trees. The query is typed by keys
and the first row is read from the tiles on screen. Usage: assets_search.py [scale]"""
import os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'asr{int(scale * 10)}'
SB = nmlib.SB
nmlib.W = W = SB + '/sbassets/nms'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfasr.exe'
for d in (W + '/maps', W + '/lad', W + '/out'):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(SB + '/assetstarget/release/rusty-hammer.exe')

VOWELS = 'аеёиоуыэюяйь'
QUERIES = {'стол': None, 'бочка': None, 'забор': None, 'дерево': 'tree'}


def names_it(title, q):
    stem = q[:-1] if q[-1] in VOWELS else q
    for w in re.split(r'[^0-9a-zа-яё]+', (title or '').lower()):
        if w == q or (w.startswith(stem) and len(w) <= len(stem) + 2 and all(c in VOWELS for c in w[len(stem):])):
            return True
    return False


def search(ed, text):
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=20)
    ed.settle(10)


def first_row(ed, q, timeout=15):
    t0 = time.time()
    while time.time() - t0 < timeout:
        rects = ed.rects()
        r0 = rects.get('model:0')
        rows = ed.ui().get('cat_rows') or []
        if r0 and rows:
            ks = [k for k in range(len(rows)) if (rects.get(f'model:{k}') or [0, -1e9])[1] == r0[1]]
            return [rows[k] for k in ks]
        ed.settle(6)
    return []


ed = Ed(tag, scale=scale)
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    t0 = time.time()
    c = {}
    while time.time() - t0 < 240:
        c = ed.call(cmd='status').get('catalog') or {}
        if c.get('ready') and c.get('tags') != 'running':
            break
        time.sleep(0.5)
    print('  catalogue:', {k: c.get(k) for k in ('models', 'addons_shown', 'sources', 'export_error')}, flush=True)
    ed.key('Escape', frames=3)
    ed.click('group:things', frames=6)
    ed.click('tool:Поставить', frames=6)
    ed.wait_rect('browser:sources')
    for q, cat in QUERIES.items():
        search(ed, q)
        row = first_row(ed, q)
        r = ed.call(cmd='catalog', query=q, limit=1) or {}
        ms, total = r.get('ms'), r.get('total') or 0
        ed.shot(f'q_{q}')
        check(total < 2000, f'«{q}» finds {total} models, not every model with a tag that merely contains the letters')
        check(ms is not None and ms < 60, f'«{q}» search takes {ms} ms inside the editor')
        bad = [r['title'] for r in row if not (names_it(r['title'], q) or (cat and r.get('cat') == cat))]
        check(bool(row) and not bad, f'«{q}»: the first row ({len(row)} tiles, search {ms} ms) is the thing asked; off: {bad[:4]}; row: {[r["title"] for r in row][:6]}')
finally:
    ed.stop()
finish()
