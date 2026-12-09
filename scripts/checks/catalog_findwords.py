"""Search by meaning in the model catalogue, on the catalogue this machine really has (project packs, sets,
addons and workshop, the game's own models).

    catalog_findwords.py measure <exe> <out.json>   every model the catalogue offers, and each query of QUERIES
                                                    with its count, its first rows and the time it takes
    catalog_findwords.py ui <exe> [scale]           queries typed into «Каталог» by keys, shots of the panel

The sandbox is WF_NM_SB (every data path of the editor under it); the editor is started through ownport."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

QUERIES = ['дерево', 'tree', 'деревья', 'бочка', 'barrel', 'ящик', 'crate', 'стол', 'table', 'стул', 'chair', 'камень', 'rock',
           'куст', 'bush', 'забор', 'fence', 'фонарь', 'lamp', 'дуб', 'oak', 'ель', 'pine', 'ash', 'меч', 'sword', 'дверь', 'door',
           'машина', 'car', 'еда', 'food', 'телега', 'cart', 'сундук', 'chest', 'трава', 'grass', 'кровать', 'bed', 'лодка', 'boat',
           'мусор', 'trash', 'свет', 'light', 'baum', 'árbol', ',jxrf', 'lthtdj', 'bochka', 'дерево большое', 'бочка дерево', 'деревьев']


def setup(exe, tag):
    W = nmlib.W = nmlib.SB + '/sbnew'
    nmlib.SHOTS = W + '/shots'
    nmlib.MAPS = W + '/maps'
    nmlib.EXE = W + f'/bin/wf{tag}.exe'
    for d in (W + '/maps', W + '/autosave'):
        shutil.rmtree(d, ignore_errors=True)
    if os.path.exists(f'{W}/settings.json'):
        os.remove(f'{W}/settings.json')
    nmlib.install_copy(exe)


def open_map(ed):
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    t0 = time.time()
    c = {}
    while time.time() - t0 < 900:
        c = ed.call(cmd='status').get('catalog') or {}
        if c.get('ready'):
            break
        time.sleep(1)
    # the automatic tags (nouns, kinds) arrive from a worker; older builds do not say when, so wait until what
    # a few queries find stays the same for 15 s
    last, since = None, time.time()
    while time.time() - t0 < 900:
        c = ed.call(cmd='status').get('catalog') or {}
        if c.get('tags') == 'done':
            break
        now = (c.get('models'), *[ed.call(cmd='catalog', query=q, limit=1)['total'] for q in ('кровать', 'сундук', 'tree')])
        if now != last:
            last, since = now, time.time()
        elif time.time() - since > 15 and c.get('tags') is None:
            break
        time.sleep(1)
    print('  catalogue:', {k: c.get(k) for k in ('models', 'addons_shown', 'sources', 'export_error', 'tags')}, flush=True)
    return c


def measure(exe, out):
    setup(exe, 'fwm')
    ed = Ed('fwm')
    res = {'exe': exe, 'queries': {}}
    try:
        res['status'] = open_map(ed)
        every = ed.call(cmd='catalog', query='', show_hidden=True, limit=100000)
        res['all'] = every['items']
        print(f'  models: {every["total"]}', flush=True)
        for q in QUERIES:
            ed.call(cmd='catalog', query=q, limit=1)
            ms = []
            for _ in range(3):
                r = ed.call(cmd='catalog', query=q, limit=100000)
                ms.append(r['ms'])
            items = r['items']
            res['queries'][q] = {'total': r['total'], 'ms': min(ms), 'models': [i['model'] for i in items],
                                 'why': {i['model']: i.get('why') for i in items},
                                 'top': [{k: i.get(k) for k in ('model', 'title', 'why')} for i in items[:40]]}
            print(f'  «{q}»: {r["total"]}  {min(ms)} ms', flush=True)
        # the cost of one keystroke: each prefix of a word typed one letter at a time, the index already built
        word = 'деревянный стол'
        ks = []
        for n in range(1, len(word) + 1):
            ks.append(ed.call(cmd='catalog', query=word[:n], limit=1)['ms'])
        res['keystrokes'] = {'word': word, 'ms': ks}
        print(f'  keystrokes: max {max(ks)} ms', flush=True)
    finally:
        ed.stop()
    json.dump(res, open(out, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)


def search(ed, text):
    last = {'text': text} if text else {'key': 'Delete'}
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, last, frames=20)
    ed.settle(10)


def ui_pass(exe, scale):
    tag = f'fwu{int(scale * 100)}'
    setup(exe, tag)
    ed = Ed(tag, scale=scale)
    try:
        open_map(ed)
        ed.key('Escape', frames=3)
        ed.click('group:things', frames=6)
        ed.click('tool:Поставить', frames=6)
        ed.wait_rect('browser:sources')
        search(ed, '')
        base = ed.rect('cat:search')
        for q, want in (('дерево', 'tree'), ('tree', 'tree'), ('lthtdj', 'tree'), ('бочка', 'barrel'), ('barrel', 'barrel'), ('сосна', 'pine'), ('стол деревянный', 'table')):
            search(ed, q)
            rows = []
            t0 = time.time()
            while time.time() - t0 < 15 and not rows:
                rows = ed.ui().get('cat_rows') or []
                ed.settle(4)
            # the field and the panel stay where they were: no row of text pushed in above the tiles
            check(ed.rect('cat:search') == base, f'«{q}»: the search field stays put ({ed.rect("cat:search")} vs {base})')
            first = rows[:8]
            print(f'  «{q}»: {len(rows)} shown; first: {[(r.get("title"), r.get("model", "").rsplit("/", 1)[-1], r.get("why")) for r in first[:5]]}', flush=True)
            check(bool(rows), f'«{q}» shows models')
            hits = [r for r in first if want in (r.get('model') or '').lower() or want in (r.get('why') or '').lower() or r.get('kind') == f'kind_{want}']
            ed.shot(f'q_{q.replace(" ", "_")}')
            meant = next((i for i, r in enumerate(rows[:24]) if r.get('why')), 0)
            r0 = ed.rect(f'model:{meant}')
            if r0:
                # the tooltip of the first tile found by meaning, which says why
                ed.inp({'move': [(r0[0] + r0[2]) / 2, (r0[1] + r0[3]) / 2]}, {'wait': 40}, frames=30)
                time.sleep(0.6)
                ed.settle(10)
                ed.shot(f'tip_{q.replace(" ", "_")}')
                ed.inp({'move': [5, 5]}, frames=4)
            check(len(hits) >= min(3, len(first)), f'«{q}»: the first tiles are {want}: {[(r.get("title"), r.get("model")) for r in first]}')
    finally:
        ed.stop()
    finish()


if __name__ == '__main__':
    mode = sys.argv[1]
    if mode == 'measure':
        measure(sys.argv[2], sys.argv[3])
    else:
        ui_pass(sys.argv[2], float(sys.argv[3]) if len(sys.argv) > 3 else 1.0)
