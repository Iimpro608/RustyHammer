"""Work modes through real input: «Всё», «Модели», «Блоки», «Земля», «Свет и мир», «Игровое», «Оптимизация».

- The switch on the top bar and Alt+1…Alt+7 change the mode; nothing on the top bar overlaps in any mode, in
  «Полный» and «Простой» (run with WF_WINDOW=1280x800 for the narrow window).
- The strip shows exactly the mode's tools; «Простой» shows fewer.
- In each mode a click on a thing of another kind selects nothing and a click on the mode's own kind selects it.
- A tool key of another mode does nothing, the mode's own key works, and so does its number key.
- A mode switch in the middle of a drag applies nothing: a model dragged and a wall being drawn stay as they were.
- The mode survives save → reopen of the map; a map opened with another map's tool in hand opens in its
  own mode with «Выбор».
- The command search finds a tool of another mode and switches there.
- A lesson step that needs another mode's tool switches there by itself.
- A box that caught only other kinds, and a click on another kind, say which mode picks them; the note's
  button goes there.
- A group with things of other kinds is selected whole, with a note; «Скрыть» hides all of it.
- Explicit navigation (the control port's select) goes to the things' mode, «Всё» for mixed kinds;
  «Выбрать всё вокруг» run in a mode stays with the mode's kind.
- The 2D view from above picks only the mode's kind (click and box), and a switch drops its drag.
- A terrain stroke cut by a switch stays as one finished undo step, things on the ground keep their
  footing; a block drag cut by a switch leaves the block and the history as they were.

usage: ux_modes.py [top]   (env WF_PORT, WF_SHOTS, WF_TAG; WF_WINDOW for the window size)
  top — only the top bar in every mode, both layouts (for narrow windows)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, png_size, new_map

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


def note_text():
    return (e.ui().get('mode_note') or {}).get('text') or ''


def undo_n():
    return e.call(cmd='status').get('undo') or 0


def box3d(a, b):
    lo = [min(a[0], b[0]), min(a[1], b[1])]
    hi = [max(a[0], b[0]), max(a[1], b[1])]
    e.inp({'key_down': 'Control'}, frames=1)
    e.drag(lo, hi, frames=14)
    e.inp({'key_up': 'Control'}, frames=4)


ONLY_TOP = len(sys.argv) > 1 and sys.argv[1] == 'top'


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
# on one clear patch of the map: the start camera is wherever the last check in this sandbox left it, and in
# other places rocks of the map or its blocks stand under the aims
e.call(cmd='camera', pos=[-13350, -480, 135], ang=[20, 90])
e.settle(10)
cam = e.call(cmd='status').get('camera') or {}
c0 = cam.get('pos') or [0, 0, 0]
X, Y = c0[0], c0[1] + 700
gz = ground(X, Y)
barrel = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']
M = e.call(cmd='place', model=barrel, pos=[X - 90, Y, gz], ground=True)['id']
mo = e.ent(M)['origin']
B = e.call(cmd='brush', op='box', lo=[X + 20, Y - 30, gz - 8], hi=[X + 110, Y + 30, gz + 96], material='DEV/DEV_MEASUREGENERIC01B').get('created')
L = e.call(cmd='place', **{'class': 'light'}, pos=[X - 30, Y - 150, gz + 60], ground=False)['id']
# the forest around the start camera would stand in front of what is clicked here
e.call(cmd='layers', hide=['trees', 'plants'])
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


def under_ui(p):
    """The editor's own word on whether the pointer at p is over a panel, a note or a bar rather than the scene."""
    e.inp({'move': p}, {'wait': 3}, frames=2)
    return bool(e.ui().get('over_ui'))


# what lies over the view differs with the window and the catalogue: step the camera back until every aim is clear
for _ in range(4):
    v = e.ui()['view_rect']
    if all(v[0] < p[0] < v[2] and v[1] < p[1] < v[3] and not under_ui(p) for p in (pm, pb, pl)):
        break
    CAM = {'pos': [CAM['pos'][0], CAM['pos'][1] - 250, CAM['pos'][2] + 90], 'ang': CAM['ang']}
    e.call(cmd='camera', **CAM)
    e.settle(20)
    pm, pb, pl = px([mo[0], mo[1], mo[2] + 18], [X + 65, Y - 30, gz + 50], [X - 30, Y - 150, gz + 60])
v = e.ui()['view_rect']
e.check(ONLY_TOP or not any(under_ui(p) for p in (pm, pb, pl)), f'no panel or note lies over the model, the block or the light ({pm}, {pb}, {pl})')
e.check(ONLY_TOP or all(v[0] < p[0] < v[2] and v[1] < p[1] < v[3] for p in (pm, pb, pl)), f'the model, the block and the light are in the view ({pm}, {pb}, {pl} in {v})')
e.shot('modes_scene')


def pick(at):
    clear()
    e.inp({'move': at}, {'wait': 3}, {'move': [at[0] + 1, at[1]]}, {'wait': 2}, {'click': 'left'}, frames=8)
    e.settle(4)
    return sel_ents(), sel_brushes()


WHAT = {'models': ('model',), 'blocks': ('block',), 'ground': (), 'world': ('light',), 'game': (), 'opt': ('model', 'block'), 'all': ('model', 'block', 'light')}

# ---------------------------------------------------------------- per mode: top bar, strip, picking
if ONLY_TOP:
    for simple in (False, True):
        lay = 'Простой' if simple else 'Полный'
        e.call(cmd='settings', set={'simple': simple})
        e.settle(8)
        for code in CODES:
            to_mode(code, 'key')
            e.settle(6)
            top_clean(f'{lay}, «{code}»', f'top_{code}_{"simple" if simple else "full"}')
    sys.exit(1 if e.done() else 0)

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
            e.check(u.get('tab') == 'opt' and e.mark('opt:answer') is not None and e.mark('opt:do:view.heavy') is not None and e.mark('opt:do:view.limits') is not None,
                    f'{lay}: «Оптимизация» opens its panel with the answer, «Что тяжёлое» and «Лимиты» ({u.get("tab")})')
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

# ---------------------------------------------------------------- a box or a click that found only other kinds says so
to_mode('blocks', 'key')
clear()
box3d([pl[0] - 22, pl[1] - 22], [pl[0] + 22, pl[1] + 22])
t = note_text()
e.check(not sel_ents() and not sel_brushes(), f'«Блоки»: a box over the light alone selects nothing ({sorted(sel_ents())})')
e.check('источники света' in t and '«Свет и мир»' in t, f'«Блоки»: the box says the light is picked in «Свет и мир» ({t})')
e.shot('box_other_kind')
g = e.mark('modenote:go')
if e.check(g is not None, 'the note has a button to that mode'):
    # the button takes a press only once the pointer has rested on it
    e.inp({'move': centre(g)}, frames=3)
    time.sleep(0.5)
    e.inp({'click': 'left'}, frames=8)
    e.check(until(lambda: mode() == 'world', 3), f'the note\'s button goes to «Свет и мир» ({mode()})')
to_mode('blocks', 'key')
ents, br = pick(pm)
t = note_text()
e.check(not ents and '«Модели»' in t, f'«Блоки»: a click on the model selects nothing and says «Модели» picks it ({sorted(ents)}, {t})')

# ---------------------------------------------------------------- a group of mixed kinds is one thing
to_mode('all', 'key')
e.call(cmd='group', ids=[M, L])
clear()
to_mode('models', 'key')
ents, _ = pick(pm)
t = note_text()
e.check(ents == {M, L}, f'«Модели»: a click on the model of a model-and-light group selects the whole group ({sorted(ents)})')
e.check('групп' in t and 'источники света' in t, f'the note says the group has a light in it too ({t})')
e.check(mode() == 'models', f'the mode stays «Модели» ({mode()})')
e.shot('group_whole')
e.key('h', frames=6)
e.settle(4)
hid = (e.ent(M) or {}).get('hidden'), (e.ent(L) or {}).get('hidden')
e.check(all(hid), f'«Скрыть» hides the whole group, the light too ({hid})')
e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
e.settle(4)
hid = (e.ent(M) or {}).get('hidden'), (e.ent(L) or {}).get('hidden')
e.check(not any(hid), f'Ctrl+Z shows both again ({hid})')
to_mode('all', 'key')
e.call(cmd='select', ids=[M])
e.settle(4)
to_mode('models', 'key')
e.settle(4)
ents = sel_ents()
e.check(ents == {M, L}, f'into «Модели» with the group selected: the group stays whole ({sorted(ents)})')
to_mode('blocks', 'key')
e.settle(4)
ents = sel_ents()
e.check(not ents, f'into «Блоки»: nothing of the group fits, it is let go ({sorted(ents)})')
e.call(cmd='group', ids=[M, L], ungroup=True)
clear()

# ---------------------------------------------------------------- explicit navigation goes to the things' mode
to_mode('models', 'key')
clear()
e.call(cmd='select', ids=[L])
e.check(until(lambda: mode() == 'world', 3), f'selecting the light from outside the view in «Модели» goes to «Свет и мир» ({mode()})')
t = note_text()
e.check(sel_ents() == {L} and t.startswith('Режим: Свет и мир'), f'the light is selected and the note says the mode ({sorted(sel_ents())}, {t})')
e.shot('nav_light')
rr = e.ui().get('rects') or {}
lb, sv = rr.get('light:bar'), rr.get('step:value')
e.check(lb is not None and sv is not None and not hits(lb, sv), f'«Свет и мир» with a thing selected: the step strip is clear of the light bar ({lb}, {sv})')
to_mode('blocks', 'key')
_, br = pick(pb)
e.call(cmd='select', ids=[L])
e.check(until(lambda: mode() == 'world', 3), f'«Блоки» with a block selected: selecting the light from outside goes to «Свет и мир» ({mode()})')
e.check(sel_ents() == {L} and sel_brushes() == 0, f'the block selected before is let go, only the light is selected (block was {br}; ents {sorted(sel_ents())}, blocks {sel_brushes()})')
to_mode('blocks', 'key')
e.call(cmd='select', ids=[M, L])
e.check(until(lambda: mode() == 'all', 3), f'a model and a light together go to «Всё» ({mode()})')
e.check({M, L} <= sel_ents(), f'both are selected ({sorted(sel_ents())})')
to_mode('models', 'key')
e.settle(4)
e.call(cmd='select', ids=[M])
e.settle(4)
e.call(cmd='run', name='sel.in_radius')
e.settle(6)
ents = sel_ents()
e.check(M in ents and L not in ents and mode() == 'models', f'«Выбрать всё вокруг» in «Модели» takes models only ({sorted(ents)}, {mode()})')
clear()

# ---------------------------------------------------------------- the 2D view picks only the mode's kind
to_mode('all', 'key')
e.call(cmd='select', ids=[M, L])
e.call(cmd='ui', views=['top'])
e.settle(10)
f = until(lambda: e.mark('ortho:fit:top'), 3)
if f:
    e.click(centre(f), frames=6)
e.settle(6)
clear()
u = e.ui()
tv = next((x for x in u.get('views') or [] if x.get('view') == 'top'), None)
tr = (u.get('rects') or {}).get('ortho:top')
if e.check(tv is not None and tr is not None, '2D: the view from above is open'):
    z = u.get('zoom') or 1.0

    def top_px(wx, wy):
        c = centre(tr)
        sc = tv['scale'] * z
        return [c[0] + (wx - tv['center'][0]) * sc, c[1] - (wy - tv['center'][1]) * sc]

    q_m, q_l = top_px(mo[0], mo[1]), top_px(X - 30, Y - 150)
    inside = all(tr[0] + 8 < q[0] < tr[2] - 8 and tr[1] + 8 < q[1] < tr[3] - 8 for q in (q_m, q_l))
    e.check(inside, f'2D: the model and the light are in the view ({q_m}, {q_l} in {tr})')
    to_mode('models', 'key')
    clear()
    e.click(q_l, frames=6)
    e.settle(4)
    t = note_text()
    e.check(L not in sel_ents() and '«Свет и мир»' in t, f'2D «Модели»: a click on the light selects nothing and says where it is picked ({sorted(sel_ents())}, {t})')
    clear()
    e.click(q_m, frames=6)
    e.settle(4)
    e.check(sel_ents() == {M}, f'2D «Модели»: a click on the model selects it ({sorted(sel_ents())})')
    clear()
    # from empty ground beside both to the other side, inside the view; the press stays clear of the model's box
    # (tens of pixels wide at this zoom), or the drag carries the model off instead of drawing a box
    lo2 = [max(min(q_m[0], q_l[0]) - 45, tr[0] + 3), max(min(q_m[1], q_l[1]) - 45, tr[1] + 3)]
    hi2 = [min(max(q_m[0], q_l[0]) + 45, tr[2] - 3), min(max(q_m[1], q_l[1]) + 45, tr[3] - 3)]
    e.drag(lo2, hi2, frames=12)
    e.settle(4)
    e.check(sel_ents() == {M}, f'2D «Модели»: a box over the model and the light takes the model only ({sorted(sel_ents())})')
    mb = e.ent(M)['origin']
    e.check(max(abs(mb[i] - mo[i]) for i in range(3)) < 0.5, f'2D: the box moved nothing ({mo} -> {mb})')
    e.shot('top_box_models')
    to_mode('blocks', 'key')
    clear()
    e.drag([q_l[0] - 18, q_l[1] - 18], [q_l[0] + 18, q_l[1] + 18], frames=10)
    e.settle(4)
    t = note_text()
    e.check(not sel_ents() and '«Свет и мир»' in t, f'2D «Блоки»: a box over the light alone selects nothing and says where it is picked ({sorted(sel_ents())}, {t})')
    # a switch in the middle of a 2D drag: the release moves nothing
    to_mode('models', 'key')
    clear()
    o0, u0 = e.ent(M)['origin'], undo_n()
    e.inp({'move': q_m}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [q_m[0] + 50, q_m[1] + 20], 'frames': 10}}, {'wait': 2}, frames=4)
    e.inp({'key_down': 'Alt'}, {'key': '3'}, {'key_up': 'Alt'}, {'wait': 3}, frames=4)
    e.inp({'drag': {'to': [q_m[0] + 70, q_m[1] + 30], 'frames': 6}}, {'release': 'left'}, frames=10)
    e.settle(8)
    o1 = e.ent(M)['origin']
    e.check(mode() == 'blocks' and max(abs(o1[i] - o0[i]) for i in range(3)) < 0.5 and undo_n() == u0, f'2D: a drag cut by Alt+3 moves nothing and leaves no step ({o0} -> {o1}, undo {u0} -> {undo_n()}, {mode()})')
    e.shot('top_drag_switch')
e.call(cmd='ui', views=[])
e.settle(6)
clear()

# ---------------------------------------------------------------- a terrain stroke cut by a switch is one finished step
to_mode('ground', 'key')
clear()
e.key('1', frames=6)
e.check(e.ui().get('tool_row') == 'tool.terrain', f'«Земля»: 1 takes «Лепить» ({e.ui().get("tool_row")})')
r = until(lambda: e.mark('terrain:brush:raise'), 3)
if r:
    e.click(centre(r), frames=6)
# where the model stands now: the footing is measured under it, not where it was placed
mo = e.ent(M)['origin']
SX, SY = mo[0] + 40, mo[1] - 60
h0 = ground(SX, SY)
gap0 = mo[2] - ground(mo[0], mo[1])
o0, u0 = e.ent(M)['origin'], undo_n()
sp = px([SX, SY, h0])[0]
e.inp({'move': sp}, {'wait': 3}, {'press': 'left'}, *[{'move': [sp[0] + 6 * (k % 5), sp[1] - 3 * (k % 3)]} for k in range(30)], frames=4)
e.inp({'key_down': 'Alt'}, {'key': '2'}, {'key_up': 'Alt'}, {'wait': 3}, frames=4)
e.inp(*[{'move': [sp[0] - 4 * (k % 4), sp[1] + 2 * (k % 3)]} for k in range(8)], {'release': 'left'}, frames=10)
e.settle(10)
h1 = ground(SX, SY)
mo1 = e.ent(M)['origin']
gap1 = mo1[2] - ground(mo[0], mo[1])
e.check(mode() == 'models' and tool() == 'Select', f'Alt+2 during a stroke switches to «Модели» and puts the brush down ({mode()}, {tool()})')
e.check(abs(h1 - h0) > 0.5, f'what was sculpted stays ({h0:.1f} -> {h1:.1f})')
e.check(undo_n() == u0 + 1, f'the stroke is one undo step ({u0} -> {undo_n()})')
e.check(abs(gap1 - gap0) < 2.0, f'the model next to it keeps its footing on the ground ({gap0:.1f} -> {gap1:.1f})')
e.shot('stroke_switch')
e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
e.settle(8)
h2, mo2 = ground(SX, SY), e.ent(M)['origin']
e.check(abs(h2 - h0) < 0.5 and abs(mo2[2] - o0[2]) < 0.5 and undo_n() == u0, f'one Ctrl+Z takes the whole stroke back ({h0:.1f} -> {h1:.1f} -> {h2:.1f}, model z {o0[2]:.1f} -> {mo2[2]:.1f}, undo {undo_n()})')

# ---------------------------------------------------------------- a block drag cut by a switch leaves nothing behind
to_mode('blocks', 'key')
_, br = pick(pb)
b0 = e.call(cmd='brush', op='info').get('bounds')
u0 = undo_n()
if e.check(br > 0, f'«Блоки»: the block is selected ({br})'):
    e.inp({'move': pb}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [pb[0] + 90, pb[1] + 10], 'frames': 12}}, {'wait': 2}, frames=4)
    e.inp({'key_down': 'Alt'}, {'key': '2'}, {'key_up': 'Alt'}, {'wait': 3}, frames=4)
    e.inp({'drag': {'to': [pb[0] + 120, pb[1] + 20], 'frames': 6}}, {'release': 'left'}, frames=10)
    e.settle(10)
    to_mode('blocks', 'key')
    _, br = pick(pb)
    b1 = e.call(cmd='brush', op='info').get('bounds')
    e.check(br > 0 and b1 == b0 and undo_n() == u0, f'the block stays where it was and no step is left ({b0} -> {b1}, undo {u0} -> {undo_n()})')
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
o0, u0 = e.ent(M)['origin'], undo_n()
e.inp({'move': pm}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [pm[0] + 160, pm[1] + 40], 'frames': 12}}, {'wait': 2}, frames=4)
e.inp({'key_down': 'Alt'}, {'key': '3'}, {'key_up': 'Alt'}, {'wait': 3}, frames=4)
e.inp({'drag': {'to': [pm[0] + 220, pm[1] + 60], 'frames': 6}}, {'release': 'left'}, frames=10)
e.settle(10)
o1 = e.ent(M)['origin']
e.check(mode() == 'blocks', f'Alt+3 during the drag switches to «Блоки» ({mode()})')
e.check(max(abs(o1[i] - o0[i]) for i in range(3)) < 0.5 and undo_n() == u0, f'the model dragged when the mode changed stays where it was, no step left ({o0} -> {o1}, undo {u0} -> {undo_n()})')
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
work = e.call(cmd='status').get('file')
new_map(e, 'modes_b')
e.settle(20)
if e.ui().get('tour') is not None:
    e.inp({'key': 'Escape'}, frames=6)
alt(3)
e.key('k', frames=6)
e.check(mode() == 'blocks' and tool() == 'Build', f'another map: «Блоки» with the walls in hand ({mode()}, {tool()})')
e.call(cmd='open', path=work, force=True)
e.wait_loaded()
e.settle(20)
e.check(until(lambda: mode() == 'ground', 10) and tool() == 'Select', f'the map opened with the walls in hand is in its own «Земля», «Выбор» in hand ({mode()}, {tool()})')
e.shot('reopened_other_tool')

# ---------------------------------------------------------------- a lesson step switches the mode itself
to_mode('all', 'key')
e.inp({'key': 'F1'}, frames=10)
b = until(lambda: e.mark('help:lessons'), 4)
if e.check(b is not None, '«Как пользоваться» has «Обучение»'):
    e.click(centre(b), frames=10)
p = until(lambda: e.mark('lesson:pick:build'), 4)
for _ in range(6):
    # a small window shows the picker's list partly: scroll it to the lesson
    if p is not None:
        break
    any_pick = next((v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('lesson:pick:')), None)
    if any_pick is None:
        break
    e.inp({'move': centre(any_pick)}, {'wait': 2}, {'wheel': -3}, frames=6)
    p = until(lambda: e.mark('lesson:pick:build'), 1)
e.shot('lesson_picker')
if e.check(p is not None, 'the build lesson is on the picker'):
    e.click(centre(p), frames=10)
ok = until(lambda: e.call(cmd='status').get('loaded') and (e.ui().get('lesson') or {}).get('id') == 'build', 120)
e.check(bool(ok), f'the build lesson runs ({e.ui().get("lesson")})')
e.settle(20)
alt(2)
e.check(mode() == 'models', f'the lesson map is put in «Модели» ({mode()})')
s = until(lambda: e.mark('lesson:skip'), 4)
if e.check(s is not None, 'the step card has «Пропустить»'):
    e.click(centre(s), frames=10)
e.settle(10)
e.check(until(lambda: mode() == 'blocks', 4), f'the step «Стена» switches to «Блоки» by itself ({mode()}, step {(e.ui().get("lesson") or {}).get("step")})')
e.shot('lesson_mode')
sys.exit(1 if e.done() else 0)
