"""Every surface a newcomer opens, at a large interface, by real input: nothing runs out of the window, no text
is cut or lies over other text, and a press on a control lands on that control.

Walks the top bar menus, the mode menu and each mode's strip, every tool of «Всё» with its card and bars, the
cards of a thing, a light, a block, an area and a mechanism, the windows of the command search (the build window,
dialogs, «Править вместе», a thing's history among them), a lesson card, a toast, the hints at the pointer near
the edges of the view, and on a new map «С чего начать».

For each surface:
- every named control (`ui` → `rects`) lies inside the window, or a scrolling column brings it there;
- every window, popup and floating bar (`ui` → `areas`) lies inside the window;
- the text audit (`ui` → `texts`) finds no text cut at its box, none over other text, none past the window;
- the pointer on a control's centre: what a press would land on (`ui` → `hit`) is that control.
A line `ROW <surface> …` gives the numbers; the last line `TABLE` all of them as JSON.

usage: scale_walk.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_SCALE, WF_WINDOW; on a sandbox's map)
"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, new_map, until

START = len(sys.argv) > 1 and sys.argv[1] == 'start'
e = Ed()
# a call the editor never answers fails the walk instead of hanging it
e.sock.settimeout(120)
if START:
    until(lambda: (e.ui() or {}).get('screen') == 'start', 60)
    e.settle(20)
else:
    e.wait_loaded()
    e.settle(20)
    e.call(cmd='settings', set={'simple': False})
    e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
    e.settle(10)
SIZE = os.environ.get('WF_WINDOW', '1600x900')
TAG = f"{os.environ.get('WF_SCALE', '1.0')}x{SIZE}"
ONLY = set(filter(None, os.environ.get('WALK_ONLY', '').split(',')))
# WALK_PART=tools: the menus, the modes and every tool; rest: the menus, the modes, cards, windows and the rest
PART = sys.argv[1] if len(sys.argv) > 1 and sys.argv[1] in ('tools', 'rest') else os.environ.get('WALK_PART', '')
rows = []


def win():
    u = e.ui()
    w = u.get('window_size')
    if w:
        return w[0], w[1]
    pw, ph = (int(x) for x in SIZE.split('x'))
    f = float(os.environ.get('WF_SCALE') or 1.0)
    return pw / f, ph / f


W, H = win()
Z = e.ui().get('zoom') or 1.0
print(f'window {W:.0f}x{H:.0f} (logical) at {SIZE}, zoom {e.ui().get("zoom")}', flush=True)


def rects():
    return e.ui().get('rects') or {}


def inside(r, slack=1.0):
    return r[0] >= -slack and r[1] >= -slack and r[2] <= W + slack and r[3] <= H + slack


def esc(n=2):
    for _ in range(n):
        e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)


def area(r):
    return max(0.0, r[2] - r[0]) * max(0.0, r[3] - r[1])


def grow(r, d):
    return [r[0] - d, r[1] - d, r[2] + d, r[3] + d]


def within(a, b):
    return b[0] <= a[0] and b[1] <= a[1] and a[2] <= b[2] and a[3] <= b[3]


# containers and painted labels: a press there has no single control to land on
SKIP = ('win:', 'panel', 'scroll', 'page', 'strip', 'view', 'hint', 'label', 'warn', 'note', 'toast', 'tag', 'said',
        'list', 'card', 'title', 'offer', 'frame', 'menu_area', 'speed', 'ghost')


def pressable(n, r):
    w, h = r[2] - r[0], r[3] - r[1]
    return 6 <= w <= 520 and 6 <= h <= 140 and not any(s in n for s in SKIP)


def wheel_to(name, shown):
    """A column taller than the window scrolls: the wheel over its shown part, in the control's own column,
    brings `name` into the window."""
    r = rects().get(name)
    if not r:
        return False
    for _ in range(12):
        r = rects().get(name)
        if not r:
            return False
        if inside(r):
            return True
        # past the bottom the wheel goes down, above the top up, over the control's shown neighbour of the same
        # list (below a scrolled menu lies the 3D view, below a panel the status line)
        down = r[3] > H
        # only a neighbour a press reaches is in the shown part of the list; one past it lies under the view
        kin = kin_of(name, r)
        kin = sorted(kin, key=lambda v: -v[3] if down else v[1])[:4]
        kin = [v for v in kin if lands(v)]
        if kin:
            n = max(kin, key=lambda v: v[3]) if down else min(kin, key=lambda v: v[1])
            x, y = (n[0] + n[2]) / 2, (n[1] + n[3]) / 2
        else:
            x = min(max((r[0] + r[2]) / 2, 2), W - 2)
            y = min(max(r[1] - 16, 40), H - 30) if down else min(max(r[3] + 16, 40), H - 30)
        e.inp({'move': [x, y]}, {'wait': 2}, {'wheel': -2 if down else 2}, frames=4)
    return False


def kin_of(name, r, rs=None):
    """Shown controls of the same list as `name`: the same name up to its last part, a number if its is one
    (the tiles of the catalogue, not its header rows), and the same column."""
    pre, last = name.rsplit(':', 1) if ':' in name else ('', name)
    rs = rs or rects()
    return [v for k, v in rs.items() if k != name and k.startswith(pre + ':') and (k.rsplit(':', 1)[1].isdigit() == last.isdigit())
            and inside(v) and v[3] - v[1] < 160 and min(v[2], r[2]) - max(v[0], r[0]) > 0.5 * min(v[2] - v[0], r[2] - r[0])]


def lands(m):
    """A press at the control's centre reaches a widget on it (not the 3D view, not what lies over it)."""
    h = hit_at(centre(m))
    return h is not None and hit_ok(m, h, [])


def scroll_into_sight(name, h0):
    """A control laid out past the visible part of its scrolling column keeps its mark there, under whatever is
    painted over that place: the wheel over a shown neighbour brings it up (or down), as a user would, and the
    press is tried again."""
    for _ in range(8):
        r = rects().get(name)
        if not r:
            return False, h0
        kin = [v for v in kin_of(name, r) if lands(v)]
        if not kin:
            return False, h0
        n = min(kin, key=lambda v: abs(centre(v)[1] - centre(r)[1]))
        down = centre(r)[1] > centre(n)[1]
        e.inp({'move': centre(n)}, {'wait': 2}, {'wheel': -1 if down else 1}, frames=4)
        r = rects().get(name)
        if r and inside(r):
            h, u2 = hit_at(centre(r), True)
            if hit_ok(r, h, u2.get('areas') or []):
                return True, h
            h0 = h
    return False, h0


def hit_at(p, full=False):
    e.inp({'move': p}, {'wait': 2}, frames=2)
    u = e.ui()
    h = (u.get('hit') or {}).get('click')
    return (h, u) if full else h


def overlap(a, b):
    return max(0.0, min(a[2], b[2]) - max(a[0], b[0])) * max(0.0, min(a[3], b[3]) - max(a[1], b[1]))


def hit_ok(m, h, areas):
    """The press lands on the control: the widget that takes it lies on the mark, or the mark on it. Nothing
    pressable there, or only the window or panel the mark is painted in (a label), is no wrong press."""
    if h is None:
        return True
    z = Z
    if any(within(h, grow(a['rect'], 2)) and within(a['rect'], grow(h, 2)) for a in areas):
        return True
    if within(h, grow(m, 3 * z)) or (within(m, grow(h, 3 * z)) and area(h) <= 6 * max(area(m), 1.0)):
        return True
    # a row whose button runs wider than its painted part
    return overlap(m, h) >= 0.6 * min(area(m), area(h))


def audit(where, before=None, areas_before=None, scroll_area=None, hits=True, names=None, cap=25):
    """One surface: controls and areas inside the window, the text audit clean, presses landing."""
    if ONLY and not any(o in where for o in ONLY):
        return
    e.settle(4)
    time.sleep(0.15)
    u = e.ui()
    rs = u.get('rects') or {}
    if names is None:
        names = [k for k in rs if before is None or k not in before or rs[k] != before[k]]
    names = [n for n in names if n in rs and rs[n][2] - rs[n][0] >= 1 and rs[n][3] - rs[n][1] >= 1]
    # what lies under a control's centre before anything is scrolled; only controls the surface brought (a
    # control under an open menu is rightly covered by it)
    t = u.get('texts') or {}
    cut, over, off = t.get('cut') or [], t.get('overlap') or [], t.get('offscreen') or []
    ab = {a['id'] for a in (areas_before or [])}
    areas_now = u.get('areas') or []
    ars = [a for a in areas_now if a['id'] not in ab]
    a_out = [(a['order'], [round(x) for x in a['rect']]) for a in ars if not inside(a['rect'], 2.0)]
    missed, tried = [], 0
    if hits:
        fresh = [n for n in names if before is None or n not in before]
        def clipped(m):
            # a row half scrolled out of its popup: the popup holds its corner but not its centre
            c = centre(m)
            return any(a['rect'][0] <= m[0] + 1 and a['rect'][1] <= m[1] + 1 and m[1] < a['rect'][3]
                       and not (a['rect'][1] <= c[1] <= a['rect'][3]) for a in areas_now)
        for n in [n for n in fresh if pressable(n, rs[n]) and inside(rs[n]) and not clipped(rs[n])][:cap]:
            m = rs[n]
            h, u2 = hit_at(centre(m), True)
            tried += 1
            m2 = (u2.get('rects') or {}).get(n) or m
            if not hit_ok(m2, h, u2.get('areas') or areas_now):
                ok, h = scroll_into_sight(n, h)
                if not ok:
                    missed.append((n, [round(x) for x in m2], h and [round(x) for x in h]))
    out = []
    cur = rects() if tried else rs
    # a list that scrolls far enough to bring its farthest control in brings every one of it in: per list
    # only that one is scrolled to
    lists = {}
    for n in names:
        r = cur.get(n) or rs[n]
        if not inside(r):
            key = n.rsplit(':', 1)[0] if ':' in n else n
            far = max(0.0, r[3] - H, -r[1], r[2] - W, -r[0])
            if key not in lists or far > lists[key][1]:
                lists[key] = (n, far)
    reached = {}
    for key, (n, _) in lists.items():
        r = rects().get(n) or rs[n]
        if scroll_area:
            reached[key] = bool(e.reach(n, scroll_area)) and inside(rects().get(n) or r)
        else:
            reached[key] = wheel_to(n, [])
    for n in names:
        r = cur.get(n) or rs[n]
        if inside(r):
            continue
        key = n.rsplit(':', 1)[0] if ':' in n else n
        if reached.get(key):
            continue
        out.append((n, [round(x) for x in r]))
    if out or a_out or cut or over or off or missed:
        e.shot(f'walk_{where.replace(":", "_").replace(" ", "_")}')
    row = {'where': where, 'controls': len(names), 'outside': len(out), 'areas': len(ars), 'areas_outside': len(a_out),
           'cut': len(cut), 'overlap': len(over), 'offscreen': len(off), 'pressed': tried, 'missed': len(missed)}
    rows.append(row)
    print('ROW ' + json.dumps(row, ensure_ascii=False), flush=True)
    e.check(not out, f'{TAG} {where}: {len(names)} controls inside the {W:.0f}x{H:.0f} window, outside: {out}')
    e.check(not a_out, f'{TAG} {where}: {len(ars)} windows and bars inside the window, outside: {a_out}')
    e.check(not cut and not over, f'{TAG} {where}: no text cut or over other text: cut {[c["text"] for c in cut][:6]}, over {[(o["a"], o["b"]) for o in over][:6]}')
    e.check(not off, f'{TAG} {where}: no text past the window: {[(o["text"], o["rect"]) for o in off][:6]}')
    if hits:
        e.check(not missed, f'{TAG} {where}: a press on each of {tried} controls lands on it, missed: {missed[:6]}')


def state():
    u = e.ui()
    return u.get('rects') or {}, u.get('areas') or []


def close_new_windows(areas_before):
    """A window opened by the walk is closed with its own close button, found where a press would land."""
    ab = {a['id'] for a in areas_before}
    z = e.ui().get('zoom') or 1.0
    for _ in range(4):
        new = [a for a in (e.ui().get('areas') or []) if a['id'] not in ab and a['order'] == 'Middle']
        if not new:
            return True
        r = new[0]['rect']
        done = False
        for dx in (12, 16, 20, 24, 28):
            p = [r[2] - dx * z, r[1] + 13 * z]
            h = hit_at(p)
            if h and (h[2] - h[0]) <= 26 * z and (h[3] - h[1]) <= 26 * z and h[0] > r[2] - 40 * z:
                e.click(centre(h), frames=6)
                e.settle(4)
                done = True
                break
        if not done:
            esc(2)
    return not [a for a in (e.ui().get('areas') or []) if a['id'] not in ab and a['order'] == 'Middle']


def palette(text):
    e.inp({'key_down': 'Control'}, {'key': 'K'}, {'key_up': 'Control'}, frames=6)
    e.settle(4)
    e.inp({'text': text}, {'wait': 4}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.settle(12)


def reset_tool():
    esc(2)
    e.call(cmd='tool', name='select')
    e.settle(4)


# ---------------------------------------------------------------- the start screen and its dialogs (with `start`)
if START:
    e.shot('walk_start_screen')
    audit('start screen', cap=40)
    for mark, close in (('start:new', 'newmap:cancel'), ('start:about', None), ('start:guide', None), ('menu:Файл', None)):
        r = rects().get(mark)
        if not r:
            print(f'NOTE {mark} is not on the start screen', flush=True)
            continue
        before, ab = state()
        e.click(centre(r), frames=8)
        e.settle(10)
        audit(f'start {mark}', before, ab)
        c = rects().get(close) if close else None
        if c:
            e.click(centre(c), frames=8)
        close_new_windows(ab)
        esc(2)
    print('TABLE ' + json.dumps(rows, ensure_ascii=False))
    sys.exit(1 if e.done() else 0)

# ---------------------------------------------------------------- top bar
rs, ar = state()
e.shot('walk_start')
audit('main screen', hits=True, cap=60)
for m in ['menu:Файл', 'menu:Места', 'menu:Слои', 'menu:Вид', 'menu:2D', 'menu:Править вместе']:
    r = rects().get(m)
    if not e.check(r is not None, f'{TAG} {m} is on the top bar'):
        continue
    before, ab = state()
    e.click(centre(r), frames=6)
    e.settle(4)
    new = [k for k in rects() if k not in before]
    e.check(bool(new), f'{TAG} a click on the centre of {m} opens its menu ({len(new)} new controls)')
    audit(f'{m} open', before, ab)
    esc()

# ---------------------------------------------------------------- the mode menu and every mode
codes = []
r = rects().get('top:workmode')
if e.check(r is not None, f'{TAG} the mode button is on the top bar'):
    before, ab = state()
    e.click(centre(r), frames=6)
    e.settle(4)
    codes = [k for k in rects() if k.startswith('workmode:')]
    audit('mode menu', before, ab)
    esc()
for k in codes:
    e.click(centre(rects()['top:workmode']), frames=6)
    e.settle(4)
    r = e.mark(k)
    if r is None:
        e.check(False, f'{TAG} {k} in the reopened mode menu')
        esc()
        continue
    e.click(centre(r), frames=6)
    e.settle(8)
    mode = e.ui().get('work_mode')
    code = k.split(':', 1)[1]
    e.check(mode == code, f'{TAG} a click on the centre of {k} makes it the mode (now {mode})')
    esc(1)
    rs = rects()
    tiles = [n for n in rs if n.startswith('mode:tool:') or n == 'mode:more']
    audit(f'mode {code} strip', names=tiles, scroll_area='strip')

# ---------------------------------------------------------------- every tool of every mode, its card and its bars
def to_mode(i):
    e.inp({'key_down': 'Alt'}, {'key': str(i)}, {'key_up': 'Alt'}, frames=6)
    e.settle(6)


def walk_tool(t):
    print('walk', t, flush=True)
    before, ab = state()
    r = e.reach(t, 'strip')
    if not e.check(r is not None and inside(r), f'{TAG} {t} can be brought into sight on the strip: {r}'):
        return
    e.click(centre(r), frames=8)
    e.settle(10)
    audit(f'tool {t[10:]}', before, ab, cap=14)
    # the hint at the pointer near the corners of the view stays inside it
    v = e.ui().get('view_rect')
    if v:
        for fx, fy in ((0.97, 0.96), (0.03, 0.96), (0.97, 0.06)):
            e.inp({'move': [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]}, {'wait': 6}, frames=6)
            e.settle(4)
            # a hint in the side panel's card (laid out there, not at the pointer) is not one of them
            hs = {k: x for k, x in rects().items() if (k.endswith('hint') or k in ('surface_label', 'terrain:wheel_said')) and x[0] < v[2] - 1}
            bad = [(k, [round(c) for c in x]) for k, x in hs.items() if not within(x, grow(v, 1.5))]
            off = (e.ui().get('texts') or {}).get('offscreen') or []
            if hs or off:
                e.check(not bad and not off, f'{TAG} {t[10:]}: the hints at the pointer ({fx}, {fy}) stay inside the view {[round(c) for c in v]}: {bad} {[o["text"] for o in off][:4]}')
    close_new_windows(ab)


walked = set()
for mi in (range(2, 8) if PART in ('', 'tools') else ()):
    to_mode(mi)
    tiles = [n for n in rects() if n.startswith('mode:tool:') and n not in walked]
    print('tools', mi, tiles, flush=True)
    for t in tiles:
        walked.add(t)
        if ONLY and not any(o in t for o in ONLY):
            continue
        reset_tool()
        if e.ui().get('work_mode') == 'all':
            to_mode(mi)
        walk_tool(t)
to_mode(1)
reset_tool()

# ---------------------------------------------------------------- cards of what is on the map
def origin(i):
    x = e.ent(i) or {}
    o = x.get('origin')
    if isinstance(o, str):
        o = [float(v) for v in o.split()]
    return o


def drag_handle(i, frac):
    """The move tool's X arrow pressed `frac` of its drawn length out from the centre (1.0: at its tip, where it
    ends on screen) and dragged 60 window pixels along itself: the thing moves. Returns how far it went."""
    r = rects().get('tool:Двигать')
    e.click(centre(r), frames=6) if r else e.key('g', frames=6)
    e.settle(8)
    h = e.ui().get('handles') or {}
    tip, c = (h.get('tips') or [None])[0], h.get('centre')
    if not (tip and c):
        return f'no handles {sorted(h)}'
    dx, dy = tip[0] - c[0], tip[1] - c[1]
    n = max((dx * dx + dy * dy) ** 0.5, 1e-6)
    k = frac - (2.0 / n if frac >= 1.0 else 0.0)
    start = [c[0] + dx * k, c[1] + dy * k]
    end = [start[0] + dx / n * 60, start[1] + dy / n * 60]
    o0 = origin(i)
    e.inp({'move': start}, {'wait': 4}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': end, 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=8)
    e.settle(8)
    o1 = origin(i)
    return round(sum((a - b) ** 2 for a, b in zip(o0, o1)) ** 0.5, 1) if o0 and o1 else None


def marker_edge_click():
    """A marker of the map clicked at the edge of its drawn disc picks that thing."""
    u = e.ui()
    v = u.get('view_rect')
    ms = [m for m in (u.get('markers') or []) if v and v[0] + 40 < m[1] < v[2] - 40 and v[1] + 40 < m[2] < v[3] - 40]
    # one standing alone, so its edge is not another's disc
    alone = [m for m in ms if all(((m[1] - o[1]) ** 2 + (m[2] - o[2]) ** 2) ** 0.5 > m[3] * 3 + o[3] for o in ms if o is not m)]
    if not alone:
        return None
    m = alone[0]
    e.click([m[1] + m[3] * 0.8, m[2]], frames=8)
    e.settle(6)
    return m[0], (e.ui().get('card_num') or {}).get('id'), m[3]



def first(query, **kw):
    try:
        ents = e.call(cmd='list', query=query, limit=40, **kw)['entities']
    except RuntimeError:
        return None
    return ents[0]['id'] if ents else None


if PART == 'tools':
    print('TABLE ' + json.dumps(rows, ensure_ascii=False))
    sys.exit(1 if e.done() else 0)

for name, q in [('thing', 'prop_static'), ('light', 'light'), ('area', 'trigger'), ('mechanism', 'func_door'), ('button', 'func_button'), ('player', 'info_player')]:
    i = first(q)
    if i is None:
        print(f'NOTE no {q} on this map: the {name} card not walked', flush=True)
        continue
    before, ab = state()
    e.call(cmd='select', ids=[i])
    e.settle(12)
    audit(f'card {name}', before, ab)
    if name == 'thing':
        # moved twice by the arrow, it has a history of its own on its card
        b2, a2 = state()
        o = origin(i)
        if o:
            e.call(cmd='camera', pos=[o[0], o[1] - 420, o[2] + 260], ang=[30, 90])
        e.settle(20)
        moved = [drag_handle(i, f) for f in (1.0, 0.55)]
        e.check(all(moved), f'{TAG} the move arrow taken at its drawn tip and at its middle moves the thing each time: {moved}')
        r = rects().get('hist:header')
        if r and not any(k.startswith('hist:row') for k in rects()):
            e.click(centre(r), frames=8)
        until(lambda: any(k.startswith('hist:row') for k in rects()), 10)
        e.check(any(k.startswith('hist:row') for k in rects()), f'{TAG} the thing card shows its history after two moves')
        audit('card thing history', b2, a2)
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, {'wait': 4}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    e.call(cmd='select', ids=[], clear=True)
    e.settle(4)

# a marker clicked at the edge of its drawn disc: the card opens on that thing
reset_tool()
e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
e.settle(20)
got = marker_edge_click()
if got:
    e.check(got[0] == got[1], f'{TAG} a click at the edge of a marker (radius {got[2]:.1f} window px) picks its thing: marker {got[0]}, card on {got[1]}')
else:
    print('NOTE no marker standing alone in the view: the edge click not tried', flush=True)
e.call(cmd='select', ids=[], clear=True)

# a click in the middle of the view picks what lies there (the ground or a block): its card
reset_tool()
before, ab = state()
e.click(centre(e.ui()['view_rect']), frames=8)
e.settle(10)
audit('card clicked in the view', before, ab)
e.call(cmd='select', ids=[], clear=True)
e.settle(4)

# ---------------------------------------------------------------- windows through the command search
WINDOWS = ['Настройки', 'Шпаргалка клавиш', 'Статистика карты', 'Что тяжёлое', 'Лимиты карты', 'Проблемы',
           'История шагов и варианты', 'Справочник', 'Легенда значков', 'Мир: луна, туман и небо', 'Поиск вещей',
           'Копии карты', 'О программе', 'Проект', 'Карта сверху', 'Рельеф из картинки высот', 'Невидимые грани',
           'Мелкие блоки — в детали', 'Порталы в дверях', 'Собрать только часть карты', 'Дальность мелких вещей',
           'Собрать тестовую карту', 'Обучение: короткие уроки', 'Сохранить вариант', 'Небо карты',
           'Инструменты «Вещи»', 'Инструменты «Строить»', 'Инструменты «Земля»', 'Инструменты «Свет»',
           'Инструменты «Игровое»', 'Каталог крупно', 'Свет как в игре']
for w in WINDOWS:
    if ONLY and not any(o in w for o in ONLY):
        continue
    reset_tool()
    before, ab = state()
    palette(w)
    audit(f'win {w}', before, ab)
    if w.startswith('Обучение'):
        # the first lesson of the list, started by a click: its card over the view
        # one in sight: the list scrolls, and a row past its edge keeps its rect unclipped
        picks = [v for k, v in rects().items() if k.startswith('lesson:pick:') and inside(v)]
        # the first row may sit half under the window's header: the row after it, when there is one
        ys = sorted({round(v[1]) for v in picks})
        row = [v for v in picks if round(v[1]) == ys[min(1, len(ys) - 1)]] if ys else []
        r = min(row, key=lambda v: v[0]) if row else None
        e.check(r is not None, f'{TAG} the lesson list has lessons to pick')
        if r:
            b2, a2 = state()
            e.click(centre(r), frames=8)
            until(lambda: rects().get('lesson:card'), 10)
            e.check('lesson:card' in rects(), f'{TAG} a click on the first lesson starts it with its card')
            audit('lesson card', b2, a2)
            r = rects().get('lesson:stop')
            if r:
                e.click(centre(r), frames=8)
            esc(2)
    close_new_windows(ab)
    esc(2)
    if w == 'Свет как в игре' or w == 'Каталог крупно':
        palette(w)
reset_tool()

# ---------------------------------------------------------------- the packs window, a context menu, the command search, 2D views
if not ONLY or 'extra' in ONLY:
    reset_tool()
    before, ab = state()
    r = rects().get('cat:packs')
    if e.check(r is not None, f'{TAG} «Наборы» on the catalogue'):
        e.click(centre(r), frames=8)
        e.settle(10)
        audit('window packs', before, ab)
        close_new_windows(ab)
    reset_tool()
    before, ab = state()
    v = e.ui()['view_rect']
    e.rclick(centre(v), frames=8)
    e.settle(6)
    audit('context menu in the view', before, ab)
    esc(2)
    before, ab = state()
    e.inp({'key_down': 'Control'}, {'key': 'K'}, {'key_up': 'Control'}, frames=6)
    e.inp({'text': 'о'}, {'wait': 6}, frames=6)
    audit('command search open', before, ab)
    esc(2)
    before, ab = state()
    for k in ('top', 'front', 'side'):
        e.click(centre(rects()['menu:2D']), frames=6)
        r = e.mark(f'view2d:{k}')
        if r:
            e.click(centre(r), frames=8)
        esc(1)
    e.settle(10)
    audit('three 2D views', before, ab)
    for k in ('top', 'front', 'side'):
        e.click(centre(rects()['menu:2D']), frames=6)
        r = e.mark(f'view2d:{k}')
        if r:
            e.click(centre(r), frames=8)
        esc(1)
    close_new_windows(ab)

# ---------------------------------------------------------------- windows of the «Файл» menu
for item in ('file:bounds', 'file:buildset', 'file:sendpack', 'file:ready'):
    if ONLY and not any(o in item for o in ONLY):
        continue
    reset_tool()
    before, ab = state()
    e.click(centre(rects()['menu:Файл']), frames=6)
    r = e.mark(item)
    if not e.check(r is not None and inside(r), f'{TAG} {item} in the «Файл» menu: {r}'):
        esc(2)
        continue
    e.click(centre(r), frames=8)
    e.settle(10)
    audit(f'window {item}', before, ab)
    close_new_windows(ab)
    esc(2)

# ---------------------------------------------------------------- «Править вместе»: the start and the join windows
for item, cancel in (('together:start', 'together:start:cancel'), ('together:join', 'together:join:cancel')):
    reset_tool()
    before, ab = state()
    r = rects().get('menu:Править вместе')
    if not e.check(r is not None, f'{TAG} «Править вместе» is on the top bar'):
        break
    e.click(centre(r), frames=6)
    r = e.mark(item)
    if not e.check(r is not None and inside(r), f'{TAG} {item} in its menu: {r}'):
        esc(2)
        continue
    e.click(centre(r), frames=8)
    until(lambda: rects().get(cancel), 10)
    audit(f'window {item}', before, ab)
    r = rects().get(cancel)
    if r:
        e.click(centre(r), frames=8)
    close_new_windows(ab)

# ---------------------------------------------------------------- a toast and the panels at the bottom
before, ab = state()
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
until(lambda: rects().get('toast'), 20)
audit('toast after save', before, ab, hits=False)
esc(2)

# ---------------------------------------------------------------- «С чего начать» on a new map
new_map(e, 'walk_starter')
e.settle(30)
until(lambda: rects().get('starter:panel'), 20)
rs = rects()
tiles = [k for k in rs if k.startswith('starter:')]
e.shot('walk_starter')
view = e.ui().get('view_rect')
if e.check('starter:panel' in rs, f'{TAG} «С чего начать» is shown on a new map'):
    p = rs['starter:panel']
    e.check(view is None or (p[0] >= view[0] - 1 and p[2] <= view[2] + 1 and p[3] <= view[3] + 1), f'{TAG} «С чего начать» lies inside the 3D view: {p}, view {view}')
    audit('starter tiles', names=tiles)

print('TABLE ' + json.dumps(rows, ensure_ascii=False))
sys.exit(1 if e.done() else 0)
