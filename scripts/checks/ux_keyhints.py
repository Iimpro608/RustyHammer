"""Key caps on buttons, through real input.

Every button that shows a key cap reports it in the `ui` report (`key_caps`: the button's mark and the text).
For each cap on screen the check presses that key and clicks the button from the same starting state and
asserts both did the same (tool in hand, open row, mode, undo steps, things on the map, selection, finder,
windows, night, the minimap, the grid step, the camera). A cap whose button the check does not know how to
judge is a failure, so a new cap cannot go untested.

- «Всё», nothing selected: «Выбор», the group tiles, Undo/Redo, Save, Build, help, night, the minimap.
- The open «Вещи» row: its tools; with «Поставить» in hand R turns the model, so «Линейка» shows no cap and
  R does not take it.
- A model selected: the buttons over it, the card's chips, the step strip.
- «Модели» and «Блоки»: the number caps of the strip are 1…N in strip order, change with the mode and take
  that mode's tools; the list of modes shows Alt+1…Alt+7 and Alt+N switches to the N-th.
- The setting «Показывать клавиши на кнопках» off (clicked in the settings window): no caps at all; on again:
  they are back.

usage: ux_keyhints.py [look]   (env WF_PORT, WF_SHOTS, WF_TAG; WF_WINDOW for the window size)
  look — only the frames and the caps on them, for a narrow window
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

ONLY_LOOK = len(sys.argv) > 1 and sys.argv[1] == 'look'

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False, 'key_caps': True, 'float_bar': True})
e.settle(6)

NAMES = {'Del': 'Delete', 'Пробел': 'Space', 'Ins': 'Insert', 'PgUp': 'PageUp', 'PgDn': 'PageDown'}
MODS = {'Ctrl': 'Control', 'Shift': 'Shift', 'Alt': 'Alt'}


def press(text):
    *mods, k = text.split('+')
    steps = [{'key_down': MODS[m]} for m in mods] + [{'key': NAMES.get(k, k)}] + [{'key_up': MODS[m]} for m in reversed(mods)]
    e.inp(*steps, frames=6)


def caps():
    return e.ui().get('key_caps') or {}


def rect(mark):
    return (e.ui().get('rects') or {}).get(mark)


T = None  # the model the selection scenes work on


def state():
    u = e.ui()
    s = e.status()
    r = u.get('rects') or {}
    st = {
        'tool': u.get('tool'),
        'row': u.get('tool_row'),
        'mode': u.get('work_mode'),
        'group_row': next((n for n in sorted(r) if n.startswith('group:row:')), None),
        'help': u.get('help'),
        'settings': u.get('settings_open'),
        'minimap': (s.get('minimap') or {}).get('show'),
        'night': (s.get('env') or {}).get('night_choice'),
        'grid': (u.get('viewbar') or {}).get('step'),
        'undo': s.get('undo'),
        'redo': s.get('redo'),
        'unsaved': s.get('unsaved'),
        'things': (s.get('counts') or {}).get('point_entities'),
        'sel': s.get('selection_count'),
        'finder': bool(u.get('finder')),
        'build': any(n.startswith('build:mode:') for n in r),
        'cam': ((s.get('camera') or {}).get('pos')),
        # the by-points tools are commands, not tools in hand: what they draw is their state
        'points': shape_armed(),
    }
    if T is not None:
        t = e.ent(T)
        st['t_hidden'] = t and t.get('hidden')
        st['t_z'] = t and round(t['origin'][2], 1)
    return st


def shape_armed():
    r = e.try_call(cmd='shape', op='info') or {}
    return r.get('what') if r.get('armed') else None


# the strip's by-points tiles and what each starts to draw
WAYS = {'tool.cut': ('build.opening', 'tool.cutout', 'tool.hole', 'tool.shapecut', 'tool.modelcut')}
POINTS = {'build.fence_points': 'fence', 'ground.road_points': 'road', 'water.points': 'water', 'ground.flat_points': 'flat'}


def delta(a, b):
    d = {}
    for k in a:
        if k == 'cam':
            if a[k] and b[k] and max(abs(x - y) for x, y in zip(a[k], b[k])) > 2:
                d[k] = 'moved'
        elif isinstance(a[k], (int, float)) and not isinstance(a[k], bool) and isinstance(b.get(k), (int, float)):
            if a[k] != b[k]:
                d[k] = round(b[k] - a[k], 2)
        elif a[k] != b.get(k):
            d[k] = b.get(k)
    return d


def restore(s0, setup):
    for _ in range(6):
        s = state()
        d = delta(s0, s)
        d.pop('cam', None)
        # undoing leaves a redo step behind; that changes nothing on the map
        if s['undo'] == s0['undo'] and s['redo'] and (s0['redo'] or 0) < s['redo']:
            d.pop('redo', None)
        if not d:
            return True
        if s['build'] or s['finder']:
            e.key('Escape', frames=4)
        elif s['undo'] > s0['undo']:
            press('Ctrl+Z')
        elif s['undo'] < s0['undo']:
            press('Ctrl+Y')
        elif 'help' in d or 'settings' in d:
            e.call(cmd='ui', help=s0['help'], settings=s0['settings'])
        elif 'minimap' in d:
            e.call(cmd='minimap', show=s0['minimap'])
        elif 'night' in d:
            e.call(cmd='env', night=s0['night'])
        elif 'grid' in d:
            e.call(cmd='view', grid=s0['grid'])
        elif 'points' in d:
            e.call(cmd='shape', op='cancel')
        elif 't_hidden' in d:
            e.call(cmd='show', ids=[T])
        elif any(k in d for k in ('tool', 'row', 'group_row', 'mode')):
            e.key('Escape', frames=4)
            setup()
        else:
            setup()
        e.settle(4)
    s = state()
    return not {k: v for k, v in delta(s0, s).items() if k != 'cam' and not (k == 'redo' and s['undo'] == s0['undo'])}


def effect(mark, how, key, setup, undo=True):
    setup()
    e.settle(4)
    s0 = state()
    if how == 'key':
        press(key)
    else:
        r = rect(mark)
        if r is None:
            return None, s0
        e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=6)
    # an answer that takes a moment (saving, the camera flying to the selection) is waited for by the clock
    until(lambda: delta(s0, state()), 4)
    time.sleep(0.6)
    e.settle(4)
    d = delta(s0, state())
    # a save cannot be taken back: the next setup makes its own unsaved change
    if undo and not restore(s0, setup):
        e.check(False, f'{mark}: the state before could not be restored after the {how} ({delta(s0, state())})')
    return d, s0


def same_as_click(mark, key, setup, want=None, undo=True):
    """The key and a click on the button do the same from the same start; `want` — fields the effect must touch."""
    dc, _ = effect(mark, 'click', key, setup, undo)
    dk, _ = effect(mark, 'key', key, setup, undo)
    if dc is None:
        e.check(False, f'{mark}: the button is not on screen to click')
        return
    # a new step clears the redo list, so how much it drops depends on the trial before; it counts only where asked
    if 'redo' not in (want or []):
        dc.pop('redo', None)
        dk.pop('redo', None)
    ok = bool(dc) and dc == dk
    e.check(ok, f'{mark} [{key}]: the key does what the click does (click {dc}, key {dk})')
    if want:
        e.check(all(w in dk for w in want), f'{mark} [{key}]: the key changed {want} ({dk})')


def clear():
    e.inp({'key': 'Escape'}, frames=3)
    e.call(cmd='select', ids=[], clear=True)
    e.call(cmd='brush', op='clear')
    e.settle(3)
    u = e.ui()
    if u.get('tool') != 'Select':
        e.inp({'key': 'Escape'}, frames=3)
    if any(n.startswith('group:row:') for n in (e.ui().get('rects') or {})):
        e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)


def run_all(where, setup, known, skip=()):
    """Tests every cap on screen in this scene; `known` — mark prefix → fields its effect must touch."""
    setup()
    e.settle(6)
    c = caps()
    print(f'  {where}: {len(c)} caps: {c}')
    done = set()
    for mark, key in sorted(c.items()):
        if mark in skip or mark.startswith(tuple(s for s in skip if s.endswith(':'))):
            continue
        rule = next((v for p, v in known.items() if mark == p or (p.endswith('*') and mark.startswith(p[:-1]))), None)
        if rule is None:
            e.check(False, f'{where}: the cap on {mark} [{key}] is not judged by this check')
            continue
        # a tile reports its cap under its own mark and under the strip's mark: one press for both
        r = rect(mark)
        tag = (key, tuple(round(x) for x in r) if r else None)
        if tag in done:
            continue
        done.add(tag)
        same_as_click(mark, key, setup, rule)
    return c


# ---------------------------------------------------------------- the scene: a model near the camera
cam = e.call(cmd='status').get('camera') or {}
c0 = cam.get('pos') or [0, 0, 0]
X, Y = c0[0], c0[1] + 700
r = e.call(cmd='raycast', **{'from': [X, Y, 6000]}, dir=[0, 0, -1], ground=True)
gz = r['point'][2] if r.get('hit') else 0.0
barrel = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']
M = e.call(cmd='place', model=barrel, pos=[X, Y, gz], ground=True)['id']
e.call(cmd='layers', hide=['trees', 'plants'])
CAM = {'pos': [X, Y - 600, gz + 260], 'ang': [20, 90]}
e.call(cmd='camera', **CAM)
for note in ('foreign:ok',):
    nr = rect(note)
    if nr:
        e.click(centre(nr), frames=6)
clear()
e.settle(10)


def frame(name):
    e.settle(6)
    return e.shot(f'keys_{name}')


# ---------------------------------------------------------------- «Всё», nothing selected
def base():
    clear()
    e.call(cmd='camera', **CAM)


def with_history():
    base()
    # one step to undo and one to redo: the bottom tiles are lit
    s = e.status()
    if s.get('undo', 0) < 2:
        e.call(cmd='move', ids=[M], delta=[0, 0, 8])
        e.call(cmd='move', ids=[M], delta=[0, 0, -8])
    if e.status().get('redo', 0) < 1:
        press('Ctrl+Z')


def before_select():
    base()
    e.call(cmd='run', name='tool.move')
    e.settle(4)


def unsaved():
    base()
    e.call(cmd='move', ids=[M], delta=[0, 0, 4])
    e.settle(3)


with_history()
frame('all')
c = caps()
want = {'tool:Выбор': 'Q', 'tool:Вещи': '1', 'tool:Строить': '2', 'tool:Земля': '3', 'tool:Свет': '4', 'tool:Отменить': 'Ctrl+Z',
        'tool:Вернуть': 'Ctrl+Y', 'tool:Сохранить': 'Ctrl+S', 'tool:Собрать': 'F9', 'top:help': 'F1', 'tool:night': 'N', 'win:minimap': 'M'}
bad = {m: (k, c.get(m)) for m, k in want.items() if c.get(m) != k}
e.check(not bad, f'«Всё»: the strip and the top bar show their keys ({bad or "all as in the key table"})')
# keys too long for a corner of a small icon stay in its tooltip only
e.check('top:settings' not in c and 'win:history' not in c, f'«Всё»: no cramped caps on the small icons ({ {k: v for k, v in c.items() if k.startswith(("top:", "win:"))} })')

if not ONLY_LOOK:
    same_as_click('tool:Выбор', 'Q', before_select, ['tool'])
    for g, k in (('Вещи', '1'), ('Строить', '2'), ('Земля', '3'), ('Свет', '4')):
        same_as_click(f'tool:{g}', k, base, ['group_row'])
    same_as_click('tool:Отменить', 'Ctrl+Z', with_history, ['undo'])
    same_as_click('tool:Вернуть', 'Ctrl+Y', with_history, ['redo'])
    same_as_click('tool:Сохранить', 'Ctrl+S', unsaved, ['unsaved'], undo=False)
    same_as_click('tool:Собрать', 'F9', base, ['build'])
    same_as_click('top:help', 'F1', base, ['help'])
    same_as_click('tool:night', 'N', base, ['night'])
    same_as_click('win:minimap', 'M', base, ['minimap'])

# ---------------------------------------------------------------- the open «Вещи» row
def things_row():
    base()
    if rect('group:row:things') is None:
        g = rect('group:things')
        e.click(centre(g), frames=6)
    e.settle(4)


things_row()
frame('things_row')
c = caps()
row_want = {'tool:Стрелки': 'W', 'tool:Вращать': 'E', 'tool:Поставить': 'T', 'tool:Рассыпать': 'B', 'tool:Линейка': 'R', 'tool:Фигура': 'P'}
bad = {m: (k, c.get(m)) for m, k in row_want.items() if c.get(m) != k}
e.check(not bad, f'«Вещи» row: its tools show their keys ({bad or "as in the key table"})')
e.check('tool:Растения' not in c and 'tool:Стереть' not in c, 'a tool without a key shows no cap')
def row_with(other):
    """The row open with `other` in hand: opening a group takes its last tool, so the start is set by a click."""
    def setup():
        things_row()
        r = rect(other)
        if r:
            e.click(centre(r), frames=6)
        e.settle(4)
    return setup


if not ONLY_LOOK:
    for m, k in row_want.items():
        same_as_click(m, k, row_with('tool:Фигура' if m != 'tool:Фигура' else 'tool:Стрелки'), ['tool'])

# «Поставить» in hand keeps R for turning the model
things_row()
e.click(centre(rect('tool:Поставить')), frames=6)
e.settle(4)
c = caps()
e.check(e.ui().get('tool') != 'Select' and 'tool:Линейка' not in c, f'with «Поставить» in hand «Линейка» shows no cap ({c.get("tool:Линейка")})')
if not ONLY_LOOK:
    t0 = e.ui().get('tool')
    press('R')
    e.check(e.ui().get('tool') == t0, f'R with «Поставить» in hand does not take the ruler ({e.ui().get("tool")})')
frame('place_in_hand')
base()

# ---------------------------------------------------------------- a model selected
T = M


def selected():
    base()
    e.call(cmd='select', ids=[M])
    e.call(cmd='ui', panel='props')
    e.settle(6)


def lifted():
    selected()
    if e.ent(M)['origin'][2] < gz + 20:
        e.call(cmd='move', ids=[M], delta=[0, 0, 40])
        e.settle(3)


selected()
frame('selected')
c = caps()
print('  selected:', c)
sel_want = {'bar:tool.move': 'W', 'bar:tool.rotate': 'E', 'bar:sel.ground': 'End', 'bar:sel.duplicate': 'Ctrl+D', 'bar:sel.where': 'Shift+F', 'bar:sel.delete': 'Del',
            'card:Показать': 'F', 'card:На землю': 'End', 'card:Копия': 'Ctrl+D', 'card:Скрыть': 'H', 'card:Удалить': 'Del'}
bad = {m: (k, c.get(m)) for m, k in sel_want.items() if c.get(m) != k}
e.check(not bad, f'a model selected: the buttons over it and the card show their keys ({bad or "as in the key table"})')
if not ONLY_LOOK:
    run_all('selected', selected, {
        'bar:tool.*': ['tool'],
        'bar:sel.ground': ['t_z'], 'card:На землю': ['t_z'],
        'bar:sel.duplicate': ['things'], 'card:Копия': ['things'],
        'bar:sel.delete': ['things'], 'card:Удалить': ['things'],
        'bar:sel.where': ['finder'],
        'card:Показать': ['cam'],
        'card:Скрыть': ['t_hidden'],
    }, skip=('bar:sel.ground', 'card:На землю', 'step:smaller', 'step:bigger', 'tool:', 'win:', 'top:'))
    # the strip and the top bar were judged with nothing selected; the step from the middle of its range
    def mid_step():
        selected()
        e.call(cmd='view', grid=16)
        e.settle(3)
    same_as_click('step:smaller', '[', mid_step, ['grid'])
    same_as_click('step:bigger', ']', mid_step, ['grid'])
    # «На землю» needs the model off the ground to do anything
    same_as_click('bar:sel.ground', 'End', lifted, ['t_z'])
    same_as_click('card:На землю', 'End', lifted, ['t_z'])
    # the menu by the right button shows the same keys
    # the model stands where the map's own blocks may cover it and the gizmo sits on its foot: it is lifted
    # until the line from the camera meets it first, and the press goes to its middle
    mk = {}
    for lift, up in ((80, 12), (160, 12), (160, 20), (240, 12), (320, 12)):
        selected()
        z0 = e.ent(M)['origin'][2]
        e.call(cmd='move', ids=[M], delta=[0, 0, lift])
        e.settle(3)
        o = e.ent(M)['origin']
        aim = [o[0], o[1], o[2] + up]
        cp = (e.call(cmd='status').get('camera') or {}).get('pos') or CAM['pos']
        hit = e.call(cmd='raycast', **{'from': cp}, dir=[aim[i] - cp[i] for i in range(3)]) or {}
        if ((hit.get('entity') or {}).get('id')) == M:
            at = e.call(cmd='house', op='screen', pts=[aim])['px'][0]
            e.inp({'move': at}, {'wait': 3}, frames=2)
            if not e.ui().get('over_ui'):
                e.rclick(at)
                mk = e.ui().get('menu_keys') or {}
                if 'ctx:Удалить' in mk:
                    frame('menu')
            e.key('Escape', frames=4)
        e.call(cmd='move', ids=[M], delta=[0, 0, z0 - e.ent(M)['origin'][2]])
        e.settle(3)
        if 'ctx:Удалить' in mk:
            break
    e.check(mk.get('ctx:Удалить') == 'Del' and mk.get('ctx:Копия рядом') == 'Ctrl+D', f'the menu over the selection shows the same keys ({mk})')
T = None
base()

# ---------------------------------------------------------------- work modes: the number caps follow the mode
def to_mode(n):
    e.inp({'key_down': 'Alt'}, {'key': str(n)}, {'key_up': 'Alt'}, frames=6)
    e.settle(6)


def strip_caps():
    return {m[len('mode:tool:'):]: k for m, k in caps().items() if m.startswith('mode:tool:')}


seen = {}
for n, code in ((2, 'models'), (3, 'blocks')):
    base()
    to_mode(n)
    e.check(e.ui().get('work_mode') == code, f'Alt+{n} switches to «{code}» ({e.ui().get("work_mode")})')
    frame(f'mode_{code}')
    tools = e.ui().get('mode_tools') or []
    sc = strip_caps()
    seen[code] = sc
    want = {t: str(i + 1) for i, t in enumerate(tools[:9])}
    e.check(sc == want, f'«{code}»: the strip caps are 1…{len(want)} in strip order ({sc} vs {want})')
    e.check(not any(m in caps() for m in ('tool:Вещи', 'tool:Строить')), f'«{code}»: no group tiles and their number caps')
    if not ONLY_LOOK:
        def mode_base(code=code, n=n):
            base()
            if e.ui().get('work_mode') != code:
                to_mode(n)
        for t, k in want.items():
            dc, _ = effect(f'mode:tool:{t}', 'click', k, mode_base)
            dk, _ = effect(f'mode:tool:{t}', 'key', k, mode_base)
            # «Проём / вырез» is one tile for several ways: the row in hand is the way used last
            took = dk.get('row') == t or dk.get('row') in WAYS.get(t, ()) or (t in POINTS and dk.get('points') == POINTS[t])
            e.check(dc is not None and dk == dc and took, f'«{code}» [{k}]: the number takes «{t}» as the click does (click {dc}, key {dk})')
e.check(seen.get('models') != seen.get('blocks') and 'tool.move' in seen.get('models', {}) and 'tool.move' not in seen.get('blocks', {}),
        f'the number caps change with the mode (models {seen.get("models")}, blocks {seen.get("blocks")})')

# the list of modes shows Alt+N
base()
wm = rect('top:workmode')
e.click(centre(wm), frames=6)
mk = e.ui().get('menu_keys') or {}
codes = ['all', 'models', 'blocks', 'ground', 'world', 'game', 'opt']
want = {f'workmode:{c}': f'Alt+{i + 1}' for i, c in enumerate(codes)}
e.check(all(mk.get(k) == v for k, v in want.items()), f'the list of modes shows Alt+1…Alt+7 ({ {k: mk.get(k) for k in want} })')
frame('modes_menu')
e.key('Escape', frames=4)
to_mode(1)
e.check(e.ui().get('work_mode') == 'all', 'Alt+1 goes back to «Всё»')

# ---------------------------------------------------------------- a cap never claims a key that does something else
def sizes(*prefixes):
    r = e.ui().get('rects') or {}
    return {k: [round(v[2] - v[0], 1), round(v[3] - v[1], 1)] for k, v in r.items() if k.startswith(prefixes)}


BARS = ('bar:', 'card:', 'step:')
# the right button held over the view: the letters fly the camera, so no button shows one; nothing moves
selected()
c0, s0 = caps(), sizes(*BARS)
vr = e.ui().get('view_rect') or [80, 60, 900, 760]
e.inp({'move': [vr[0] + 60, vr[3] - 90]}, {'press': 'right'}, {'wait': 6}, frames=2)
held, s1 = caps(), sizes(*BARS)
frame('flying')
e.inp({'release': 'right'}, frames=4)
e.key('Escape', frames=4)
e.check(c0 and not held, f'right button held: no caps ({held})')
e.check(s0 and s0 == s1, f'right button held: the bars over the selection and the card keep every button size ({ {k: (s0.get(k), s1.get(k)) for k in set(s0) | set(s1) if s0.get(k) != s1.get(k)} })')

# typing in the catalogue search: the keys type, no cap
selected()
press('Ctrl+F')
e.settle(6)
u = e.ui()
typing_caps = caps()
e.check(u.get('typing') is True and not typing_caps, f'typing in a text field: no caps (typing {u.get("typing")}, {typing_caps})')
e.key('Escape', frames=4)
e.key('Escape', frames=4)
base()
e.settle(4)
e.check(bool(caps()), 'out of the field, the caps are back')

# a block selected: [ and ] grow the building there, so the step strip shows no key but keeps its width
selected()
# under a step of 8 blocks keep a coarser one and the strip rightly names it, so both are judged at 16
e.call(cmd='view', grid=16)
e.settle(3)
st0 = sizes('step:')
e.call(cmd='select', ids=[], clear=True)
e.call(cmd='brush', op='select', brush=7387)
e.settle(6)
st1, c = sizes('step:'), caps()
if e.check(bool(st1) and (e.call(cmd='brush', op='info').get('selected') or 0) > 0, f'a block selected, the step strip is up ({st1})'):
    e.check('step:smaller' not in c and 'step:bigger' not in c, f'a block selected: no [ ] caps ({ {k: v for k, v in c.items() if k.startswith("step:")} })')
    same = {k: (st0.get(k), st1.get(k)) for k in ('step:smaller', 'step:bigger', 'step:strip') if st0.get(k) != st1.get(k)}
    e.check(not same, f'a block selected: the step strip keeps its size ({same})')
    frame('block_step')
e.call(cmd='brush', op='clear')

# a pinned tool with nothing to work on is dimmed and has no cap; with a selection it shows its key (one letter:
# a longer key does not fit the corner of a short strip tile)
e.call(cmd='settings', set={'simple': True, 'pinned': []})
base()
e.settle(6)
plain = {k for k in (e.ui().get('rects') or {}) if k.startswith('tool:')}
e.call(cmd='settings', set={'simple': True, 'pinned': ['sel.focus']})
e.settle(6)
pinned = [k for k in (e.ui().get('rects') or {}) if k.startswith('tool:') and k not in plain]
e.check(len(pinned) == 1, f'the pinned tile is on the strip ({pinned})')
c = caps()
empty_caps = {k: c.get(k) for k in pinned if c.get(k)}
selected()
c = caps()
sel_caps = {k: c.get(k) for k in pinned if c.get(k)}
e.check(not empty_caps and 'F' in sel_caps.values(), f'pinned «Показать выбранное»: no cap with nothing selected ({empty_caps}), F with a selection ({sel_caps})')
frame('pinned_simple')
e.call(cmd='settings', set={'simple': False, 'pinned': []})
base()

# ---------------------------------------------------------------- the setting
def settings_row():
    e.call(cmd='ui', settings=True)
    e.settle(6)
    # the switch lives on the «Подсказки и обучение» page
    s = rect('settings:section:hints')
    if s:
        e.click(centre(s), frames=6)
    # a mark is reported scrolled out of sight too: wheel until the row is inside the scrolled part
    def seen():
        r, win = rect('settings:key_caps'), rect('settings:scroll')
        return r if r and win and r[1] >= win[1] and r[3] <= win[3] else None
    r = seen()
    for _ in range(30):
        if r is not None:
            break
        win = rect('settings:scroll')
        e.inp({'move': centre(win) if win else [640, 400]}, {'wheel': -3}, frames=3)
        e.settle(2)
        r = seen()
    return r


selected()
r = settings_row()
if e.check(r is not None, 'the setting «Показывать клавиши на кнопках» is in the settings window'):
    e.click(centre(r), frames=6)
    e.settle(6)
    s = e.call(cmd='settings')
    on = (s.get('settings') or s).get('key_caps')
    e.check(on is False, f'a click switches the setting off ({on})')
    frame('setting_off')
    e.call(cmd='ui', settings=False)
    e.settle(6)
    c = caps()
    e.check(not c, f'with the setting off no button shows a cap ({c})')
    # the menus keep their keys, as menus do
    things_row()
    e.check(not caps(), f'with the setting off the «Вещи» row shows no caps ({caps()})')
    r = settings_row()
    e.click(centre(r), frames=6)
    e.call(cmd='ui', settings=False)
    selected()
    c = caps()
    e.check(c.get('bar:sel.delete') == 'Del' and c.get('card:Удалить') == 'Del', f'on again, the caps are back ({c})')

e.call(cmd='layers', show=['trees', 'plants'])
sys.exit(1 if e.done() else 0)
