"""Menus and modes through real input (QA 12, 13, 14, 21, 24, 25, 31).

usage: ux_menus.py   (env WF_PORT, WF_SHOTS, WF_TAG)
Runs against a fresh sandbox copy of the map; the camera and the starting selection are set over the
port, everything checked is done with `input`.
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()
CAM = dict(pos=[-13350, -420, 260], ang=[25, 45])


def view():
    u = e.ui()
    return u.get('view_rect') or [78, 38, 1228, 874]


def vp(fx, fy):
    v = view()
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def fresh():
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    e.call(cmd='camera', **CAM)
    e.inp({'move': vp(0.5, 0.02)}, frames=4)


def find_prop():
    """A view point whose hover label names a prop, found by moving the pointer."""
    for fy in (0.55, 0.65, 0.45, 0.75, 0.35):
        for fx in (0.6, 0.75, 0.85, 0.4, 0.3, 0.5, 0.2):
            p = vp(fx, fy)
            e.inp({'move': p}, frames=4)
            ids = e.ui().get('hover_ids') or []
            for i in ids:
                ent = e.ent(i)
                if ent and ent.get('class', '').startswith('prop_'):
                    return p, i
    return None, None


def find_brush():
    """A view point over a brush: a click there selects one."""
    for fy in (0.45, 0.5, 0.4, 0.55):
        for fx in (0.5, 0.55, 0.45, 0.6):
            p = vp(fx, fy)
            e.click(p)
            b = e.call(cmd='brush', op='info')
            if b.get('selected', 0) > 0 and not e.call(cmd='list', selected=True, limit=1)['entities']:
                return p
            e.call(cmd='brush', op='clear')
    return None


def menu():
    return e.ui().get('menu')


# ---------------------------------------------------------------- 21: right click opens the menu
fresh()
g = vp(0.3, 0.8)
# a hand that only clicks: the cursor shakes 4 px back and forth, ~32 counts of motion in all
shake = []
for k in range(8):
    shake.append({'move': [g[0] + (4 if k % 2 == 0 else 0), g[1] + (1 if k % 2 == 0 else 0)]})
e.inp({'move': g}, {'wait': 2}, {'press': 'right'}, *shake, {'release': 'right'}, frames=6)
m = menu()
e.check(m is not None, f'21 right click with a 4 px shake (~32 counts of motion) opens the menu ({m and m["target"]})')
e.shot('21_rclick_still')
e.inp({'key': 'Escape'}, frames=3)
e.inp({'move': g}, {'wait': 2}, {'press': 'right'}, {'drag': {'to': [g[0] + 14, g[1] + 3], 'frames': 4}}, {'release': 'right'}, frames=6)
e.check(menu() is None, '21 a 14 px right drag turns the view and opens no menu')

# ---------------------------------------------------------------- 14: letter keys while a menu is open
fresh()
e.rclick(vp(0.3, 0.8))
e.check(menu() is not None, '14 ground menu open')
e.inp({'key': 'g'}, {'key': 'e'}, frames=4)
u = e.ui()
e.check(u['tool'] == 'Select', f'14 G and E with the context menu open leave the tool alone (tool {u["tool"]})')
e.check(u.get('menu') is not None, '14 the context menu stays open after letter keys')
e.shot('14_ctx_keys')
e.inp({'key': 'Escape'}, frames=3)
e.check(menu() is None, '14 Esc closes the context menu')
r = e.mark('menu:Слои')
e.inp({'click_at': centre(r)}, frames=5)
e.check(e.ui().get('popup_open'), '14 the Слои menu is open')
e.inp({'key': 'g'}, frames=4)
u = e.ui()
e.check(u['tool'] == 'Select', f'14 G with the Слои menu open leaves the tool alone (tool {u["tool"]})')
e.shot('14_layers_keys')
e.inp({'key': 'Escape'}, frames=4)
e.check(not e.ui().get('popup_open'), '14 Esc closes the Слои menu')
e.inp({'key': 'g'}, frames=4)
e.check(e.ui()['tool'] == 'Faces', '14 G with nothing open still switches to faces')
e.inp({'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 25: a command that needs a selection
fresh()
e.inp({'move': vp(0.5, 0.5)}, {'key': 'Delete'}, frames=6)
u = e.ui()
msg = u.get('toast') or ''
e.check('выберите' in msg.lower(), f'25 Delete with nothing selected says so over the view: «{msg}»')
e.check(e.mark('toast') is not None, '25 the message is drawn over the view')
e.shot('25_delete_nothing')

# ---------------------------------------------------------------- 12: replace mode, Esc and a visible cancel
fresh()
p, pid = find_prop()
e.check(pid is not None, f'12 a prop under the pointer ({pid})')
if pid:
    e.click(p)
    e.rclick(p)
    r = e.mark('ctx:Заменить модель…')
    e.check(r is not None, '12 «Заменить модель…» in the menu')
    if r:
        e.inp({'click_at': centre(r)}, frames=5)
    e.check(e.ui().get('replace_mode') is True, '12 replace mode on')
    e.shot('12_replace_on')
    e.inp({'move': vp(0.5, 0.3)}, {'key': 'Escape'}, frames=4)
    u = e.ui()
    e.check(u.get('replace_mode') is False, '12 Esc ends replace mode')
    e.check(len(e.call(cmd='list', selected=True, limit=3)['entities']) > 0, '12 that Esc keeps the selection')
    e.shot('12_replace_esc')
    e.rclick(p)
    r = e.mark('ctx:Заменить модель…')
    if r:
        e.inp({'click_at': centre(r)}, frames=5)
    c = e.mark('replace:cancel')
    e.check(c is not None and c[2] - c[0] > 30, f'12 the cancel button is a visible labelled button {c}')
    if c:
        e.inp({'click_at': centre(c)}, frames=4)
        e.check(e.ui().get('replace_mode') is False, '12 «Отмена» ends replace mode')

# ---------------------------------------------------------------- 13: a kit is created from a tile
fresh()
e.call(cmd='ui', panel='browser', source='catalog')
e.settle(4)
kits0 = e.call(cmd='kit')
tile = None
side = e.ui()['rects']
# the first catalogue tile: under the search row in the side panel
v = view()
# the first tile by its own mark: rows over the catalogue (filters, packs, notes) differ from sandbox to sandbox
tiles = sorted((r for k, r in (e.ui().get('rects') or {}).items() if k.startswith('model:') and r[0] > v[2]), key=lambda r: (round(r[1]), r[0]))
tile = centre(tiles[0]) if tiles else [v[2] + 62, 300 * (v[3] / 874)]
e.rclick(tile)
time.sleep(0.2)
e.shot('13_tile_menu')
# «В набор» is the last row of the tile menu; hover it to open the submenu
r = e.mark('kit:new')
if r is None:
    # the submenu opens on hover over «В набор»
    for dy in range(0, 260, 12):
        e.inp({'move': [tile[0] + 40, tile[1] + dy]}, frames=3)
        r = e.mark('kit:new')
        if r:
            break
e.check(r is not None, '13 «Новый набор…» reachable from the tile menu')
if r:
    # into the submenu along its row, so the pointer does not cross other rows and the submenu stays open
    e.inp({'move': [r[0] + 4, (r[1] + r[3]) / 2]}, {'wait': 3}, {'move': centre(r)}, {'wait': 3}, frames=3)
    e.inp({'click': 'left'}, frames=5)
    t0 = time.time()
    while e.ui().get('kit_for') is None and time.time() - t0 < 3:
        time.sleep(0.2)
    e.check(e.ui().get('kit_for') is not None, '13 the naming window opened')
    e.inp({'text': 'проверка'}, frames=3)
    e.shot('13_kit_name')
    e.inp({'key': 'Enter'}, frames=6)
    kits = e.call(cmd='kit')
    e.check('проверка' in str(kits), f'13 kit «проверка» created: {str(kits)[:160]}')
    e.check(e.ui().get('kit_for') is None, '13 the naming window closed')
    e.call(cmd='kit', name='проверка', delete=True)

# ---------------------------------------------------------------- 24: Save lit while unsaved
fresh()
p, pid = find_prop()
if pid:
    e.click(p)
    e.drag(p, [p[0] + 30, p[1] + 10], frames=10)
    st = e.status()
    e.check(st.get('unsaved') or st.get('dirty') or st.get('changed_entities', 0) > 0, '24 the drag left the map unsaved')
    e.shot('24_unsaved_save_tile')

# ---------------------------------------------------------------- 31: right click on a selected structure
fresh()
b = find_brush()
e.check(b is not None, '31 a brush under the pointer')
if b:
    # double click: the whole structure
    e.inp({'move': b}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=6)
    info = e.call(cmd='brush', op='info')
    e.rclick(b)
    m = menu()
    e.check(m is not None and m.get('target') == 'structure', f'31 right click on the selected structure opens its menu ({m and m.get("target")})')
    e.shot('31_structure_menu')
    r = e.mark('ctx:Повернуть на 90° влево')
    e.check(r is not None, '31 the structure menu offers turning')
    e.inp({'key': 'Escape'}, frames=3)
    e.call(cmd='brush', op='clear')

sys.exit(1 if e.done() else 0)
