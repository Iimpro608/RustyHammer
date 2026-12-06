"""«Справочник», through real input. On the start screen its link opens it, with «Показать» waiting for a map. Over a
map F1 opens it with every tool of the strip's table listed once (the ids are read from toolgroups.rs, so the
check follows the table), cards one under another inside the window and the window inside the editor's; the
list scrolls with the wheel; plain words find tools («трава», «стены», «высота», «озеро»); «Показать» takes the
tool in the right mode and closes the window (one hidden in «Простой» switches to «Полный»); «Клавиши и значки» shows the keys; Esc and the «?» button close it;
the command search finds it. Usage: assets_guide.py [scale]"""
import os, re, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'guide_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhguide', roof=False)
SRC = os.path.join(os.path.dirname(__file__), '..', '..', 'src', 'ui', 'toolgroups.rs')
IDS = ['tool.select'] + re.findall(r'^\s*tm?\("([a-z._]+)"', open(SRC, encoding='utf-8').read(), re.M)
# mechanisms have no tool of their own: the guide lists them after the strip (MECH_ITEMS in guide.rs)
GUIDE = os.path.join(os.path.dirname(__file__), '..', '..', 'src', 'ui', 'guide.rs')
_mech = re.search(r'const MECH_ITEMS: [^=]*= &\[(.*?)\];', open(GUIDE, encoding='utf-8').read(), re.S)
IDS += re.findall(r'\("(mech\.[a-z_]+)",', _mech.group(1)) if _mech else []


def ui(ed):
    return ed.call(cmd='ui') or {}


def guide(ed):
    return ui(ed).get('guide')


def until(f, t=8.0):
    t0 = time.time()
    while time.time() - t0 < t:
        v = f()
        if v:
            return v
        time.sleep(0.15)
    return None


def png_size(p):
    b = open(p, 'rb').read(32)
    return struct.unpack('>II', b[16:24])


def inside(a, b, slack=1.0):
    return a[0] >= b[0] - slack and a[1] >= b[1] - slack and a[2] <= b[2] + slack and a[3] <= b[3] + slack


def search(ed, words):
    ed.click('guide:search', frames=3)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': words}, {'wait': 4}, frames=4)
    return (guide(ed) or {}).get('shown') or []


def bring_into_view(ed, name):
    """Scrolls the list with the wheel, as a hand does, until the button is wholly inside it."""
    for _ in range(12):
        r = ui(ed).get('rects') or {}
        b, lst = r.get(name), r.get('guide:list')
        if not b or not lst or (b[1] >= lst[1] and b[3] <= lst[3]):
            return
        ed.inp({'move': [(lst[0] + lst[2]) / 2, (lst[1] + lst[3]) / 2]}, {'wait': 2}, {'wheel': -2 if b[3] > lst[3] else 2}, {'wait': 4}, frames=4)


# 1. the start screen
ed = Ed(tag + 's', args=['--start'], scale=scale)
try:
    t0 = time.time()
    while time.time() - t0 < 60 and not ed.call(cmd='status').get('start_screen'):
        time.sleep(0.3)
    r = until(lambda: (ui(ed).get('rects') or {}).get('start:guide'), 20)
    if check(r is not None, 'the start screen has «Справочник по инструментам»'):
        ed.click('start:guide', frames=6)
        g = until(lambda: guide(ed), 5)
        check(g is not None and len(g.get('shown') or []) == len(IDS), f'it opens the guide with every tool ({len((g or {}).get("shown") or [])} of {len(IDS)})')
        check(g is not None and not g.get('ready'), '«Показать» waits for a map there')
        p = ed.shot('0_start')
        w, h = png_size(p)
        win = (ui(ed).get('rects') or {}).get('guide:window')
        check(win is not None and inside(win, [0, 0, w, h]), f'the window fits the screen: {win} in {w}×{h}')
        ed.key('Escape', frames=6)
        check(until(lambda: guide(ed) is None, 5) is not None or guide(ed) is None, 'Esc closes it')
finally:
    ed.stop()

# 2. over a map
ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.settle(6)
    ed.key('F1', frames=8)
    g = until(lambda: guide(ed), 5)
    check(g is not None, 'F1 opens «Справочник»')
    shown = (g or {}).get('shown') or []
    check(shown == IDS, f'every tool of the strip is listed once, in order ({len(shown)} of {len(IDS)}; missing {sorted(set(IDS) - set(shown))})')
    p = ed.shot('1_open')
    w, h = png_size(p)
    rects = ui(ed).get('rects') or {}
    win, lst = rects.get('guide:window'), rects.get('guide:list')
    check(win is not None and inside(win, [0, 0, w, h]), f'the window fits the editor: {win} in {w}×{h}')
    check(lst is not None and win is not None and inside(lst, win), f'the list is inside the window: {lst}')
    items = sorted((rects[f'guide:item:{i}'] for i in IDS if f'guide:item:{i}' in rects), key=lambda r: r[1])
    check(len(items) == len(IDS), f'a card for each tool ({len(items)})')
    over = [k for k in range(1, len(items)) if items[k][1] < items[k - 1][3] - 0.5]
    check(not over, f'no card runs into the next ({len(over)} overlaps)')
    btns = [rects.get(f'guide:show:{i}') for i in IDS]
    check(all(b and lst and b[2] <= lst[2] + 1 for b in btns), 'every «Показать» stays inside the list')

    # the wheel scrolls the list
    top0 = rects.get(f'guide:item:{IDS[0]}')
    ed.inp({'move': [(lst[0] + lst[2]) / 2, (lst[1] + lst[3]) / 2]}, {'wait': 2}, {'wheel': -6}, {'wait': 6}, frames=6)
    top1 = (ui(ed).get('rects') or {}).get(f'guide:item:{IDS[0]}')
    check(top0 and top1 and top1[1] < top0[1] - 50, f'the wheel scrolls the list ({top0[1] if top0 else None} -> {top1[1] if top1 else None})')
    ed.shot('2_scrolled')

    # plain words
    for q, want in (('трава', 'tool.foliage'), ('стены', 'build.wall'), ('высота', 'tool.block'), ('озеро', 'water.create'), ('крышу', 'build.roof'), ('свет', 'tool.light')):
        s = search(ed, q)
        check(want in s and len(s) < len(IDS), f'«{q}» finds {want} ({len(s)}: {s[:6]})')
    # only a block is raised with Alt now; a placed thing is lifted by its arrow, so its card does not say «высота»
    s = search(ed, 'высота')
    check({'tool.block', 'build.room', 'tool.measure'} <= set(s), f'«высота» finds the block, the room and the ruler: {s}')
    ed.shot('3_search')
    s = search(ed, 'ыыыы')
    check(s == [], 'nonsense finds nothing and says so')
    ed.shot('4_nothing')

    # «Показать»
    search(ed, 'крышу')
    bring_into_view(ed, 'guide:show:build.roof')
    ed.click('guide:show:build.roof', frames=8)
    u = ui(ed)
    check(u.get('guide') is None and 'Build' in u.get('tool', '') and u.get('tool_mode') == 'roof', f'«Показать» takes «Крыша» and closes the window ({u.get("tool")}, {u.get("tool_mode")})')
    ed.shot('5_roof')
    for tid, tool, mode in (('terrain.paint', 'Terrain', 'paint'), ('tool.place', 'Place', None), ('tool.light', 'Light', None), ('world.panel', None, None)):
        ed.key('Escape', frames=4)
        ed.key('Escape', frames=4)
        ed.key('F1', frames=8)
        until(lambda: guide(ed), 5)
        q = {'terrain.paint': 'красить', 'tool.place': 'поставить вещь', 'tool.light': 'источник света', 'world.panel': 'туман'}[tid]
        s = search(ed, q)
        check(tid in s, f'«{q}» finds {tid}: {s}')
        bring_into_view(ed, f'guide:show:{tid}')
        ed.click(f'guide:show:{tid}', frames=8)
        u = ui(ed)
        if tool:
            check(tool in u.get('tool', '') and (mode is None or u.get('tool_mode') == mode), f'«Показать» on {tid}: {u.get("tool")} {u.get("tool_mode")}')
        else:
            check(u.get('tab') == 'world', f'«Показать» on «Мир» opens its tab ({u.get("tab")})')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)

    # «Блок» has no tile in «Простой»: «Показать» there switches to «Полный» and says so
    ed.call(cmd='settings', set={'simple': True})
    # looking down already: from a flat view «Блок» tips the camera and says that instead
    ed.call(cmd='camera', pos=[256, 20, 300], ang=[60, 90])
    ed.settle(6)
    simple = lambda: (ed.call(cmd='settings').get('settings') or {}).get('simple')
    check(simple() is True, 'the simple layout is on')
    ed.key('F1', frames=8)
    until(lambda: guide(ed), 5)
    s = search(ed, 'блок')
    check('tool.block' in s, f'«блок» finds tool.block: {s}')
    bring_into_view(ed, 'guide:show:tool.block')
    ed.click('guide:show:tool.block', frames=10)
    u = ui(ed)
    check('Block' in u.get('tool', ''), f'«Показать» takes «Блок» from the simple layout ({u.get("tool")})')
    check(simple() is False, 'and switches to the full layout, where «Блок» has its tile')
    check('Полный' in (u.get('status_msg') or ''), f'the status line says so: {u.get("status_msg")}')
    ed.shot('5b_block_full')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)

    # keys and icons, then the ways to close it
    ed.key('F1', frames=8)
    until(lambda: guide(ed), 5)
    search(ed, '')
    ed.click('guide:keys', frames=8)
    g = guide(ed) or {}
    check(g.get('keys') and not g.get('shown'), '«Клавиши и значки» shows the keys instead of the tools')
    ed.shot('6_keys')
    ed.key('Escape', frames=6)
    check(until(lambda: guide(ed) is None and True, 5) or guide(ed) is None, 'Esc closes it')
    b = (ui(ed).get('rects') or {}).get('top:help')
    if check(b is not None, 'the «?» button is on the top bar'):
        ed.click('top:help', frames=8)
        check(until(lambda: guide(ed), 5) is not None, 'the «?» button opens it')
        ed.click('top:help', frames=8)
        check(until(lambda: guide(ed) is None and True, 5) or guide(ed) is None, 'and closes it')

    # the command search
    ed.ctrl('k', frames=8)
    ed.inp({'text': 'справочник'}, {'wait': 6}, frames=6)
    ed.shot('7_palette')
    ed.key('Enter', frames=10)
    check(until(lambda: guide(ed), 5) is not None, 'the command search finds and opens «Справочник»')
    ed.shot('8_from_palette')
finally:
    ed.stop()
finish()
