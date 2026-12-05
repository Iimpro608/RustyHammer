"""Tool groups on the strip: «Вещи / Строить / Земля / Свет».

A group's column of tools opens to the right of the strip and stays while one of its tools is in hand; one
click on a tool takes it; the group remembers its last tool; Esc goes back to «Двигать»; in «Простой» a column
shows at most five tools and the rest behind «Остальные»; keys 1–4 open the groups; the light bar sits in the «Свет» row
and stays while game light, the player's eyes or listening is on. Also at 1366×768.

usage: ux_groups.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()


def tool():
    return (e.ui().get('tool') or '').lower()


def row(code):
    return e.mark(f'group:row:{code}')


def inside(a, b):
    return a[0] >= b[0] - 1 and a[1] >= b[1] - 1 and a[2] <= b[2] + 1 and a[3] <= b[3] + 1


def fresh():
    e.reset_input()
    for _ in range(3):
        e.inp({'key': 'Escape'}, frames=2)
    e.call(cmd='tool', name='select')
    e.settle(4)


for simple in (False, True):
    mode = 'simple' if simple else 'full'
    e.call(cmd='settings', set={'simple': simple})
    e.settle(6)
    fresh()
    for code in ('things', 'build', 'ground', 'light'):
        e.check(e.mark(f'group:{code}') is not None, f'{mode}: group tile «{code}» on the strip')
    tools = e.mark('strip')
    e.check(row('things') is None, f'{mode}: no row open at rest')

    # a click on the group opens its row to the right of the strip
    e.click(centre(e.mark('group:things')))
    e.settle(4)
    r = row('things')
    e.check(r is not None and tools and r[0] >= tools[2] - 1, f'{mode}: «Вещи» opens its row right of the strip {r}')
    e.shot(f'groups_{mode}_things')
    t = e.mark('tool:Вращать')
    e.check(t is not None and r is not None and inside(t, r), f'{mode}: «Вращать» is in the row')
    if t:
        e.click(centre(t))
        e.settle(4)
        e.check('rotate' in tool(), f'{mode}: one click takes the tool ({tool()})')
        e.check(row('things') is not None, f'{mode}: the row stays while its tool is in hand')
    # a click in the 3D view leaves the row as it is
    v = e.ui()['view_rect']
    z = e.ui().get('zoom') or 1
    e.click([(v[0] + (v[2] - v[0]) * 0.6) * z, (v[1] + (v[3] - v[1]) * 0.4) * z])
    e.settle(4)
    e.check(row('things') is not None, f'{mode}: a click in the view leaves the row')
    e.inp({'key': 'Escape'}, frames=4)
    e.settle(3)
    e.check('select' in tool() and row('things') is None, f'{mode}: Esc goes back to «Двигать» and closes the row ({tool()})')

    # the group remembers its last tool
    e.inp({'key': '1'}, frames=4)
    e.settle(4)
    e.check(row('things') is not None and 'rotate' in tool(), f'{mode}: key 1 opens «Вещи» with its last tool ({tool()})')
    e.inp({'key': '1'}, frames=4)
    e.settle(4)
    e.check(row('things') is None and 'select' in tool(), f'{mode}: key 1 again closes it ({tool()})')

    # in «Простой» at most five tools, the rest behind «…»
    if simple:
        e.inp({'key': '1'}, frames=4)
        e.settle(4)
        r = row('things')
        m = e.mark('group:more:things')
        e.check(m is not None, 'simple: «…» in the «Вещи» row')
        e.check(e.mark('tool:Фигура') is None, 'simple: «Фигура» is behind «…»')
        if m:
            e.click(centre(m))
            e.settle(4)
            e.check(e.mark('tool:Фигура') is not None, 'simple: «…» shows the rest of the row')
            e.shot('groups_simple_more')
        fresh()
        # «Строить»: «Комната» first; a tool taken from «…» stays as a sixth tile until another hidden one
        e.inp({'key': '2'}, frames=4)
        e.settle(4)
        tiles = sorted((r[0], r[1], k) for k, r in e.ui()['rects'].items() if k.startswith('tool:') and row('build') and inside(r, row('build')))
        e.check(tiles and tiles[0][2] == 'tool:Комната', f'simple: «Комната» opens the «Строить» column ({[k for _, _, k in tiles]})')
        for name, gone in (('Ограда', None), ('Фундамент', 'Ограда')):
            m = e.mark('group:more:build')
            if not m:
                e.check(False, f'simple: «…» in the «Строить» row before «{name}»')
                break
            e.click(centre(m))
            e.settle(4)
            e.click(centre(e.mark(f'tool:{name}')))
            e.settle(6)
            e.check(e.mark('group:more:build') is not None and e.mark(f'tool:{name}') is not None, f'simple: «{name}» from «…» stays as a tile of its own')
            if gone:
                e.check(e.mark(f'tool:{gone}') is None, f'simple: «{name}» takes the place of «{gone}»')
            e.shot(f'groups_simple_extra_{name}')
        e.inp({'key': 'Escape'}, frames=3)
        e.inp({'key': '2'}, frames=4)
        e.settle(4)
        e.check(e.mark('tool:Фундамент') is not None, 'simple: the extra tile is still there when the row opens again')
        fresh()

    # «Земля»: «Рельеф» in its row, one click takes it
    e.inp({'key': '3'}, frames=4)
    e.settle(4)
    t = e.mark('tool:Лепить')
    e.check(row('ground') is not None and t is not None, f'{mode}: key 3 opens «Земля» with «Рельеф»')
    if t:
        e.click(centre(t))
        e.settle(4)
        e.check('terrain' in tool(), f'{mode}: «Рельеф» taken ({tool()})')
    # a row for one mode of a tool: «Красить» is «Рельеф» with the paint brush, lit on its own
    p = e.mark('tool:Красить')
    e.check(p is not None, f'{mode}: «Красить» in the «Земля» row')
    if p:
        e.click(centre(p))
        e.settle(4)
        u = e.ui()
        e.check(u.get('tool_mode') == 'paint' and u.get('tool_row') == 'terrain.paint', f'{mode}: «Красить» takes the paint brush ({u.get("tool_mode")}, {u.get("tool_row")})')
        e.click(centre(e.mark('tool:Лепить')))
        e.settle(4)
        u = e.ui()
        e.check(u.get('tool_mode') == 'sculpt' and u.get('tool_row') == 'tool.terrain', f'{mode}: «Рельеф» puts the paint brush away ({u.get("tool_mode")})')
        e.click(centre(e.mark('tool:Красить')))
        e.settle(4)
        # put down and taken again by the key: the group remembers the mode, not only the tool
        e.inp({'key': '3'}, frames=4)
        e.inp({'key': '3'}, frames=4)
        e.settle(4)
        e.check(e.ui().get('tool_row') == 'terrain.paint', f'{mode}: key 3 brings «Красить» back ({e.ui().get("tool_row")})')
    fresh()

    # «Свет»: the light bar sits in its row
    e.inp({'key': '4'}, frames=4)
    e.settle(6)
    r = row('light')
    lm = e.mark('light:mode')
    e.check(r is not None and lm is not None and lm[0] >= r[2] - 2, f'{mode}: key 4 opens «Свет» with the light bar after its tools {r} {lm}')
    e.shot(f'groups_{mode}_light')
    # game light widens the bar (check, overlay, quality in «Полный»); it stays over the view, not the card
    # with the wide «Мир» panel docked when the build has it
    wt = e.mark('tab:world')
    if wt:
        e.click(centre(wt))
        e.settle(8)
        lm = e.mark('light:mode')
    if lm:
        w = (lm[2] - lm[0]) / 3
        e.click([lm[0] + w * 1.5, (lm[1] + lm[3]) / 2])
        for _ in range(40):
            if (e.call(cmd='status').get('light') or {}).get('mode', '').startswith('Как в игре'):
                break
            e.settle(10)
        e.settle(6)
        u = e.ui()
        vr = u['view_rect'][2]
        over = {k: r for k, r in u['rects'].items() if k.startswith(('light:', 'listen:')) and r[2] > vr + 1}
        e.check(not over, f'{mode}: with game light the bar stays inside the view (right {vr:.0f}, over {over})')
        e.shot(f'groups_{mode}_light_game')
        lm = e.mark('light:mode')
        if lm:
            e.click([lm[0] + (lm[2] - lm[0]) / 6, (lm[1] + lm[3]) / 2])
            e.settle(10)
    for k in ('tab:props', 'tab:things', 'seg:Вещи'):
        if wt and e.mark(k):
            e.click(centre(e.mark(k)))
            e.settle(4)
            break
    # eyes on: the bar stays after Esc and after another group is opened
    eb = e.mark('light:eyes')
    if eb:
        e.click(centre(eb))
        e.settle(8)
        e.inp({'key': 'Escape'}, frames=4)
        e.settle(4)
        e.check(e.mark('light:eyes') is not None, f'{mode}: with the eyes on the light bar stays after Esc')
        e.inp({'key': '1'}, frames=4)
        e.settle(4)
        e.inp({'key': 'Escape'}, frames=4)
        e.settle(4)
        e.check(e.mark('light:eyes') is not None, f'{mode}: with the eyes on the light bar stays after another group')
        eb = e.mark('light:eyes')
        e.click(centre(eb))
        e.settle(8)
        fresh()
        e.check(e.mark('light:mode') is None, f'{mode}: eyes off, the light bar goes with the «Свет» row')
    # listening
    e.inp({'key': '4'}, frames=4)
    e.settle(4)
    lb = e.mark('listen:open')
    if lb:
        e.click(centre(lb))
        e.settle(6)
        fresh()
        e.check(e.mark('listen:open') is not None, f'{mode}: while listening the light bar stays')
        e.click(centre(e.mark('listen:open')))
        e.settle(6)
        fresh()
    fresh()


def tiles_apart(where):
    """Every line of the open column keeps its size: lines that do not fit get squeezed and their names run
    together, so no two may overlap nor shrink below a bare tile."""
    u = e.ui()
    rows = [r for k, r in u['rects'].items() if k.startswith('group:row:')]
    if not rows:
        e.check(False, f'{where}: a row is open')
        return
    r = rows[0]
    # «…» carries two marks (its tile and group:more), one rect
    ts = sorted({tuple(t) for k, t in u['rects'].items() if (k.startswith('tool:') or k.startswith('group:more:')) and inside(t, r)}, key=lambda t: t[0])
    narrow = [t for t in ts if t[2] - t[0] < 30]
    clash = [(a, b) for i, a in enumerate(ts) for b in ts[i + 1:] if min(a[2], b[2]) - max(a[0], b[0]) > 1 and min(a[3], b[3]) - max(a[1], b[1]) > 1]
    e.check(len(ts) >= 2 and not narrow and not clash, f'{where}: {len(ts)} tiles, none squeezed {narrow} or overlapping {clash}')


for simple in (False, True):
    mode = 'simple' if simple else 'full'
    e.call(cmd='settings', set={'simple': simple})
    e.settle(6)
    for key, code in (('1', 'things'), ('2', 'build'), ('3', 'ground'), ('4', 'light')):
        fresh()
        e.inp({'key': key}, frames=4)
        e.settle(4)
        tiles_apart(f'{mode} «{code}»')
        m = e.mark(f'group:more:{code}')
        if m:
            e.click(centre(m))
            e.settle(4)
            tiles_apart(f'{mode} «{code}» with «…» open')
        e.shot(f'groups_{mode}_{code}_tiles')
    fresh()

e.call(cmd='settings', set={'simple': False})
sys.exit(1 if e.done() else 0)
