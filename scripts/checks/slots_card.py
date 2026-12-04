"""«Материалы модели» on a placed model, through real input: the card lists the materials the model shows, a click on
«Заменить…» opens the material window, a picked material goes on that part (the key in the file, a changed picture
in the view), Ctrl+Z / Ctrl+Y take it off and put it back, «Вернуть свой» restores it, a wall material gets its
warning, a material made for models is offered too, «Заменить модель…» leaves no swap behind, and save → reopen
keeps the swap with only its key added to the file. The card's texts are checked not to be cut or overlap (the
editor's own audit) at the given UI scale.

usage: slots_card.py [scale]   env: WF_NM_SB (own sandbox), WF_EXE (the editor to copy), WF_CHECK_PORTS, WF_WINDOW
"""
import difflib, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish, install_copy  # noqa: E402
from PIL import Image, ImageChops, ImageStat  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'slots{int(scale * 100)}'
W = nmlib.W
for d in (nmlib.MAPS, W + '/lad', W + '/out', W + '/autosave'):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy(os.environ.get('WF_EXE', nmlib.BUILT))

# models of the game with three or more textures, the lamp with two skins
CANDIDATES = [
    'models/props_lab/mobileprojector.mdl', 'models/props_combine/combine_interface001.mdl', 'models/props_silo/desk_console3.mdl',
    'models/props_c17/light_magnifyinglamp02.mdl', 'models/props_phx/misc/soccerball.mdl', 'models/props_junk/wood_crate001a.mdl',
]


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def until(f, secs=8.0):
    end = time.time() + secs
    while True:
        v = f()
        if v or time.time() > end:
            return v
        time.sleep(0.1)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def rows(e):
    return sorted(int(m.group(1)) for k in e.rects() for m in [re.match(r'card:slot:(\d+)$', k)] if m)


def ent(e, i):
    return next((x for x in e.call(cmd='list', query=str(i), limit=5)['entities'] if x['id'] == i), {})


def audit(e, where):
    e.settle(4)
    t = e.ui().get('texts') or {}
    card = e.rect('card:view')
    # a text whose middle is in the card: the strip over the 3D view ends at the card's edge and is not the card's
    inside = lambda r: card and r and card[0] <= (r[0] + r[2]) / 2 <= card[2] and card[1] <= (r[1] + r[3]) / 2 <= card[3]
    cut = [c['text'] for c in t.get('cut') or [] if inside(c.get('rect'))]
    over = [f"{o['a']} / {o['b']}" for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card cut or overlapping at {scale} ({cut[:3]} {over[:3]})')


def reach(e, name, area='card:view', tries=30):
    for _ in range(tries):
        rs = e.rects()
        r, v = rs.get(name), rs.get(area)
        if r is None:
            return None
        if v is None or (v[1] - 1 <= r[1] and r[3] <= v[3] + 1):
            return e.wait_rect(name)
        e.inp({'move': centre(v)}, {'wait': 2}, {'wheel': -2 if r[3] > v[3] else 2}, frames=4)
    return None


def view_box(e, shot):
    """A square round the middle of the 3D view, left of the side panel, where `focus` put the model."""
    w, h = Image.open(shot).size
    side = e.rect('side')
    cx, cy = (side[0] if side else w) / 2, h / 2
    s = 140 * scale
    return (int(max(0, cx - s)), int(max(0, cy - s)), int(cx + s), int(cy + s))


def change(a, b, box):
    ia, ib = Image.open(a).convert('RGB').crop(box), Image.open(b).convert('RGB').crop(box)
    return sum(ImageStat.Stat(ImageChops.difference(ia, ib)).mean) / 3


def pick(e, k, words, prefix):
    """«Заменить…» of row k, the search typed, the first tile whose name starts with `prefix` clicked; its name."""
    r = reach(e, f'card:slot:{k}:swap')
    check(r is not None, f'«Заменить…» of material {k} is on screen')
    if r is None:
        return None
    e.click_at(*centre(r), frames=8)
    s = until(lambda: e.rect('mat:search'), 5)
    check(s is not None, 'the material window opened')
    e.click_at(*centre(s), frames=3)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': words}, frames=12)
    tiles = until(lambda: sorted(n for n in e.rects() if n.startswith('mat:' + prefix)), 8) or []
    check(bool(tiles), f'«{words}» offers materials under {prefix} ({tiles[:3]})')
    if not tiles:
        return None
    e.click_at(*centre(e.wait_rect(tiles[0])), frames=12)
    e.settle(10)
    return tiles[0][len('mat:'):]


e = Ed(tag, scale=scale, size=os.environ.get('WF_WINDOW', '1280x800'))
try:
    e.settle(10)
    e.call(cmd='new_map', name='slots', size='small', ground='grass', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='settings', set={'simple': False})

    best = None
    for m in CANDIDATES:
        r = e.call(cmd='place', model=m, pos=[0, 0, 0])
        pid = (r.get('entities') or [{}])[0].get('id') or r.get('id')
        e.call(cmd='select', ids=[pid])
        e.settle(10)
        n = until(lambda: rows(e), 4) or []
        print(f'  {m}: {len(n)} materials shown', flush=True)
        if best is None or len(n) > len(best[2]):
            if best:
                e.call(cmd='delete', ids=[best[1]])
            best = (m, pid, n)
        else:
            e.call(cmd='delete', ids=[pid])
        if len(n) >= 3:
            break
    model, pid, shown = best
    check(len(shown) >= 2, f'the card lists the materials of {model} ({shown})')
    e.call(cmd='select', ids=[pid])
    e.call(cmd='focus', ids=[pid])
    e.settle(20)
    path = save(e).get('file')
    check(bool(path) and os.path.isfile(path), f'the map with the model is saved ({path})')
    before_text = open(path, encoding='utf-8', errors='replace').read()
    k, k2 = shown[0], shown[1]
    base = e.shot('before')
    audit(e, 'card with «Материалы модели»')

    wall = pick(e, k, 'brickwall', 'brick/')
    mats = ent(e, pid).get('mats') or []
    check(wall is not None and any(s['index'] == k and s['material'] == wall for s in mats), f'the file holds the swap of material {k} for {wall} ({mats})')
    swapped = e.shot('wall')
    box = view_box(e, base)
    diff = change(base, swapped, box)
    check(diff > 0.5, f'the view shows the model with another material (mean change {diff:.2f})')
    warn = reach(e, 'card:slot:brush_warn')
    check(warn is not None, 'a wall material gets its warning on the card')
    e.shot('wall_warning')
    audit(e, 'card with a wall material')

    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    check(not (ent(e, pid).get('mats') or []), 'Ctrl+Z takes the swap off')
    d2 = change(base, e.shot('undone'), box)
    check(d2 < max(diff / 3, 0.3), f'the view is back to the model\'s own material ({d2:.2f} against {diff:.2f})')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    check(any(s['index'] == k for s in (ent(e, pid).get('mats') or [])), 'Ctrl+Y puts it back')

    r = reach(e, f'card:slot:{k}:back')
    check(r is not None, '«Вернуть свой» is on the swapped row')
    if r:
        e.click_at(*centre(r), frames=10)
    check(not (ent(e, pid).get('mats') or []), '«Вернуть свой» takes the swap off')

    mm = pick(e, k2, 'models/props', 'models/')
    check(mm is not None and any(s['index'] == k2 and s['material'] == mm for s in (ent(e, pid).get('mats') or [])), f'material {k2} swapped for a model material {mm}')
    e.shot('model_mat')
    audit(e, 'card with a model material')

    text = open(save(e)['file'], encoding='utf-8', errors='replace').read()
    changed = [l for l in difflib.unified_diff(before_text.splitlines(), text.splitlines(), lineterm='', n=0) if l[:1] in '+-' and not l.startswith(('+++', '---'))]
    check(bool(changed) and all('"rh_mat' in l for l in changed), f'the saved file differs from the one before only by swap keys ({changed[:4]})')

    e.call(cmd='open', path=path)
    e.wait_loaded()
    no_tour(e)
    check(any(s['index'] == k2 and s['material'] == mm for s in (ent(e, pid).get('mats') or [])), 'after reopening the swap is there')
    e.call(cmd='select', ids=[pid])
    e.call(cmd='focus', ids=[pid])
    e.settle(20)
    check(until(lambda: e.rect(f'card:slot:{k2}:back'), 5) is not None, 'after reopening the card shows the swapped row')
    e.shot('reopened')

    # «Заменить модель…» runs this same change: a model alone
    e.call(cmd='slot', ids=[pid], index=k, material=wall)
    other = next(m for m in CANDIDATES if m != model)
    e.call(cmd='set', ids=[pid], model=other)
    e.settle(10)
    x = ent(e, pid)
    check(x.get('model') == other and not x.get('mats'), f'another model starts with its own materials ({x.get("model")}, {x.get("mats")})')
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    x = ent(e, pid)
    check(x.get('model') == model and len(x.get('mats') or []) == 2, f'undoing the replacement brings the model and its swaps back ({x.get("mats")})')
    # a material that cannot go on a model is refused
    ok, msg = e.try_call(cmd='slot', ids=[pid], index=k, material='nature/water_canals_water2')
    check(not ok, f'water is refused for a model ({msg})')
finally:
    e.stop()
print('scale', scale)
finish()
