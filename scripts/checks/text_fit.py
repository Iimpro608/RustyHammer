"""No text runs out of its box and no two lines of a box lie over each other, in every menu, popup, card,
panel and window a newcomer opens. Run at 1280×800 and at 1600×900 (WF_WINDOW).

The editor reads the shapes it is about to paint (`ui` → `texts`): text past the side of its clip box is cut,
two texts of one box crossing each other overlap. Panels over the 3D view (the keys, «С чего начать», the light
switch, lesson cards, a toast) are separate boxes, so they are checked pair by pair not to cover each other.
Everything is opened by real input — clicks on the top bar menus and the mode menu, Alt+1…9 for the modes with
their strip and panel, the command search (Ctrl+K) for the windows, a click on a thing and on a block for their
cards.

With WF_LANG=en (the editor started in English) every painted text of every place is read too: a line with
Russian letters is a string the dictionary misses. They go to WF_SHOTS/cyrillic.json (for `i18n.py painted`)
and fail the run; what the user typed and the language's own name are allowed.

usage: text_fit.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW, WF_LANG; it saves the open map once: run it on a sandbox's)
"""
import json, os, re, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, SHOTS, centre, new_map, until

e = Ed()
e.wait_loaded()
e.settle(30)
e.call(cmd='settings', set={'simple': False})
e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
e.settle(10)
SIZE = os.environ.get('WF_WINDOW', '1600x900')
bad = []
EN = os.environ.get('WF_LANG', '').lower() == 'en'
CYR = re.compile('[\u0400-\u04FF]')
# the language's own name on its button, the sandbox project's own name, and whatever a check types into a field
ALLOW = {'Русский', 'Language / Язык', 'Вдовье поле'}
typed = set()
EN_TEXT = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'assets', 'lang', 'en.json'), encoding='utf-8'))['text'] if EN else {}
russian = {}
if EN:
    e.call(cmd='ui', lines=True)


seen = []


def rects():
    return e.ui().get('rects') or {}


def look(where, shot=False):
    """Two frames painted, then what the audit found there."""
    e.settle(4)
    time.sleep(0.15)
    t = e.ui().get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    for c in cut:
        bad.append((where, 'cut', c['text'], c['rect'], c['box']))
    for o in over:
        bad.append((where, 'overlap', f"{o['a']} / {o['b']}", o['a_rect'], o['b_rect']))
    if (cut or over or shot):
        e.shot(f'fit_{where}')
    seen.append((where, t.get('texts', 0)))
    if EN:
        if 'lines' not in t:
            russian[where] = ['(the editor sent no painted lines)']
            return t.get('texts', 0)
        left = [s for s in t['lines'] if CYR.search(s) and s.strip() not in ALLOW | typed]
        if left:
            russian[where] = sorted(set(left))
    return t.get('texts', 0)


def esc(n=2):
    for _ in range(n):
        e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)


def click_mark(name):
    r = until(lambda: rects().get(name), 3)
    if r:
        e.click(centre(r), frames=6)
    return r


crossed = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]


def panels_settled(limit=1.0):
    """A panel placed against another reads that one's rect of the frame before, so a map just opened may show
    them crossed for a frame or two: what counts is that they come apart within `limit` seconds."""
    t0, first = time.time(), None
    while True:
        ps, over = panels_apart(rects())
        if first is None:
            first = over
        if not over or time.time() - t0 > 3.0:
            return ps, over, round(time.time() - t0, 2), first
        time.sleep(0.05)

def panels_apart(rs):
    """The text audit compares lines inside one box; two panels over the view are two boxes, so it never sees
    one covering the other. Each pair of them must lie apart."""
    ps = {k: v for k, v in rs.items() if k in ('keys:panel', 'starter:panel', 'lesson:card', 'lesson:offer', 'lesson:end', 'modenote', 'toast') or k.startswith('daylight:')}
    group = lambda k: k.split(':')[0]
    return ps, [(a, b) for a in ps for b in ps if a < b and group(a) != group(b) and crossed(ps[a], ps[b])]


def legend_on():
    return bool(((e.call(cmd='settings') or {}).get('settings') or {}).get('legend'))


def reopen(back):
    e.call(cmd='app', op='open', path=back, force=True)
    until(lambda: e.call(cmd='app', op='state').get('map') == back and e.call(cmd='status').get('loaded'), 120)
    e.wait_loaded()
    e.settle(20)
    e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
    e.settle(10)


# «Значки на карте» is a saved setting the window list below turns on: put back as it was at the end, so one
# run does not change the next
legend0 = legend_on()
n0 = look('start')
e.check(n0 > 20, f'the audit reads the text on screen ({n0} texts)')
ps, over = panels_apart(rects())
e.shot('fit_start_panels')
e.check('keys:panel' in ps and not over, f'{SIZE}: the panels over the view at the start cover none of each other: {sorted(ps)}, over {over}')
# «С чего начать» shows only over a map as «Новая карта» made it, with no window open: on a sandbox with a real map
# a new one is made for it, then the sandbox's map is opened again for the rest
if 'starter:panel' not in ps:
    back = e.call(cmd='app', op='state').get('map')
    new_map(e, 'fit_starter')
    e.settle(30)
    until(lambda: rects().get('starter:panel'), 20)
    look('new_map')
    ps, over, took, first = panels_settled()
    over = over if took <= 1.0 else over or first
    e.shot('fit_new_map_panels')
    reopen(back)
e.check('keys:panel' in ps and 'starter:panel' in ps and not over,
        f'{SIZE}: on a new map the keys panel and «С чего начать» are both shown and neither covers the other: {sorted(ps)}, over {over}' + (f' (apart after {took} s, first {first})' if 'took' in dir() else ''))

# a person who keeps «Значки на карте» open: the window docks at the top of the view, the tiles at its bottom
back = e.call(cmd='app', op='state').get('map')
e.call(cmd='settings', set={'legend': True})
new_map(e, 'fit_legend')
e.settle(30)
tiles = until(lambda: rects().get('starter:panel'), 20)
e.shot('fit_new_map_legend')
e.check(legend_on() and bool(tiles), f'{SIZE}: with «Значки на карте» kept open a new map still shows «С чего начать» (legend {legend_on()}, tiles {tiles})')
e.call(cmd='settings', set={'legend': legend0})
reopen(back)

# ---------------------------------------------------------------- a toast clear of the panels at the bottom
# saving the sandbox's map says «Сохранено: …» in a toast, with the keys panel and the light offer shown
esc(2)
e.call(cmd='tool', name='select')
e.settle(6)
e.call(cmd='save')
toast = until(lambda: rects().get('toast'), 10)
e.settle(3)
rs = rects()
toast = rs.get('toast') or toast
panels, pairs = panels_apart(rs)
hit = [k for k, v in panels.items() if k != 'toast' and toast and crossed(toast, v)]
e.shot('fit_toast')
e.check(bool(toast) and 'keys:panel' in panels and not hit, f'{SIZE}: a toast lies clear of the keys panel, the light offers and the lesson cards: toast {toast}, over {hit}')
e.check(not pairs, f'{SIZE}: with the toast up no two panels at the bottom cover each other: {pairs}')
esc(2)
e.call(cmd='tool', name='select')
# the same with the tools of «Строить» open: the toast keeps clear of their column too
until(lambda: not rects().get('toast'), 6)
if e.check(bool(click_mark('group:build')), f'{SIZE}: the «Строить» tile is on the strip'):
    e.settle(6)
    # the same save twice says the same and shows no toast the second time: a refusal shows every time
    e.inp({'key': 'Delete'}, frames=4)
    toast = until(lambda: rects().get('toast'), 10)
    e.settle(3)
    rs = rects()
    toast = rs.get('toast') or toast
    panels, _ = panels_apart(rs)
    col = rs.get('group:row:build')
    hit = [k for k, v in list(panels.items()) + [('group:row:build', col)] if k != 'toast' and v and toast and crossed(toast, v)]
    e.shot('fit_toast_column')
    e.check(bool(toast) and bool(col) and not hit, f'{SIZE}: with a tool column open the toast lies clear of it and of the panels: toast {toast}, column {col}, over {hit}')
    esc(2)
    e.call(cmd='tool', name='select')


# ---------------------------------------------------------------- top bar menus
for m in ['menu:Файл', 'menu:Места', 'menu:Слои', 'menu:Вид', 'menu:2D']:
    if click_mark(m):
        look(m.replace(':', '_'))
    esc()

# ---------------------------------------------------------------- the mode menu
if click_mark('top:workmode'):
    look('workmode_menu', shot=True)
esc()

# ---------------------------------------------------------------- every mode, its strip, panel and «…»
for i in range(1, 10):
    e.inp({'key_down': 'Alt'}, {'key': str(i)}, {'key_up': 'Alt'}, frames=6)
    e.settle(10)
    look(f'mode{i}')
    if click_mark('mode:more'):
        look(f'mode{i}_more')
        esc(1)
e.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)

# ---------------------------------------------------------------- cards
ids = [x['id'] for x in e.call(cmd='list', query='prop_static', min=[-9400, 12100, -20000], max=[-6900, 14500, 20000], limit=20)['entities']]
if ids:
    e.call(cmd='select', ids=[ids[0]])
    e.settle(10)
    look('card_thing')
    e.call(cmd='select', ids=[], clear=True)
for tab in ['Вещи', 'Мир']:
    r = rects().get(f'tab:{tab}') or next((v for k, v in rects().items() if k.endswith(tab) and k.startswith('tab')), None)
    if r:
        e.click(centre(r), frames=6)
        look(f'tab_{tab}')

# ---------------------------------------------------------------- windows through the command search
WINDOWS = ['Настройки', 'Шпаргалка клавиш', 'Статистика карты', 'Что тяжёлое', 'Лимиты карты', 'Проблемы', 'История шагов', 'Справочник', 'Легенда значков', 'Мир: луна', 'Поиск вещей', 'Копии карты', 'О программе', 'Проект']
for w in WINDOWS:
    e.inp({'key_down': 'Control'}, {'key': 'K'}, {'key_up': 'Control'}, frames=6)
    e.settle(4)
    # in English the search is typed in English; what is typed is allowed only while the field shows it
    q = (EN_TEXT.get(w) or w) if EN else w
    e.inp({'text': q}, {'wait': 4}, frames=4)
    typed.add(q)
    look(f'palette_{w[:8]}')
    typed.discard(q)
    e.inp({'key': 'Enter'}, frames=8)
    e.settle(12)
    look(f'win_{w[:12]}')
    esc(2)
    e.settle(4)

for b in bad:
    print('  ', b)
menus = [w for w, n in seen if w.startswith('menu_')]
wins = [w for w, n in seen if w.startswith('win_')]
e.check(len(menus) == 5 and len([w for w in seen if w[0].startswith('mode')]) >= 9 and len(wins) == len(WINDOWS), f'{SIZE}: walked {len(seen)} places: {len(menus)} menus, the modes, {len(wins)} windows')
e.check(not [b for b in bad if b[1] == 'overlap'], f'{SIZE}: no lines over each other ({len([b for b in bad if b[1] == "overlap"])})')
e.check(not [b for b in bad if b[1] == 'cut'], f'{SIZE}: no text cut at the side of its box ({len([b for b in bad if b[1] == "cut"])})')
e.call(cmd='settings', set={'legend': legend0})
e.check(legend_on() == legend0, f'«Значки на карте» is left as it was before the run ({legend0})')
if EN:
    json.dump(russian, open(os.path.join(SHOTS, 'cyrillic.json'), 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    lines = sorted({s for v in russian.values() for s in v})
    for s in lines[:60]:
        print('   ru:', s[:120])
    e.check(not lines, f'{SIZE}: in English no painted text has Russian letters on the {len(seen)} places walked ({len(lines)} lines)')
sys.exit(1 if e.done() else 0)
