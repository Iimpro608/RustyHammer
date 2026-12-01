"""Work modes through real input: «Всё», «Модели», «Блоки», «Земля», «Свет и мир», «Игровое», «Оптимизация».

- The switch on the top bar and Alt+1…Alt+7 change the mode; nothing on the top bar overlaps in any mode, in
  «Полный» and «Простой» (run with WF_WINDOW=1280x800 for the narrow window).
- The strip shows exactly the mode's tools; «Простой» shows fewer.
- In each mode a click on a thing of another kind selects nothing and a click on the mode's own kind selects it.
- A tool key of another mode does nothing, the mode's own key works, and so does its number key.
- A mode switch in the middle of a drag applies nothing: a model dragged and a wall being drawn stay as they were.
- The mode survives save → reopen of the map.
- The command search finds a tool of another mode and switches there.
- A lesson step that needs another mode's tool switches there by itself.

usage: ux_modes.py   (env WF_PORT, WF_SHOTS, WF_TAG; WF_WINDOW for the window size)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, png_size

e = Ed()
e.wait_loaded()
e.settle(20)

CODES = ['all', 'models', 'blocks', 'ground', 'world', 'game', 'opt']


def mode():
    return e.ui().get('work_mode')


def tool():
    return e.ui().get('tool')


def alt(n):
    e.inp({'key_down': 'Alt'}, {'key': str(n)}, {'key_up': 'Alt'}, frames=6)
    e.settle(4)


def to_mode(code, how='click'):
    if how == 'key':
        alt(CODES.index(code) + 1)
    else:
        r = until(lambda: e.mark('top:workmode'), 3)
        if e.check(r is not None, 'the mode switch is on the top bar'):
            e.click(centre(r), frames=6)
        it = until(lambda: e.mark(f'workmode:{code}'), 3)
        if e.check(it is not None, f'«{code}» is in the list of modes'):
            e.click(centre(it), frames=8)
    e.check(until(lambda: mode() == code, 3), f'the mode is «{code}» now ({mode()}, by {how})')


def hits(a, b):
    return a[0] < b[2] - 0.5 and b[0] < a[2] - 0.5 and a[1] < b[3] - 0.5 and b[1] < a[3] - 0.5


def scale():
    try:
        return float(os.environ.get('WF_TAG', '').rsplit('_', 1)[-1])
    except ValueError:
        return 1.0


K = scale()


def top_clean(what, name):
    u = e.ui()
    r = u.get('rects', {})
    em = r.get('top:emblem')
    if not e.check(em is not None, f'{what}: the top bar is there'):
        return
    bottom = em[3] + 12
    keep = lambda n: (n.startswith(('top:', 'menu:', 'vt:')) or n in ('mode', 'tool:night')) and n != 'top:menus'
    m = {n: v for n, v in r.items() if keep(n) and (v[1] + v[3]) / 2 < bottom}
    width = png_size(e.shot(name))[0] / K
    names = sorted(m)
    bad = [(a, b) for i, a in enumerate(names) for b in names[i + 1:] if hits(m[a], m[b])]
    e.check(not bad, f'{what}: nothing on the top bar overlaps ({bad[:3]})')
    out = [n for n in names if m[n][0] < -0.5 or m[n][2] > width + 0.5]
    e.check(not out, f'{what}: all of the top bar is inside the window 0..{width:.0f} ({out})')
    w, sw = m.get('top:workmode'), m.get('mode')
    e.check(w is not None and sw is not None and w[0] >= sw[2] - 0.5, f'{what}: the work mode switch follows «Простой/Полный»')


def sel_ents():
    return set(e.call(cmd='status').get('selection') or [])


def sel_brushes():
    return e.call(cmd='brush', op='info').get('selected') or 0


def clear():
    e.inp({'key': 'Escape'}, frames=3)
    e.call(cmd='select', ids=[], clear=True)
    e.call(cmd='brush', op='clear')
    e.settle(4)


def px(*pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def ground(x, y):
    r = e.call(cmd='raycast', **{'from': [x, y, 6000]}, dir=[0, 0, -1], ground=True)
    return r['point'][2] if r.get('hit') else 0.0


# ---------------------------------------------------------------- a model, a block and a light to click on
cam = e.call(cmd='status').get('camera') or {}
c0 = cam.get('pos') or [0, 0, 0]
X, Y = c0[0], c0[1] + 700
gz = ground(X, Y)
barrel = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']
M = e.call(cmd='place', model=barrel, pos=[X - 90, Y, gz], ground=True)['id']
mo = e.ent(M)['origin']
B = e.call(cmd='brush', op='box', lo=[X + 20, Y - 30, gz - 8], hi=[X + 110, Y + 30, gz + 96], material='DEV/DEV_MEASUREGENERIC01B').get('created')
L = e.call(cmd='place', **{'class': 'light'}, pos=[X - 30, Y - 150, gz + 60], ground=False)['id']
clear()
CAM = {'pos': [X, Y - 760, gz + 300], 'ang': [20, 90]}
e.call(cmd='camera', **CAM)
e.settle(20)
pm, pb, pl = px([mo[0], mo[1], mo[2] + 18], [X + 65, Y - 30, gz + 50], [X - 30, Y - 150, gz + 60])
# notes over the view would take the clicks
for note in ('foreign:ok',):
    r = (e.ui().get('rects') or {}).get(note)
    if r:
        e.click(centre(r), frames=6)
v = e.ui()['view_rect']
e.check(all(v[0] < p[0] < v[2] and v[1] < p[1] < v[3] for p in (pm, pb, pl)), f'the model, the block and the light are in the view ({pm}, {pb}, {pl} in {v})')
e.shot('modes_scene')


def pick(at):
    clear()
    e.inp({'move': at}, {'wait': 3}, {'move': [at[0] + 1, at[1]]}, {'wait': 2}, {'click': 'left'}, frames=8)
    e.settle(4)
    return sel_ents(), sel_brushes()


WHAT = {'models': ('model',), 'blocks': ('block',), 'ground': (), 'world': ('light',), 'game': (), 'opt': ('model', 'block'), 'all': ('model', 'block', 'light')}

# ---------------------------------------------------------------- per mode: top bar, strip, picking
for simple in (False, True):
    lay = 'Простой' if simple else 'Полный'
    e.call(cmd='settings', set={'simple': simple})
    e.settle(8)
    counts = {}
    for code in CODES:
        to_mode(code, 'click' if code in ('models', 'opt') else 'key')
        e.settle(6)
        top_clean(f'{lay}, «{code}»', f'mode_{code}_{"simple" if simple else "full"}')
        u = e.ui()
        rects = u.get('rects', {})
        want = u.get('mode_tools') or []
        shown = sorted(k.split(':', 2)[2] for k in rects if k.startswith('mode:tool:'))
        if code == 'all':
            e.check(not shown and any(k.startswith('group:') for k in rects), f'{lay}, «Всё»: the strip has the groups, no mode tiles')
        else:
            e.check(shown == sorted(want), f'{lay}, «{code}»: the strip shows exactly its tools ({shown} vs {sorted(want)})')
            e.check(not any(k.startswith('group:') and not k.startswith('group:row') for k in rects), f'{lay}, «{code}»: no group tiles of other modes')
        counts[code] = len(want)
        if code == 'opt':
            e.check(u.get('tab') == 'opt' and e.mark('opt:heavy') is not None and e.mark('opt:limits') is not None, f'{lay}: «Оптимизация» opens its panel with «Что тяжёлое» and «Лимиты» ({u.get("tab")})')
        if not simple:
            ents, br = pick(pm)
            e.check((M in ents) == ('model' in WHAT[code]) and (not br or 'block' in WHAT[code]), f'«{code}»: a click on the model {"selects it" if "model" in WHAT[code] else "selects nothing"} ({sorted(ents)}, blocks {br})')
            ents, br = pick(pb)
            e.check((br > 0) == ('block' in WHAT[code]) and (not ents or 'model' in WHAT[code] or 'light' in WHAT[code]), f'«{code}»: a click on the block {"selects it" if "block" in WHAT[code] else "selects nothing"} (blocks {br}, ents {sorted(ents)})')
            ents, br = pick(pl)
            e.check((L in ents) == ('light' in WHAT[code]), f'«{code}»: a click on the light {"selects it" if "light" in WHAT[code] else "selects nothing"} ({sorted(ents)})')
    if simple:
        e.check(SIMPLE_FULL['models'] > counts['models'] or SIMPLE_FULL['blocks'] > counts['blocks'], f'«Простой» shows fewer tools in a mode ({counts} vs {SIMPLE_FULL})')
    SIMPLE_FULL = counts
e.call(cmd='settings', set={'simple': False})
e.settle(6)

# ---------------------------------------------------------------- the box: only the mode's kind
to_mode('blocks', 'key')
clear()
a, b = px([X - 160, Y - 120, gz], [X + 160, Y + 120, gz + 100])
lo = [min(a[0], b[0]) - 20, min(a[1], b[1]) - 60]
hi = [max(a[0], b[0]) + 20, max(a[1], b[1]) + 20]
e.inp({'key_down': 'Control'}, frames=1)
e.drag(lo, hi, frames=14)
e.inp({'key_up': 'Control'}, frames=4)
ents = sel_ents()
e.check(M not in ents and L not in ents, f'«Блоки»: a box over all three takes no model or light ({sorted(ents)}, blocks {sel_brushes()})')
clear()

# ---------------------------------------------------------------- keys of the mode and of other modes
to_mode('models', 'key')
clear()
t0 = tool()
e.key('k', frames=6)
e.check(tool() == t0, f'«Модели»: K (walls, a «Блоки» tool) does nothing ({t0} -> {tool()})')
e.key('t', frames=6)
e.check((tool() or '').startswith('Place'), f'«Модели»: T takes «Поставить» ({tool()})')
e.key('Escape', frames=4)
e.key('1', frames=6)
first = (e.ui().get('mode_tools') or [None])[0]
e.check(e.ui().get('tool_row') == first, f'«Модели»: 1 takes the first tool of the strip ({e.ui().get("tool_row")} vs {first})')
e.key('Escape', frames=4)
to_mode('blocks', 'key')
e.key('t', frames=6)
e.check(not (tool() or '').startswith('Place'), f'«Блоки»: T (a «Модели» tool) does nothing ({tool()})')
e.key('k', frames=6)
e.check(tool() == 'Build', f'«Блоки»: K takes the walls ({tool()})')
e.key('Escape', frames=4)
e.key('Escape', frames=4)
clear()
h = e.ui().get('hint') or ''
e.check('Блоки' in h and '1 ' in h, f'«Блоки» with nothing in hand: the hint line lists its number keys ({h})')

# ---------------------------------------------------------------- a switch in the middle of a drag applies nothing
to_mode('models', 'key')
clear()
o0 = e.ent(M)['origin']
e.inp({'move': pm}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [pm[0] + 160, pm[1] + 40], 'frames': 12}}, {'wait': 2}, frames=4)
e.inp({'key_down': 'Alt'}, {'key': '3'}, {'key_up': 'Alt'}, {'wait': 3}, frames=4)
e.inp({'drag': {'to': [pm[0] + 220, pm[1] + 60], 'frames': 6}}, {'release': 'left'}, frames=10)
e.settle(10)
o1 = e.ent(M)['origin']
e.check(mode() == 'blocks', f'Alt+3 during the drag switches to «Блоки» ({mode()})')
e.check(max(abs(o1[i] - o0[i]) for i in range(3)) < 0.5, f'the model dragged when the mode changed stays where it was ({o0} -> {o1})')
e.shot('drag_switch_model')
n0 = len(e.call(cmd='house', op='info')['parts'])
e.key('k', frames=6)
a, b = px([X - 300, Y + 200, gz], [X + 100, Y + 200, gz])
e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 2}, frames=4)
e.inp({'key_down': 'Alt'}, {'key': '2'}, {'key_up': 'Alt'}, {'wait': 3}, frames=4)
e.inp({'release': 'left'}, frames=10)
e.settle(10)
e.inp({'key_down': 'Alt'}, {'key': '3'}, {'key_up': 'Alt'}, {'wait': 3}, frames=6)
e.settle(6)
i = e.call(cmd='house', op='info')
e.check(len(i['parts']) == n0 and not i.get('drawing'), f'a wall half drawn when the mode changed is not built, now or later ({n0} -> {len(i["parts"])}, drawing {i.get("drawing")})')
e.check(tool() == 'Select', f'the switch puts the tool down ({tool()})')

# ---------------------------------------------------------------- the selection keeps only what fits
to_mode('all', 'key')
e.call(cmd='select', ids=[M, L])
e.settle(4)
to_mode('models', 'key')
e.settle(4)
ents = sel_ents()
e.check(M in ents and L not in ents, f'into «Модели»: the model stays selected, the light does not ({sorted(ents)})')

# ---------------------------------------------------------------- the command search switches the mode
clear()
e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=8)
until(lambda: e.ui().get('palette') is not None, 3)
e.inp({'text': 'стены комнаты'}, frames=8)
e.settle(6)
e.shot('palette_other_mode')
e.inp({'key': 'Enter'}, frames=10)
e.settle(8)
e.check(until(lambda: mode() == 'blocks', 3) and tool() == 'Build', f'the command search takes the walls and switches to «Блоки» ({mode()}, {tool()})')
e.key('Escape', frames=4)

# ---------------------------------------------------------------- the old way in: «Что тяжёлое» from «Всё»
to_mode('all', 'key')
e.call(cmd='run', name='view.limits')
e.settle(8)
e.check(mode() == 'all', f'«Лимиты» from the command still opens in «Всё» without switching ({mode()})')
e.inp({'key': 'Escape'}, frames=4)

# ---------------------------------------------------------------- the mode survives save and reopen
to_mode('ground', 'key')
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
until(lambda: not e.call(cmd='status').get('unsaved'), 20)
e.call(cmd='open', force=True)
e.wait_loaded()
e.settle(20)
e.check(until(lambda: mode() == 'ground', 10), f'after save and reopen the map is in «Земля» again ({mode()})')
e.shot('reopened')

# ---------------------------------------------------------------- a lesson step switches the mode itself
to_mode('all', 'key')
e.inp({'key': 'F1'}, frames=10)
b = until(lambda: e.mark('help:lessons'), 4)
if e.check(b is not None, '«Как пользоваться» has «Обучение»'):
    e.click(centre(b), frames=10)
p = until(lambda: e.mark('lesson:pick:house'), 4)
for _ in range(6):
    # a small window shows the picker's list partly: scroll it to the lesson
    if p is not None:
        break
    any_pick = next((v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('lesson:pick:')), None)
    if any_pick is None:
        break
    e.inp({'move': centre(any_pick)}, {'wait': 2}, {'wheel': -3}, frames=6)
    p = until(lambda: e.mark('lesson:pick:house'), 1)
e.shot('lesson_picker')
if e.check(p is not None, 'the house lesson is on the picker'):
    e.click(centre(p), frames=10)
ok = until(lambda: e.call(cmd='status').get('loaded') and (e.ui().get('lesson') or {}).get('id') == 'house', 120)
e.check(bool(ok), f'the house lesson runs ({e.ui().get("lesson")})')
e.settle(20)
if e.ui().get('tour') is not None:
    e.inp({'key': 'Escape'}, frames=6)
alt(2)
e.check(mode() == 'models', f'the lesson map is put in «Модели» ({mode()})')
s = until(lambda: e.mark('lesson:skip'), 4)
if e.check(s is not None, 'the step card has «Пропустить»'):
    e.click(centre(s), frames=10)
e.settle(10)
e.check(until(lambda: mode() == 'blocks', 4), f'the step «Комната» switches to «Блоки» by itself ({mode()}, step {(e.ui().get("lesson") or {}).get("step")})')
e.shot('lesson_mode')
sys.exit(1 if e.done() else 0)
