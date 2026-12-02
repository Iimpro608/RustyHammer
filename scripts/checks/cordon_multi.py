"""Build areas («Собрать только часть карты»): several of them, undo of every change, the file, the build.

Through real input on a small map of its own:
- two areas drawn with the same drag on the ground, each one undo step; Ctrl+Z / Ctrl+Y take them back and
  forth; a side handle drags a side out, one step; Esc while drawing drops the drawing and keeps the areas;
- an area renamed in its field, ticked off and on, the main switch «Собирать всю карту», «Показать» flies
  the camera to the area; every change one step, each undone and redone to the same state;
- outside the areas the view is dimmed (shots, and the pixels outside are darker than inside);
- Ctrl+S writes Hammer's `cordons` block and leaves every other byte of the file as it was; undoing every
  area step and saving gives the file back byte for byte; reopened, the areas come back with names and ticks;
- a draft build with two separate areas on: no leak, the BSP has the markers and blocks inside the areas and
  not the ones outside, shorter than the whole map; «Собирать всю карту» in the build dialog builds it whole;
- removed, the panel says the whole map is built;
- a map with Hammer's own `cordons` (two cordons, one of them of two boxes, CRLF) opens with those areas and
  keeps the block byte for byte when something else is saved.
`cordon_multi.py look` instead: only the panel with two areas and the text audit, for the window size in
WF_WINDOW (1280x800, 1600x900).

usage: cordon_multi.py [look]   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import uxlib
from uxlib import Ed, centre, until, new_map

LOOK = len(sys.argv) > 1 and sys.argv[1] == 'look'
e = Ed()
e.wait_loaded()
e.settle(20)
d = new_map(e, 'cordm')
e.settle(30)
e.call(cmd='settings', set={'simple': False})
path = e.call(cmd='status').get('map')
e.check(bool(path), f'map open: {path}')
g = 0.0
A, B, OUT = [-600, 0], [700, 0], [50, 0]
for p, name in ((A, 'mark_a'), (B, 'mark_b'), (OUT, 'mark_out')):
    r = e.call(cmd='place', **{'class': 'info_target'}, pos=[p[0], p[1], g + 16], ground=False)
    i = r.get('id') or (r.get('ids') or [None])[0]
    if i:
        e.call(cmd='set', ids=[i], kv={'targetname': name})
# a block of its own material by each marker
MATS = {}
for p, key in ((A, 'a'), (B, 'b'), (OUT, 'out')):
    for mat in {'a': ['DEV/DEV_MEASUREGENERIC01B', 'DEV/DEV_MEASUREGENERIC01'], 'b': ['DEV/DEV_MEASUREWALL01A', 'DEV/DEV_MEASUREWALL01C'], 'out': ['DEV/DEV_MEASURECRATE01', 'DEV/DEV_MEASURECRATE02', 'DEV/DEV_MEASUREWALL01D']}[key]:
        r = e.try_call(cmd='brush', op='box', lo=[p[0] + 40, p[1] - 32, g], hi=[p[0] + 104, p[1] + 32, g + 64], material=mat, detail=False)
        if 'error' not in r:
            MATS[key] = mat
            break
e.check(len(MATS) == 3, f'three blocks of their own materials: {MATS}')
if not LOOK:
    # weight for the whole-map build: a field of blocks between and around the areas
    for ix in range(-10, 10):
        for iy in range(3, 11):
            x, y = ix * 160, iy * 140
            e.try_call(cmd='brush', op='box', lo=[x, y, g], hi=[x + 96, y + 96, g + 48 + (ix * iy) % 5 * 32], material=MATS.get('out', 'DEV/DEV_MEASURECRATE01'), detail=False)
e.settle(10)
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
e.check(until(lambda: not e.call(cmd='status').get('unsaved'), 30), 'the map before any area is saved')
text0 = open(path, 'rb').read()


def cord():
    return e.ui().get('cordon') or {}


def lst():
    return cord().get('list') or []


def undo_len():
    return len(e.call(cmd='history')['undo'])


def ctrl(k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def strip_block(t):
    return re.sub(rb'cordons\s*\{.*?\n\}\r?\n', b'', t, flags=re.S)


def panel_mark(name):
    r = e.reach(name, area='opt:tools')
    return r


# ---------------------------------------------------------------- draw two areas
e.call(cmd='camera', pos=[50, -2100, 2700], ang=[55, 90])
e.settle(10)
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
eb = panel_mark('cordon:edit')
if e.check(eb is not None, '«Оптимизация» has «Нарисовать область»'):
    e.click(centre(eb), frames=8)
e.check(until(lambda: cord().get('edit'), 5), 'drawing areas is on')
vr = e.ui()['view_rect']


u0 = undo_len()
cx, cy = (vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2
CAM = e.call(cmd='camera')
# the window as ux_run starts it, logical pixels at scale 1.0
WIN = [int(v) for v in os.environ.get('WF_WINDOW', '1600x900').split('x')]


def scr(q):
    """Window point of a Source point for the camera above (62° vertical field, as the editor's)."""
    import math
    pos, (pa, ya) = CAM['pos'], CAM['ang']
    p, y = math.radians(pa), math.radians(ya)
    f = [math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p)]
    r = [math.sin(y), -math.cos(y), 0.0]
    u = [r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0]]
    d = [q[k] - pos[k] for k in range(3)]
    dot = lambda a, b: sum(a[k] * b[k] for k in range(3))
    t = math.tan(math.radians(31))
    z = dot(d, f)
    nx, ny = dot(d, r) / (z * t * WIN[0] / WIN[1]), dot(d, u) / (z * t)
    return [(nx + 1) / 2 * WIN[0], (1 - ny) / 2 * WIN[1]]


# two areas apart: one around marker A, one around marker B; the third marker and its block between them
a1, a2 = scr([A[0] - 300, A[1] - 250, g]), scr([A[0] + 300, A[1] + 250, g])
b1, b2 = scr([B[0] - 300, B[1] - 250, g]), scr([B[0] + 300, B[1] + 250, g])
w = vr[2] - vr[0]
e.drag(a1, a2, frames=20)
l1 = until(lambda: len(lst()) == 1 and lst(), 5)
e.check(bool(l1) and undo_len() == u0 + 1, f'the first drag draws one area, one undo step ({undo_len() - u0})')
e.drag(b1, b2, frames=20)
l2 = until(lambda: len(lst()) == 2 and lst(), 5)
e.check(bool(l2) and undo_len() == u0 + 2, f'the second drag adds another, one step more ({len(lst())} areas, {undo_len() - u0} steps)')
L = lst()
inside = lambda p, b: all(b['lo'][i] < p[i] < b['hi'][i] for i in range(2))
if len(L) == 2:
    ka, kb = L[0]['boxes'][0], L[1]['boxes'][0]
    e.check(inside(A, ka) and not inside(B, ka) and not inside(OUT, ka), f'area 1 holds marker A only ({ka})')
    e.check(inside(B, kb) and not inside(A, kb) and not inside(OUT, kb), f'area 2 holds marker B only ({kb})')
    e.check(L[0]['name'] == 'Область 1' and L[1]['name'] == 'Область 2' and all(x['active'] for x in L) and cord().get('active'), f'named «Область 1», «Область 2», both on ({[(x["name"], x["active"]) for x in L]})')
    # the tallest block of the field stands 176 high: an area reaches under the ground and well over it
    e.check(ka['lo'][2] < g - 32 and ka['hi'][2] >= 176 + 256 and ka['lo'][2] == kb['lo'][2] and ka['hi'][2] == kb['hi'][2], f'an area spans the whole map height, under the ground to over the tallest block ({ka["lo"][2]} .. {ka["hi"][2]})')
    e.check(ka['hi'][0] < kb['lo'][0], 'the two areas are apart')
e.shot('two_drawn')
ctrl('z')
e.check(until(lambda: len(lst()) == 1, 5) and undo_len() == u0 + 1, f'Ctrl+Z takes the second area back ({len(lst())} areas)')
ctrl('y')
e.check(until(lambda: len(lst()) == 2, 5) and lst() == L, 'Ctrl+Y brings it back as it was')

# ---------------------------------------------------------------- a side handle
gx = until(lambda: e.ui().get('rects', {}).get('cordon:grip:0:0:x+'), 5)
if e.check(gx is not None, 'area 1 shows its east handle'):
    was = lst()[0]['boxes'][0]['hi'][0]
    n = undo_len()
    p = centre(gx)
    e.drag(p, [p[0] + 50, p[1]], frames=20)
    k2 = until(lambda: lst()[0]['boxes'][0]['hi'][0] != was and lst()[0]['boxes'][0], 5)
    e.check(bool(k2) and k2['hi'][0] > was + 16 and k2['lo'] == L[0]['boxes'][0]['lo'] and undo_len() == n + 1, f'dragging it moves that side out, one step ({was} -> {k2 and k2["hi"][0]})')
    e.shot('resized')
    ctrl('z')
    e.check(until(lambda: lst()[0]['boxes'][0]['hi'][0] == was, 5), 'Ctrl+Z puts the side back')
    ctrl('y')
    e.check(until(lambda: lst()[0]['boxes'][0]['hi'][0] == k2['hi'][0], 5) if k2 else False, 'Ctrl+Y moves it out again')

# ---------------------------------------------------------------- the area keys, a handle's words, Delete
kn = e.ui().get('keys_now') or {}
rows = kn.get('rows') or []
e.check(kn.get('state') == 'cordon' and kn.get('title') == 'Области сборки' and any(r[0] == 'Esc' for r in rows), f'while drawing areas the keys panel shows the area tool\'s keys ({kn.get("title")}: {rows})')
gm = until(lambda: e.ui().get('rects', {}).get('cordon:grip:1:0:move'), 5)
if e.check(gm is not None, 'area 2 shows its move handle'):
    e.inp({'move': centre(gm)}, {'wait': 4}, frames=4)
    tip = until(lambda: cord().get('tip'), 5) or ''
    e.check(tip.startswith('Тяните') and '«Область 2»' in tip and e.ui().get('rects', {}).get('cordon:tip') is not None, f'over a handle a line says what it does ({tip})')
    e.check(not e.ui().get('hover') and e.ui().get('rects', {}).get('surface_label') is None and not e.ui().get('surface'), f'…and not what lies under it ({e.ui().get("hover")}, {e.ui().get("surface")})')
    e.shot('handle_tip')
    gz = e.ui().get('rects', {}).get('cordon:grip:1:0:x-')
    if gz:
        e.inp({'move': centre(gz)}, {'wait': 4}, frames=4)
        t2 = until(lambda: (cord().get('tip') or '').find('раздвинуть') >= 0 and cord().get('tip'), 5)
        e.check(bool(t2), f'a side handle says it widens or narrows the area ({t2})')
    # a click on a handle without moving chooses the area and changes nothing
    n = undo_len()
    e.click(centre(gm), frames=8)
    e.check(cord().get('chosen') == 1 and undo_len() == n, f'a click on its handle chooses area 2, no step ({cord().get("chosen")})')
    rows = (e.ui().get('keys_now') or {}).get('rows') or []
    e.check(any(r[0] == 'Delete' and '«Область 2»' in r[1] for r in rows), f'the keys panel offers Delete for the chosen area ({rows})')
    e.shot('keys_chosen')
    marks = lambda: [x['id'] for x in e.call(cmd='list', expr='class=info_target').get('entities') or []]
    before = lst()
    # the last click was on the area: Delete takes it, the map keeps everything
    e.key('Delete', frames=8)
    hist = e.call(cmd='history')['undo']
    e.check(until(lambda: len(lst()) == 1, 5) and len(hist) == n + 1 and 'Область 2' in hist[-1]['label'] and hist[-1]['things'] == 0, f'Delete takes the chosen area away, one step, nothing else ({len(lst())} areas, {hist[-1]["label"]})')
    e.check(len(marks()) == 3, f'the three markers are all still there ({len(marks())})')
    ctrl('z')
    e.check(until(lambda: lst() == before, 5), 'Ctrl+Z brings the area back')
    # then a marker is selected on the map: Delete is the map's again, and the keys panel says so
    e.call(cmd='select', ids=marks()[:1])
    e.settle(4)
    rows = (e.ui().get('keys_now') or {}).get('rows') or []
    e.check(any(r[0] == 'Delete' and 'на карте' in r[1] for r in rows) and not any('убрать область' in r[1] for r in rows), f'after a selection on the map the keys panel gives Delete to it ({rows})')
    e.key('Delete', frames=8)
    e.check(until(lambda: len(marks()) == 2, 5) and len(lst()) == 2, f'Delete removes the selected marker, the areas stay ({len(marks())} markers, {len(lst())} areas)')
    ctrl('z')
    e.check(until(lambda: len(marks()) == 3, 5), 'Ctrl+Z brings the marker back')
    e.call(cmd='select', ids=[])
    # a click on the area's handle again: Delete is the area's
    e.click(centre(e.ui().get('rects', {}).get('cordon:grip:1:0:move') or gm), frames=8)
    rows = (e.ui().get('keys_now') or {}).get('rows') or []
    e.check(any(r[0] == 'Delete' and '«Область 2»' in r[1] for r in rows), f'a click on its handle gives Delete back to the area ({rows})')

# ---------------------------------------------------------------- Esc while drawing
n = undo_len()
e.inp({'move': scr([-100, -700, g])}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': scr([200, -400, g]), 'frames': 10}}, {'wait': 2}, frames=3)
e.check(cord().get('draft') is not None, 'a drag in progress shows the area being drawn')
e.inp({'key': 'Escape'}, {'wait': 2}, {'release': 'left'}, frames=6)
e.check(len(lst()) == 2 and undo_len() == n and cord().get('draft') is None and cord().get('edit'), f'Esc while drawing drops it: still two areas, no step, still drawing ({len(lst())}, {undo_len() - n})')
e.key('Escape', frames=6)
e.check(not cord().get('edit'), 'Esc again ends drawing')

# ---------------------------------------------------------------- the list: rename, tick, main switch, show
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
nm = panel_mark('cordon:area:0:name')
if e.check(nm is not None, 'the list has a name field'):
    n = undo_len()
    e.click(centre(nm), frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Двор'}, {'key': 'Enter'}, frames=8)
    e.check(until(lambda: lst()[0]['name'] == 'Двор', 5) and undo_len() == n + 1, f'renamed in its field, one step ({lst()[0]["name"]}, {undo_len() - n})')
    ctrl('z')
    e.check(until(lambda: lst()[0]['name'] == 'Область 1', 5), 'Ctrl+Z gives the old name back')
    ctrl('y')
    e.check(until(lambda: lst()[0]['name'] == 'Двор', 5), 'Ctrl+Y the new one')
t1 = panel_mark('cordon:area:1:on')
if e.check(t1 is not None, 'each area has its tick'):
    n = undo_len()
    e.click(centre(t1), frames=6)
    e.check(until(lambda: lst()[1]['active'] is False, 5) and len(cord().get('build_boxes') or []) == 1 and undo_len() == n + 1, 'ticking area 2 off leaves one area to build, one step')
    ctrl('z')
    e.check(until(lambda: lst()[1]['active'] is True, 5) and len(cord().get('build_boxes') or []) == 2, 'Ctrl+Z ticks it on again')
al = panel_mark('cordon:all')
if e.check(al is not None, '«Собирать всю карту» is on the panel'):
    n = undo_len()
    e.click(centre(al), frames=6)
    st = (e.ui().get('rects') or {})
    e.check(until(lambda: cord().get('active') is False, 5) and not cord().get('build_boxes') and undo_len() == n + 1, 'it switches the areas off: nothing to cut, one step')
    ctrl('z')
    e.check(until(lambda: cord().get('active') is True, 5), 'Ctrl+Z switches them on again')
sh = panel_mark('cordon:area:1:show')
if e.check(sh is not None, 'each area has «Показать»'):
    cam0 = e.call(cmd='camera')
    e.click(centre(sh), frames=10)
    cam = e.call(cmd='camera')
    kb = lst()[1]['boxes'][0]
    # framed as a map is when it opens: from the south-west, 40° down, the area's middle ahead
    pos, ang = cam.get('pos') or [0, 0, 0], cam.get('ang') or [0, 0]
    mid = [(kb['lo'][0] + kb['hi'][0]) / 2, (kb['lo'][1] + kb['hi'][1]) / 2]
    far = ((pos[0] - mid[0]) ** 2 + (pos[1] - mid[1]) ** 2) ** 0.5
    e.check(cam != cam0 and pos[0] < mid[0] and pos[1] < mid[1] and far < 3000 and abs(ang[0] - 40) < 1 and abs(ang[1] - 45) < 1, f'«Показать» flies the camera to area 2 ({cam} → middle {mid})')
    e.shot('shown_dimmed')

# dimming: a pixel row through the view, inside area 2 vs outside of both
e.call(cmd='camera', pos=[50, -2100, 2700], ang=[55, 90])
e.settle(10)
p_dim = e.shot('dimmed')
e.call(cmd='cordon', op='off')
e.settle(10)
p_lit = e.shot('not_dimmed')
ctrl('z')
e.settle(10)


def png_rgb(p):
    import zlib
    data = open(p, 'rb').read()
    w, h = struct.unpack_from('>II', data, 16)
    ct = data[25]
    bpp = 4 if ct == 6 else 3
    idat = b''
    i = 8
    while i < len(data):
        ln, typ = struct.unpack_from('>I4s', data, i)
        if typ == b'IDAT':
            idat += data[i + 8:i + 8 + ln]
        i += 12 + ln
    raw = zlib.decompress(idat)
    stride = w * bpp
    rows, prev, o = [], bytearray(stride), 0
    for y in range(h):
        f = raw[o]; o += 1
        line = bytearray(raw[o:o + stride]); o += stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pp = a + b - c; pa, pb, pc = abs(pp - a), abs(pp - b), abs(pp - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line)); prev = line
    return w, h, bpp, rows


def lum(img, box):
    w, h, bpp, rows = img
    x0, y0, x1, y1 = [int(v) for v in box]
    s = n = 0
    for y in range(max(0, y0), min(h, y1), 3):
        r = rows[y]
        for x in range(max(0, x0), min(w, x1), 3):
            s += r[x * bpp] * 0.3 + r[x * bpp + 1] * 0.59 + r[x * bpp + 2] * 0.11
            n += 1
    return s / max(n, 1)


try:
    dim, lit = png_rgb(p_dim), png_rgb(p_lit)
    zw = dim[0] / WIN[0]
    # a patch of ground between the areas, south of the middle marker, and one in area 1 beside its marker
    pa, pb = scr([0, -200, g]), scr([A[0] - 150, A[1] - 150, g])
    out_box = [(pa[0] - 25) * zw, (pa[1] - 15) * zw, (pa[0] + 25) * zw, (pa[1] + 15) * zw]
    in_box = [(pb[0] - 25) * zw, (pb[1] - 15) * zw, (pb[0] + 25) * zw, (pb[1] + 15) * zw]
    lo_, li_ = lum(dim, out_box) / max(lum(lit, out_box), 1), lum(dim, in_box) / max(lum(lit, in_box), 1)
    # the shader takes 0.4 of the light outside; on screen, after sRGB, that is about 0.7
    e.check(lo_ < 0.8 and li_ > 0.95, f'outside the areas the view is dimmed, inside it is not (outside {lo_:.2f}, inside {li_:.2f} of the undimmed light)')
except Exception as ex:
    e.check(False, f'reading the shots for the dimming: {ex}')

# ---------------------------------------------------------------- the panel: shots and the text audit
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
panel_mark('cordon:area:1:remove')
e.settle(6)
time.sleep(0.2)
t = e.ui().get('texts') or {}
cut = [c for c in t.get('cut') or [] if True]
over = t.get('overlap') or []
size = os.environ.get('WF_WINDOW', 'default')
e.check(not cut and not over, f'the panel with two areas at {size}: no text cut or overlapping ({[c.get("text") for c in cut]} {[(o.get("a"), o.get("b")) for o in over]})')
e.shot(f'panel_{size}')
if LOOK:
    sys.exit(1 if e.done() else 0)

# ---------------------------------------------------------------- the file
ctrl('s')
e.check(until(lambda: not e.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
text1 = open(path, 'rb').read()
m = re.search(rb'cordons\s*\{.*?\n\}\r?\n', text1, re.S)
block = m.group(0).decode('utf-8') if m else ''
L = lst()
want = all(f'"name" "{k["name"]}"' in block for k in L) and block.count('\tcordon') == 2 and block.count('box') == 2
e.check(block.count('\r\n') in (0, block.count('\n')), 'the block has one kind of line end')
e.check('"active" "1"' in block and want, f'the file has Hammer\'s cordons block with both areas: {block[:400]!r}')
e.check(strip_block(text1) == strip_block(text0), 'every byte outside the block is as it was before')
n_steps = undo_len() - u0
for _ in range(n_steps):
    ctrl('z')
e.check(until(lambda: not lst(), 5), f'{n_steps} × Ctrl+Z takes every area step back')
ctrl('s')
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
e.check(open(path, 'rb').read() == text0, 'saved then, the file is byte for byte the one before the areas')
for _ in range(n_steps):
    ctrl('y')
e.check(until(lambda: len(lst()) == 2, 5) and lst() == L, f'{n_steps} × Ctrl+Y brings them all back')
ctrl('s')
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
e.check(open(path, 'rb').read() == text1, 'saved again, the same file as before the undo')

e.call(cmd='open', path=path, force=True)
e.wait_loaded()
e.settle(20)
r = until(lambda: lst(), 10)
e.check(r == L and cord().get('active'), f'reopened: the same areas, names and ticks ({[(x["name"], x["active"]) for x in r or []]})')

# ---------------------------------------------------------------- builds
root = os.path.dirname(os.path.abspath(uxlib.SHOTS))


def build(label, all_map=False):
    t0 = time.time()
    e.call(cmd='compile', op='dialog')
    go = until(lambda: e.ui().get('rects', {}).get('build:go'), 10)
    dm = e.ui().get('rects', {}).get('build:mode:draft')
    if dm:
        e.click(centre(dm), frames=6)
    note = e.ui().get('rects', {}).get('build:cordon')
    if all_map:
        a = until(lambda: e.ui().get('rects', {}).get('build:cordon:all'), 5)
        e.check(a is not None, 'the build dialog offers «Собирать всю карту»')
        if a:
            e.click(centre(a), frames=8)
            e.check(until(lambda: cord().get('active') is False, 5), '…and it switches the areas off')
        e.settle(6)
    e.shot(f'build_{label}')
    go = e.ui().get('rects', {}).get('build:go')
    if go:
        e.click(centre(go), frames=8)
    else:
        e.call(cmd='compile', op='start', mode='draft')
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status').get('job')
        if job and not job.get('running'):
            break
        time.sleep(1)
    took = time.time() - t0
    e.check(job and job.get('exit') == 0 and not job.get('error'), f'{label}: the build finished ({job and (job.get("mode"), job.get("exit"), job.get("error"))}, {took:.0f} s)')
    bsps = [p for p in glob.glob(root + '/**/*.bsp', recursive=True) if os.path.getmtime(p) > t0]
    lines = ' '.join(job.get('lines') or []) if job else ''
    leak = 'leak' in lines.lower() or any(os.path.getmtime(p) > t0 for p in glob.glob(root + '/**/*.lin', recursive=True))
    e.check(not leak, f'{label}: no leak')
    if not bsps:
        e.check(False, f'{label}: a BSP came out')
        return None, took, note
    data = open(max(bsps, key=os.path.getmtime), 'rb').read()

    def lump(i):
        ofs, ln = struct.unpack_from('<ii', data, 8 + i * 16)
        return data[ofs:ofs + ln]
    ents = [dict(re.findall(r'"([^"]+)" "([^"]*)"', x)) for x in re.findall(r'\{[^{}]*\}', lump(0).decode('latin1', 'replace'))]
    names = lump(43).decode('latin1', 'replace').upper()
    global REUSED
    REUSED = bool(job.get('reused'))
    return (ents, names), took, note


REUSED = False
res, t_area, note = build('areas')
e.check(note is not None, 'the build dialog says only the areas are built')
if res:
    ents, names = res
    tn = {x.get('targetname') for x in ents if x.get('classname') == 'info_target'}
    e.check(tn == {'mark_a', 'mark_b'}, f'BSP of the areas: markers A and B, not the one outside ({tn})')
    e.check(MATS.get('a', '?') in names and MATS.get('b', '?') in names and MATS.get('out', '?') not in names, 'BSP of the areas: the blocks inside both areas, not those outside')
    e.check('TOOLS/TOOLSSKYBOX' in names, 'BSP of the areas: sealed with sky walls')
    sp = [tuple(float(v) for v in x['origin'].split()) for x in ents if x.get('classname') == 'info_player_start']
    bx = [k['boxes'][0] for k in lst()]
    e.check(len(sp) == 1 and any(inside(sp[0], b) for b in bx), f'BSP of the areas: the player starts inside an area ({sp})')
res2, t_full, _ = build('whole', all_map=True)
if res2:
    ents, names = res2
    tn = {x.get('targetname') for x in ents if x.get('classname') == 'info_target'}
    e.check(tn == {'mark_a', 'mark_b', 'mark_out'}, f'BSP with «Собирать всю карту»: all three markers ({tn})')
    e.check(all(m in names for m in MATS.values()), 'BSP of the whole map: every block')
# a whole-map build of the same map left by an earlier run is taken again, and then it is no measure
if REUSED:
    print(f'  timing not compared: the whole-map build reused an earlier one ({t_area:.1f} s against {t_full:.1f} s)')
else:
    e.check(t_area < t_full, f'the areas build faster than the whole map ({t_area:.1f} s against {t_full:.1f} s)')
e.inp({'key': 'Escape'}, frames=4)

# ---------------------------------------------------------------- removed
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
n = undo_len()
cl = panel_mark('cordon:clear')
if e.check(cl is not None, '«Убрать все области» is on the panel'):
    e.click(centre(cl), frames=8)
    e.check(until(lambda: not lst(), 5) and undo_len() == n + 1, 'it removes every area, one step')
    stt = e.ui().get('rects', {}).get('cordon:state')
    e.check(stt is not None and not cord().get('build_boxes'), 'the panel says the whole map is built')
    e.shot('removed')
    ctrl('z')
    e.check(until(lambda: len(lst()) == 2, 5), 'Ctrl+Z brings both back')
rm = panel_mark('cordon:area:0:remove')
if e.check(rm is not None, 'each area has «Убрать»'):
    e.click(centre(rm), frames=8)
    e.check(until(lambda: len(lst()) == 1 and lst()[0]['name'] == 'Область 2', 5), 'it removes that one area only')
    rm = panel_mark('cordon:area:0:remove')
    if rm:
        e.click(centre(rm), frames=8)
    e.check(until(lambda: not lst(), 5) and not cord().get('build_boxes'), 'and the last one: nothing left to cut, the whole map is built')

# ---------------------------------------------------------------- a map with Hammer's own cordons
HAMMER = ("cordons\r\n{\r\n\t\"active\" \"1\"\r\n\tcordon\r\n\t{\r\n\t\t\"name\" \"cordon\"\r\n\t\t\"active\" \"1\"\r\n"
          "\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(-800 -200 -128)\"\r\n\t\t\t\"maxs\" \"(-400 200 1024)\"\r\n\t\t}\r\n"
          "\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(500 -200 -128)\"\r\n\t\t\t\"maxs\" \"(900 200 1024)\"\r\n\t\t}\r\n\t}\r\n"
          "\tcordon\r\n\t{\r\n\t\t\"name\" \"cordon2\"\r\n\t\t\"active\" \"0\"\r\n\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(-64 600 -128)\"\r\n"
          "\t\t\t\"maxs\" \"(128 800 512)\"\r\n\t\t}\r\n\t}\r\n}\r\n")
hp = os.path.join(os.path.dirname(path), 'hammer_cordons.vmf')
src = strip_block(text0).decode('utf-8')
open(hp, 'w', encoding='utf-8', newline='').write(src.replace('\r\n', '\n').replace('\n', '\r\n') + HAMMER)
e.call(cmd='open', path=hp, force=True)
e.wait_loaded()
e.settle(20)
h = until(lambda: lst(), 10) or []
e.check(len(h) == 2 and h[0]['name'] == 'cordon' and len(h[0]['boxes']) == 2 and h[1]['active'] is False and cord().get('active'), f'Hammer\'s cordons open as two areas, the first of two boxes, the second off ({[(x["name"], x["active"], len(x["boxes"])) for x in h]})')
e.check(len(cord().get('build_boxes') or []) == 2, 'its build takes the two boxes of the switched-on cordon')
e.shot('hammer_opened')
e.call(cmd='place', **{'class': 'info_target'}, pos=[0, 0, g + 16], ground=False)
ctrl('s')
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
t3 = open(hp, 'rb').read()
e.check(HAMMER.encode() in t3, 'another change saved: Hammer\'s block byte for byte as it was')

# ---------------------------------------------------------------- a block with things of its own
OWN = HAMMER.replace('\t\"active\" \"1\"\r\n\tcordon', '\t// written by hand\r\n\t\"active\" \"1\"\r\n\t\"note\" \"x\"\r\n\tcordon', 1).replace(
    '\t\t\"name\" \"cordon2\"\r\n', '\t\t\"name\" \"cordon2\"\r\n\t\t\"color\" \"0 255 0\"\r\n\t\teditor\r\n\t\t{\r\n\t\t\t\"visgroupid\" \"3\"\r\n\t\t}\r\n', 1)
e.check(OWN != HAMMER, 'the block with a comment, unknown keys and a nested block is made')
op_ = os.path.join(os.path.dirname(path), 'own_cordons.vmf')
open(op_, 'w', encoding='utf-8', newline='').write(src.replace('\r\n', '\n').replace('\n', '\r\n') + OWN)
e.call(cmd='open', path=op_, force=True)
e.wait_loaded()
e.settle(20)
until(lambda: len(lst()) == 2, 10)
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
t1 = panel_mark('cordon:area:1:on')
if e.check(t1 is not None and lst()[1]['active'] is False, 'the second area of that block is off, with its tick'):
    e.click(centre(t1), frames=8)
    e.check(until(lambda: lst()[1]['active'] is True, 5), 'ticked on')
    ctrl('s')
    until(lambda: not e.call(cmd='status').get('unsaved'), 30)
    t4 = open(op_, 'rb').read().decode('utf-8')
    want = OWN.replace('\t\t\"name\" \"cordon2\"\r\n\t\t\"color\" \"0 255 0\"\r\n\t\teditor\r\n\t\t{\r\n\t\t\t\"visgroupid\" \"3\"\r\n\t\t}\r\n\t\t\"active\" \"0\"',
                       '\t\t\"name\" \"cordon2\"\r\n\t\t\"color\" \"0 255 0\"\r\n\t\teditor\r\n\t\t{\r\n\t\t\t\"visgroupid\" \"3\"\r\n\t\t}\r\n\t\t\"active\" \"1\"', 1)
    e.check(want != OWN and want in t4, 'saved: the block as it was with that one tick changed — comment, unknown keys, nested block and CRLF kept')
    e.check(t4.replace(want, '') == src.replace('\r\n', '\n').replace('\n', '\r\n'), 'and nothing else in the file changed')
for f in (hp, op_):
    try:
        os.remove(f)
    except OSError:
        pass

# ---------------------------------------------------------------- an area across a long wall, a house and the ground
if not LOOK:
    d2 = new_map(e, 'cordx')
    e.settle(30)
    p2 = e.call(cmd='status').get('map')
    # a long wall right through the area, a house half in it, the ground under all of them
    e.try_call(cmd='brush', op='box', lo=[-1900, -16, g], hi=[1900, 16, g + 256], material='DEV/DEV_MEASUREWALL01A', detail=False)
    for lo, hi in (([400, 300, g], [1000, 316, g + 240]), ([400, 884, g], [1000, 900, g + 240]), ([400, 316, g], [416, 884, g + 240]), ([984, 316, g], [1000, 884, g + 240]), ([400, 300, g + 240], [1000, 900, g + 256])):
        e.try_call(cmd='brush', op='box', lo=lo, hi=hi, material='DEV/DEV_MEASUREGENERIC01B', detail=False)
    # wiring: a timer inside starts a relay outside, the relay a counter further out; a light out there is used too
    ids = {}
    for cls, nm, pos in (('logic_timer', 'tick_in', [0, -300, g + 32]), ('logic_relay', 'relay_out', [-2000, -1500, g + 32]), ('math_counter', 'count_out', [-2200, -1600, g + 32]), ('light', 'lamp_out', [-2000, -1700, g + 64])):
        r = e.call(cmd='place', **{'class': cls}, pos=pos, ground=False)
        ids[nm] = r.get('id') or (r.get('ids') or [None])[0]
        e.call(cmd='set', ids=[ids[nm]], kv={'targetname': nm})
    e.call(cmd='io', op='add', ent=ids['tick_in'], event='OnTimer', target='relay_out', input='Trigger')
    e.call(cmd='io', op='add', ent=ids['relay_out'], event='OnTrigger', target='count_out', input='Add', param='1')
    e.call(cmd='io', op='add', ent=ids['relay_out'], event='OnTrigger', target='lamp_out', input='TurnOn')
    AREA = ([-700, -700, -256], [700, 700, 1024])
    e.call(cmd='cordon', op='add', lo=AREA[0], hi=AREA[1])
    ctrl('s')
    until(lambda: not e.call(cmd='status').get('unsaved'), 30)
    res3, t3_, _ = build('across')
    if res3:
        ents, names = res3
        tn = {x.get('targetname'): x for x in ents if x.get('targetname')}
        e.check({'tick_in', 'relay_out', 'count_out'} <= set(tn) and 'lamp_out' not in tn, f'BSP: the timer inside, the relay and the counter it drives are in, the light out there is not ({sorted(tn)})')
        job = e.call(cmd='compile', op='status').get('job') or {}
        words = ((job.get('shown') or {}).get('area') or '')
        e.check('«lamp_out»' in words, f'the build window names what stayed out though the area uses it ({words})')
        data = open(max([q for q in glob.glob(root + '/**/*.bsp', recursive=True)], key=os.path.getmtime), 'rb').read()

        def lump2(i):
            ofs, ln = struct.unpack_from('<ii', data, 8 + i * 16)
            return data[ofs:ofs + ln]
        # the world's own box (model 0) reaches the wall's ends and the house's far side: kept whole, inside the sky
        mins = struct.unpack_from('<3f', lump2(14), 0)
        maxs = struct.unpack_from('<3f', lump2(14), 12)
        e.check(maxs[1] >= 900 and maxs[0] >= 1000, f'BSP: the house across the edge is whole ({mins} .. {maxs})')
        e.check(all(abs(v) <= 16384 for v in mins + maxs), 'BSP: inside the engine\'s edge')
        # and the sky walls stand right around them: 16 thick just past the wall's ends, not around the area alone
        # the ground under the area pulls in its patches, those under the grown room theirs: up to the map's
        # edge here, past the 1024 a block may grow it; the long wall then lies inside whole
        e.check(mins[0] <= -1900 and maxs[0] >= 1900 and abs(mins[0] + 2048 + 16) <= 0.5 and abs(maxs[0] - 2048 - 16) <= 0.5, f"BSP: the wall whole, the sky right past the ground's edge ({mins[0]} .. {maxs[0]})")
        e.check('«Область 1» расширена' in words and 'земля' in words and 'целиком' in words, f'the build window says the area was grown for the ground ({words})')
        for q in ('relay_out', 'count_out'):
            o = [float(v) for v in tn[q].get('origin', '0 0 0').split()]
            e.check(all(mins[k] < o[k] < maxs[k] for k in range(3)), f'BSP: {q} stands inside the sky ({o})')
    e.call(cmd='camera', pos=[-1800, -2600, 1500], ang=[30, 55])
    e.settle(10)
    e.shot('across_editor')

sys.exit(1 if e.done() else 0)
