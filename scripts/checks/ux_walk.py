"""A beginner's first half hour, through input only, in «Простой»: start screen, a place from «Места», five
things placed, one lifted, one hidden and brought back, a hill sculpted and smoothed, a pond, a house, the
light as in the game, day and night, a dark corner checked, save, close, reopen, «Область» build.

The control port only reads state and takes window shots; every change is a click, a drag or a key.
Each stage leaves a shot walk_<n>_<stage>.png. Steps a beginner would stop at are printed as NOTE lines.

usage: ux_walk.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG, WALK_UNTIL — last stage)
"""
import json, math, os, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
UNTIL = int(os.environ.get('WALK_UNTIL', '99'))
notes = []
n_shot = [0]


def note(msg):
    notes.append(msg)
    print('NOTE ' + msg, flush=True)


def shot(name):
    n_shot[0] += 1
    e.shot(f'walk_{n_shot[0]:02d}_{name}')


def rects():
    return (e.ui() or {}).get('rects', {})


def wait_mark(name, tries=60, frames=10):
    for _ in range(tries):
        r = rects().get(name)
        if r:
            return r
        e.settle(frames)
    return None


def click(name, frames=6):
    r = wait_mark(name, tries=10, frames=4)
    if not r:
        e.check(False, f'«{name}» on screen')
        return False
    e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def view():
    v = e.ui()['view_rect']
    z = e.ui().get('zoom') or 1
    return [v[0] * z, v[1] * z, v[2] * z, v[3] * z]


def vp(fx, fy):
    v = view()
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


PLACED = {}


def placed():
    m = PLACED.get('model')
    return e.call(cmd='list', model=m, limit=5000)['entities'] if m else []


def mine():
    return e.call(cmd='list', mine=True, limit=5000)['entities']


def tool():
    return ((e.ui() or {}).get('tool') or '').lower()


def undo_n():
    return e.call(cmd='status').get('undo', 0)


def last_label():
    h = e.call(cmd='history').get('undo') or []
    return h[-1].get('label') if h else None


def drag(a, b, frames=16):
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=8)


def label_of(row_id):
    return next((l for i, l in ROWS.items() if i == row_id), None)


ROWS = {'build.found': 'Фундамент', 'build.room': 'Комната', 'build.opening': 'Проём', 'build.roof': 'Крыша',
        'build.stairs': 'Лестница', 'build.fence': 'Ограда', 'build.wall': 'Стена', 'build.edit': 'Править'}


def after_tool(where):
    """Which tool the hand holds after a one-off command, for the report."""
    print(f'  {where}: tool {tool()}, row {e.ui().get("tool_row")}, open {[k for k in rects() if k.startswith("group:row:")]}')


ONLY = {int(x) for x in os.environ.get('WALK_ONLY', '').split(',') if x}


def stage(k):
    """WALK_UNTIL stops after a stage; WALK_ONLY=1,7 runs just those (1 opens the map)."""
    return k <= UNTIL and (not ONLY or k in ONLY)


# ---------------------------------------------------------------- 1. start screen, open the map
if stage(1):
    r = wait_mark('start:wf', tries=120, frames=6)
    e.check(r is not None, '1 start screen with the working copy')
    shot('start')
    click('start:wf', frames=10)
    for _ in range(600):
        if e.call(cmd='status').get('loaded'):
            break
        time.sleep(0.5)
    e.settle(30)
    tour = e.ui().get('tour')
    if tour is not None:
        shot('tour')
        note(f'1 the guided tour opens over the map (step {tour}); Esc closes it')
        e.inp({'key': 'Escape'}, frames=6)
    simple = e.call(cmd='settings').get('simple') if isinstance(e.call(cmd='settings'), dict) else None
    shot('opened')

# ---------------------------------------------------------------- 2. a spot from «Места»
if stage(2):
    click('menu:Места', frames=6)
    places = [k for k in rects() if k.startswith('place:')]
    e.check(len(places) > 0, f'2 «Места» lists places ({len(places)})')
    shot('places')
    if places:
        # the last session's camera may already stand at the first place
        want = places[len(places) // 2]
        cam0 = e.call(cmd='camera')
        click(want, frames=20)
        e.settle(20)
        e.check(e.call(cmd='camera') != cam0, f'2 the camera flies to {want}')
        # the open field by the baggage train has room for five things in one view
        if 'place:baggage_o0' in places and want != 'place:baggage_o0':
            click('menu:Места', frames=6)
            click('place:baggage_o0', frames=20)
            e.settle(20)
    shot('place')

# ---------------------------------------------------------------- 3. five things
if stage(3):
    before = len(mine())
    e.inp({'key': '1'}, frames=4)
    shot('things_row')
    click('tool:Поставить', frames=6)
    m = wait_mark('model:0', tries=40, frames=10)
    e.check(m is not None, '3 «Поставить» shows the catalogue')
    shot('catalogue')
    if m:
        click('model:0', frames=6)
        e.check('place' in tool(), f'3 a model from the catalogue takes «Поставить» ({tool()})')
        t = e.ui().get('tool') or ''
        PLACED['model'] = t.split('"')[1].rsplit('/', 1)[-1] if '"' in t else None
        PLACED['before'] = len(placed())
        for k in range(5):
            p = vp(0.3 + 0.1 * k, 0.62 + 0.03 * (k % 2))
            e.inp({'move': p}, {'wait': 3}, {'click': 'left'}, frames=6)
        e.settle(6)
        shot('placed')
        e.inp({'key': 'Escape'}, frames=4)
        after = len(mine())
        e.check(after - before == 5, f'3 five things placed ({after - before})')
        e.check('select' in tool(), f'3 Esc gives «Двигать» back ({tool()})')

# ---------------------------------------------------------------- 4. lift one, hide one and bring it back
if stage(4):
    things = sorted(mine(), key=lambda t: t['id'])[-5:]
    a = things[0]
    # click it: where on screen? the handles of a selection tell; first select by clicking where it was placed
    e.inp({'move': vp(0.3, 0.62)}, {'wait': 3}, {'click': 'left'}, frames=6)
    e.settle(4)
    sel = [t['id'] for t in e.call(cmd='list', selected=True, limit=10)['entities']]
    e.check(len(sel) == 1, f'4 a click picks the thing ({sel})')
    if sel:
        i = sel[0]
        z0 = e.ent(i)['origin'][2]
        h = e.ui().get('handles') or {}
        tips, c, zf = h.get('tips') or [None] * 3, h.get('centre'), h.get('z_from') or 0.22
        if tips[2] and c:
            f = (1 + zf) / 2
            g = [c[0] + (tips[2][0] - c[0]) * f, c[1] + (tips[2][1] - c[1]) * f]
            e.inp({'move': g}, {'wait': 3}, frames=3)
            e.check((e.ui().get('handles') or {}).get('hover') == 'z', '4 the Z arrow lights up under the pointer')
            e.inp({'press': 'left'}, {'drag': {'to': [g[0], g[1] - 120], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
            e.settle(4)
            dz = e.ent(i)['origin'][2] - z0
            e.check(dz > 40, f'4 lifted by the arrow ({dz:+.0f})')
            shot('lifted')
            e.check(rects().get('lift:tag') is not None, '4 «над землёй» tag by the lifted thing')
        # hide the next one: click, H, then «Вернуть» on the plate
        e.inp({'move': vp(0.4, 0.65)}, {'wait': 3}, {'click': 'left'}, frames=6)
        e.inp({'key': 'h'}, frames=6)
        e.settle(4)
        hid = e.call(cmd='layers').get('hidden', 0)
        e.check(hid == 1, f'4 H hides it ({hid})')
        # on the plate first: it keeps waiting under the pointer, however slow the shot is
        r = wait_mark('hidden:plate:back', tries=20, frames=1)
        if r:
            e.inp({'move': centre(r)}, frames=3)
        shot('hidden')
        if click('hidden:plate:back', frames=6):
            e.settle(4)
            e.check(e.call(cmd='layers').get('hidden', 0) == 0, '4 «Вернуть» brings it back')
        e.inp({'key': 'Escape'}, frames=3)

if stage(4):
    # a stroke of «Растения» along the edge of the camp
    e.inp({'key': '1'}, frames=4)
    if click('tool:Растения', frames=6):
        shot('foliage_card')
        click('foliage:preset:forest', frames=4)
        n0 = undo_n()
        a, b = vp(0.80, 0.52), vp(0.96, 0.60)
        e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, *[{'move': [a[0] + (b[0] - a[0]) * k / 24, a[1] + (b[1] - a[1]) * k / 24]} for k in range(25)], {'release': 'left'}, frames=8)
        e.settle(10)
        e.check(undo_n() > n0, f'4 a stroke of «Растения» plants ({last_label()})')
        shot('foliage')
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 5. a hill, smoothed, and a pond
if stage(5):
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.inp({'key': '3'}, frames=4)
    shot('ground_row')
    if click('tool:Лепить', frames=6):
        e.check('terrain' in tool(), f'5 «Рельеф» taken ({tool()})')
        shot('terrain_card')
        if click('terrain:brush:raise'):
            p = vp(0.55, 0.78)
            e.inp({'move': p}, {'wait': 3}, {'press': 'left'}, *[{'move': [p[0] + 6 * (k % 5), p[1] - 3 * (k % 3)]} for k in range(40)], {'release': 'left'}, frames=8)
            e.settle(6)
            shot('hill')
        if click('terrain:brush:smooth'):
            p = vp(0.55, 0.78)
            e.inp({'move': p}, {'wait': 3}, {'press': 'left'}, *[{'move': [p[0] + 8 * (k % 4) - 12, p[1] + 4 * (k % 3) - 4]} for k in range(30)], {'release': 'left'}, frames=8)
            e.settle(6)
            shot('smoothed')
        hist = [g.get('label') for g in (e.call(cmd='history').get('undo') or [])][-3:]
        print('history:', hist)
        e.check(any('ельеф' in (h or '') or 'емл' in (h or '') for h in hist), f'5 sculpting is in the undo history ({hist})')
    # a pond at the foot of the hill: «Вода» arms a rectangle on the ground
    n0 = undo_n()
    if click('tool:Вода', frames=6):
        armed = wait_mark('water:depth', tries=6, frames=4) is not None
        e.check(armed, '5 «Вода» asks for a rectangle')
        shot('water_armed')
        drag(vp(0.30, 0.86), vp(0.46, 0.95))
        e.settle(10)
        e.check(undo_n() > n0, f'5 a pond is made ({last_label()})')
        shot('pond')
        after_tool('5 after the pond')
    # new ground to sculpt, beside the hill
    n0 = undo_n()
    if click('tool:Новый рельеф', frames=6):
        shot('new_terrain_armed')
        drag(vp(0.52, 0.66), vp(0.86, 0.93))
        e.settle(10)
        made = undo_n() > n0
        if not made:
            note('5 «Новый рельеф» refuses on the open field: «здесь уже есть земля» — the map is all terrain, so a beginner finds no place for it')
            e.inp({'key': 'Escape'}, frames=3)
        shot('new_terrain')
        after_tool('5 after the new ground')
        if made and click('tool:Лепить', frames=6):
            p0 = vp(0.70, 0.80)
            e.inp({'move': p0}, {'wait': 3}, {'press': 'left'}, *[{'move': [p0[0] + 5 * (k % 5), p0[1] - 2 * (k % 3)]} for k in range(30)], {'release': 'left'}, frames=8)
            e.settle(6)
            e.check(last_label() and 'ельеф' in last_label(), f'5 the new ground takes the brush ({last_label()})')
            shot('new_terrain_sculpted')
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    # «Красить»: a swatch from the map's blends, a stroke on the field
    e.inp({'key': '3'}, frames=4)
    if click('tool:Красить', frames=6):
        e.check(e.ui().get('tool_row') == 'terrain.paint', f'5 «Красить» in hand ({e.ui().get("tool_row")})')
        # the palette fills from the ground under the brush
        c = vp(0.50, 0.82)
        e.inp({'move': c}, {'wait': 4}, {'move': [c[0] + 3, c[1]]}, frames=10)
        e.settle(10)
        sw = sorted(k for k in rects() if k.startswith('paint:swatch:'))
        if not sw and rects().get('terrain:paint:second'):
            note('5 «Красить» offers the two textures by file name (к «forest_dirt_04»), not by what they look like')
            sw = ['terrain:paint:second']
        shot('paint_card')
        if not sw:
            note('5 «Красить» shows no swatches on this ground')
        else:
            click(sw[min(1, len(sw) - 1)], frames=4)
            n0 = undo_n()
            a, b = vp(0.40, 0.80), vp(0.62, 0.86)
            e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, *[{'move': [a[0] + (b[0] - a[0]) * k / 20, a[1] + (b[1] - a[1]) * k / 20]} for k in range(21)], {'release': 'left'}, frames=8)
            e.settle(8)
            q = [k for k in rects() if k.startswith('paint:') and k.split(':')[1] in ('keep', 'replace')]
            if q:
                note(f'5 «Красить» stops the stroke with a question ({q}) — answered «оставить»')
                shot('paint_question')
                click('paint:keep' if 'paint:keep' in q else q[0], frames=6)
                e.settle(6)
                if undo_n() == n0:
                    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, *[{'move': [a[0] + (b[0] - a[0]) * k / 20, a[1] + (b[1] - a[1]) * k / 20]} for k in range(21)], {'release': 'left'}, frames=8)
                    e.settle(8)
            e.check(undo_n() > n0, f'5 a «Красить» stroke paints ({last_label()})')
            shot('painted')
        # «Авто-краска»: rock on slopes, grass on flat, by a click
        if click('terrain:brush:auto', frames=6):
            c = vp(0.50, 0.70)
            e.inp({'move': c}, {'wait': 4}, {'move': [c[0] + 3, c[1]]}, frames=10)
            e.settle(10)
            shot('auto_paint_card')
            roles = [k for k in rects() if k.startswith('auto:role:')]
            e.check(roles, f'5 «Авто-краска» names its textures under the brush ({len(roles)})')
            n0 = undo_n()
            for c in (vp(0.50, 0.70), vp(0.30, 0.60), vp(0.75, 0.55)):
                e.inp({'move': c}, {'wait': 4}, {'move': [c[0] + 3, c[1]]}, {'wait': 6}, {'click': 'left'}, frames=10)
                e.settle(10)
                if undo_n() > n0:
                    break
            e.check(undo_n() > n0 and 'вто' in (last_label() or ''), f'5 a click of «Авто-краска» paints ({last_label()})')
            shot('auto_painted')
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 6. the house
def build_tool(label):
    """Takes a «Строить» kind from the row, opening «…» when it hides there."""
    if not rects().get('group:row:build'):
        e.inp({'key': '2'}, frames=4)
    if not rects().get(f'tool:{label}'):
        if rects().get('group:more:build'):
            print(f'  6 «{label}» from «…»')
            click('group:more:build', frames=4)
    ok = click(f'tool:{label}', frames=6)
    if ok:
        e.check(e.ui().get('tool_row', '') and label_of(e.ui().get('tool_row')) == label, f'6 «{label}» in hand ({e.ui().get("tool_row")})')
    return ok


def step(what, fn):
    n0 = undo_n()
    fn()
    e.settle(8)
    grew = undo_n() > n0
    e.check(grew, f'6 {what} ({last_label()})')
    return grew


if stage(6):
    click('menu:Места', frames=6)
    click('place:field_o0', frames=20)
    e.settle(20)
    shot('house_site')
    e.inp({'key': '2'}, frames=4)
    shot('build_row')
    # the plot right of the graves: two rooms side by side straight on the ground, the plinth comes by itself
    if build_tool('Комната'):
        hi = e.call(cmd='house', op='info') or {}
        e.check(hi.get('plinth') is True, f'6 «Цоколь» is on by default ({hi.get("plinth")})')
        step('the first room', lambda: drag(vp(0.66, 0.62), vp(0.80, 0.80)))
        step('the second room', lambda: drag(vp(0.80, 0.62), vp(0.94, 0.80)))
        kinds = [x.get('kind') for x in (e.call(cmd='house', op='info') or {}).get('parts', [])]
        e.check('found' in kinds, f'6 the rooms stand on a plinth ({sorted(set(kinds))})')
        shot('rooms')
    if build_tool('Проём'):
        click('build:op:door', frames=4)
        step('a door', lambda: e.inp({'move': vp(0.74, 0.71)}, {'wait': 3}, {'click': 'left'}, frames=6))
        click('build:op:window', frames=4)
        step('a window', lambda: e.inp({'move': vp(0.95, 0.70)}, {'wait': 3}, {'click': 'left'}, frames=6))
        step('a second window', lambda: e.inp({'move': vp(0.68, 0.70)}, {'wait': 3}, {'click': 'left'}, frames=6))
        shot('openings')
    if build_tool('Крыша'):
        click('build:roof:0', frames=4)
        step('a gable roof on the first room', lambda: e.inp({'move': vp(0.73, 0.70)}, {'wait': 3}, {'click': 'left'}, frames=6))
        # the room is found on the ground behind the walls, so pointing at a room's wall from the side
        # roofs the room behind it and pointing at its top finds nothing — routed to wf-house
        step('a gable roof on the second room', lambda: e.inp({'move': vp(0.87, 0.70)}, {'wait': 3}, {'click': 'left'}, frames=6))
        shot('roof')
    if build_tool('Лестница'):
        step('a stair up to the plinth', lambda: drag(vp(0.72, 0.92), vp(0.72, 0.84)))
        shot('stair')
    if build_tool('Ограда'):
        step('a fence', lambda: drag(vp(0.58, 0.95), vp(0.98, 0.95)))
        shot('fence')
    # «Править»: a click on a wall puts its values on the card; a height chip changes it as one step
    if build_tool('Править'):
        e.inp({'move': vp(0.70, 0.74)}, {'wait': 3}, {'click': 'left'}, frames=8)
        e.settle(6)
        hs = sorted(k for k in rects() if k.count(':') == 2 and k.startswith('build:') and k.split(':')[2].isdigit() and not k.startswith('build:level'))
        e.check(hs, f'6 «Править» puts the picked part on the card ({hs})')
        shot('edit_card')
        if hs:
            step('a taller wall from the card', lambda: click(hs[-1], frames=8))
            shot('edited')
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    after_tool('6 after Esc')
    shot('house')

# ---------------------------------------------------------------- 7. light as in the game, day and night, a dark corner
if stage(7):
    e.inp({'key': '4'}, frames=6)
    lm = wait_mark('light:mode', tries=10, frames=4)
    e.check(lm is not None, '7 key 4 shows the light switch')
    if lm:
        w = (lm[2] - lm[0]) / 3
        e.inp({'move': [lm[0] + w * 1.5, (lm[1] + lm[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)
        for _ in range(60):
            if (e.call(cmd='status').get('light') or {}).get('mode', '').startswith('Как в игре'):
                break
            e.settle(10)
        mode = (e.call(cmd='status').get('light') or {}).get('mode')
        e.check((mode or '').startswith('Как в игре'), f'7 «Как в игре (быстро)» on ({mode})')
        shot('game_light')
        # the bar grows with «Проверка света» and quality; it must stay over the view, not the card
        v = view()
        over = {k: r for k, r in rects().items() if k.startswith(('light:', 'listen:')) and r[2] > v[2] + 1}
        e.check(not over, f'7 the light bar stays inside the view ({over}, view right {v[2]:.0f})')
        env0 = e.call(cmd='status').get('env') or {}
        e.inp({'key': 'n'}, frames=8)
        env1 = e.call(cmd='status').get('env') or {}
        if env0.get('night') == env1.get('night'):
            # settled: the game-light modes follow the map's own sky (edited in «Мир»), N only says so
            print('  7 N under «Как в игре» keeps the map sky')
        shot('night_key')
        if click('light:check', frames=8):
            shot('light_check')
            if click('light:dark', frames=10):
                # the search runs in the background; slow machines need longer than a frame count
                t0 = time.time()
                while time.time() - t0 < 90 and (e.call(cmd='status').get('light_check') or {}).get('dark_busy'):
                    time.sleep(0.5)
                d = wait_mark('light:dark:0', tries=20, frames=10)
                e.check(d is not None, f"7 «Проверка света» lists dark places ({e.call(cmd='status').get('light_check')})")
                if d:
                    cam0 = e.call(cmd='camera')
                    click('light:dark:0', frames=12)
                    e.check(e.call(cmd='camera') != cam0, '7 a dark place takes the camera there')
                    shot('dark_corner')
            click('light:check', frames=6)
        # back to flat light
        lm = rects().get('light:mode')
        if lm:
            e.inp({'move': [lm[0] + w * 0.5, (lm[1] + lm[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)

# ---------------------------------------------------------------- 7b. «Мир»: a weather tile, the fog, undo
if stage(7):
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.inp({'key': '4'}, frames=6)
    if click('tool:Мир', frames=10):
        win = wait_mark('world:window', tries=20, frames=4)
        e.check(win is not None, '7 «Мир» opens')
        shot('world')
        n0 = undo_n()
        if click('world:preset:misty_morning', frames=10):
            e.settle(10)
            e.check(undo_n() == n0 + 1, f'7 a weather tile is one step ({last_label()})')
            shot('world_preset')
        # the fog slider sits lower in the panel: wheel down to it
        r = None
        for _ in range(40):
            r, w = rects().get('world:fog_end'), rects().get('world:window')
            if r and w and r[1] >= w[1] + 40 and r[3] <= w[3] - 8:
                break
            if not w:
                break
            e.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': -2.0}, frames=4)
        e.settle(20)
        r = rects().get('world:fog_end')
        e.check(r is not None, '7 the fog slider is in reach')
        if r:
            n1 = undo_n()
            y = (r[1] + r[3]) / 2
            drag([r[0] + (r[2] - r[0]) * 0.6, y], [r[0] + 6, y], frames=12)
            e.settle(10)
            e.check(undo_n() == n1 + 1, f'7 the fog drag is one step ({last_label()})')
            shot('world_fog')
        while undo_n() > n0:
            k = undo_n()
            e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
            e.settle(4)
            if undo_n() >= k:
                break
        e.check(undo_n() == n0, f'7 Ctrl+Z takes the weather back ({undo_n()} of {n0})')
        e.inp({'key': 'Escape'}, frames=4)
        if rects().get('world:window'):
            note('7 Esc does not close «Мир»')
            e.inp({'key': '4'}, frames=6)
            click('tool:Мир', frames=6)

# ---------------------------------------------------------------- 8. save, close, reopen
if stage(8):
    count = len(mine())
    own = sorted((round(t['origin'][0]), round(t['origin'][1]), round(t['origin'][2])) for t in placed())
    st0 = e.call(cmd='status')
    e.check(st0.get('unsaved') is True, f'8 the map has unsaved work before Ctrl+S ({st0.get("unsaved")})')
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    st = st0
    for _ in range(120):
        st = e.call(cmd='status')
        if st.get('unsaved') is False and not st.get('busy'):
            break
        e.settle(10)
    e.check(st.get('unsaved') is False and not st.get('busy'), f'8 Ctrl+S saves (unsaved {st.get("unsaved")}, busy {st.get("busy")})')
    e.check(not st.get('unrecorded'), f'8 the edits are recorded ({st.get("unrecorded")})')
    told = (e.ui() or {}).get('toast') or ''
    e.check('Сохранено' in str(told) and 'добавлено 5' in str(told), f'8 the notice tells what was recorded ({told})')
    shot('saved')

    def reopen(how):
        click('menu:Файл', frames=6)
        if not click('file:file.close', frames=20):
            return False
        e.check(wait_mark('start:wf', tries=60, frames=10) is not None, f'8 closing goes to the start screen ({how})')
        shot(f'closed_{how}')
        recent = [k for k in rects() if k.startswith('recent:')]
        click(recent[0] if how == 'recent' and recent else 'start:wf', frames=10)
        for _ in range(600):
            if e.call(cmd='status').get('loaded'):
                break
            time.sleep(0.5)
        e.settle(30)
        return True

    # the file as saved, then the working copy rebuilt from the generator base and the edits journal
    for how in ('recent', 'journal'):
        if not reopen(how):
            break
        back = sorted((round(t['origin'][0]), round(t['origin'][1]), round(t['origin'][2])) for t in placed())
        e.check(back == own, f'8 the placed things are there after reopening from {how} ({len(back)} of {len(own)})')
        if back != own:
            print('  saved :', own)
            print('  reopen:', back)
        if how == 'recent' and len(mine()) != count:
            note(f'8 «Мои правки» counts {len(mine())} after reopening, {count} before: the mark of own edits is not kept')
        shot(f'reopened_{how}')

# ---------------------------------------------------------------- 9. «Область» build
if stage(9):
    click('tool:Собрать', frames=10)
    shot('build_dialog')
    if click('build:mode:area', frames=6):
        shot('build_area')
        e.check(not e.call(cmd='compile', op='status').get('install'), '9 «Положить в игру» is off by default')
        if not e.call(cmd='compile', op='status').get('install') and click('build:go', frames=10):
            job = {}
            for k in range(900):
                job = e.call(cmd='compile', op='status').get('job') or {}
                if job and not job.get('running', True):
                    break
                if k == 20:
                    shot('build_running')
                time.sleep(1)
            print('build:', {x: job.get(x) for x in ('mode', 'exit', 'why', 'current', 'done')})
            e.check(job.get('exit') == 0, f'9 «Область» build finishes ({job.get("exit")}, {job.get("why")})')
            e.settle(10)
            shot('build_done')

# ---------------------------------------------------------------- 9b. «Что тяжёлое» and its build check
if stage(9):
    for _ in range(3):
        e.inp({'key': 'Escape'}, frames=3)
    if click('tool:Ещё', frames=6) and click('more:view.heavy', frames=10):
        win = wait_mark('opt:win', tries=60, frames=10)
        e.check(win is not None, '9 «Что тяжёлое» opens')
        rows = None
        for _ in range(120):
            rows = sorted(k for k in rects() if k.startswith('opt:show:'))
            if rows:
                break
            e.settle(10)
        shot('heavy')
        e.check(rows, f'9 «Что тяжёлое» lists heavy places ({len(rows or [])})')
        if rows:
            cam0 = e.call(cmd='camera')
            click(rows[0], frames=20)
            e.settle(20)
            e.check(e.call(cmd='camera') != cam0, '9 «Показать» takes the camera there')
            shot('heavy_shown')
        fixes = sorted(k for k in rects() if k.startswith('opt:fix:') and k.split(':')[2].isdigit())
        if not fixes:
            note('9 «Что тяжёлое» offers no fix here, so «Проверить сборкой» is out of reach')
        elif click(fixes[0], frames=10) and click('opt:fix:check', frames=10):
            shot('heavy_fix')
            ok = False
            for _ in range(300):
                txt = json.dumps(e.ui(), ensure_ascii=False)
                if 'Проверяю сборкой' not in txt and rects().get('opt:fix:apply'):
                    ok = True
                    break
                time.sleep(1)
            e.settle(10)
            shot('heavy_checked')
            e.check(ok, '9 «Проверить сборкой» comes back with an answer')
            click('opt:fix:cancel', frames=6)
        e.inp({'key': 'Escape'}, frames=4)

# ---------------------------------------------------------------- 10. a new map from the start screen, built
if stage(10):
    for _ in range(3):
        e.inp({'key': 'Escape'}, frames=3)
    if e.call(cmd='status').get('unsaved'):
        e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
        for _ in range(120):
            st = e.call(cmd='status')
            if st.get('unsaved') is False and not st.get('busy'):
                break
            e.settle(10)
    click('menu:Файл', frames=6)
    click('file:file.close', frames=20)
    if click('start:new', frames=8):
        shot('newmap_card')
        tiles = sorted(k for k in rects() if k.startswith('newmap:') and k.count(':') == 2)
        e.check(any(k.startswith('newmap:ground:') for k in tiles) and any(k.startswith('newmap:time:') for k in tiles), f'10 the new map card offers ground and time tiles ({tiles})')
        for want in ('newmap:ground:grass', 'newmap:time:night'):
            if want in tiles:
                click(want, frames=4)
        click('newmap:name', frames=4)
        e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Опушка'}, frames=4)
        click('newmap:create', frames=10)
        for _ in range(600):
            if e.call(cmd='status').get('loaded'):
                break
            time.sleep(0.5)
        e.settle(30)
        if e.ui().get('tour') is not None:
            e.inp({'key': 'Escape'}, frames=6)
        st = e.call(cmd='status')
        fn = str(st.get('file', '')).lower()
        e.check(bool(st.get('loaded')) and ('опушка' in fn or 'opushka' in fn), f'10 the new map opens ({st.get("file")})')
        shot('newmap_opened')
        if build_tool('Комната'):
            step('a room on the new ground', lambda: drag(vp(0.40, 0.60), vp(0.60, 0.80)))
        e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
        if click('tool:Собрать', frames=10):
            shot('newmap_build')
            e.check(rects().get('build:install') is None, '10 no «Положить в игру» for a new map')
            click('build:mode:draft', frames=4)
            if click('build:go', frames=10):
                job = {}
                for _ in range(900):
                    job = e.call(cmd='compile', op='status').get('job') or {}
                    if job and not job.get('running', True):
                        break
                    time.sleep(1)
                print('new map build:', {x: job.get(x) for x in ('mode', 'exit', 'why', 'done')})
                e.check(job.get('exit') == 0, f'10 the new map builds ({job.get("exit")}, {job.get("why")})')
                e.settle(10)
                shot('newmap_built')

print('NOTES:', len(notes))
for n in notes:
    print('  - ' + n)
sys.exit(1 if e.done() else 0)
