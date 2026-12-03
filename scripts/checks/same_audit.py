"""Which block tools work on which kind of block, tried by real input on the sbhouse test map.

Every kind of block (plain boxes and slabs, «Строить» walls, floors, roofs and plinths, a block by outline, a
pipe, a cut half, a turned box, a func_detail box, a Hammer-written map) is made alone on its own copy of the
test map, in an editor of its own. Each tool of the card and of «Строить» is then tried on it by clicks, drags
and keys, judged by what it did to the map (brushes, openings, holes, owners, materials), and taken back with
Ctrl+Z before the next. A cell reads «works», «refuses: <the words shown>», «absent» (the button or tool is not
offered), «wrong: <what happened>» or «n/a: <why>». The table goes to <sandbox>/audit_before.md.

usage: same_audit.py [row ...]     (no rows: all of them; then the table from what is saved)
       same_audit.py --table       (only the table, from the rows already run)"""
import json, math, os, re, sys, time
from hlib import *

OUT = W + '/same_audit'
os.makedirs(OUT, exist_ok=True)
REPORT = SB + '/' + os.environ.get('WF_AUDIT_NAME', 'audit_before.md')
M = 52.4934
X0 = -600
TOP, END, OUTM, INN = 'WOOD/WOODFLOOR001', 'CONCRETE/CONCRETEWALL001', 'BRICK/BRICKWALL001', 'PLASTER/PLASTERWALL001'
MATS = {'top': TOP, 'end': END, 'py': INN, 'my': OUTM}

ROWS = [
    ('box', 'plain box in the world, 256×12×136'),
    ('slab', 'plain slab, 256×256×16'),
    ('bigbox', 'plain big box, 200×160×240'),
    ('hwall', '«Строить» wall'),
    ('hfloor', '«Строить» floor'),
    ('hroof', '«Строить» roof slope'),
    ('hplinth', '«Строить» plinth'),
    ('outline', 'block by outline (L)'),
    ('pipe', 'pipe'),
    ('cuthalf', 'half of a block cut by a line'),
    ('turned', 'plain box turned 30°'),
    ('detail', 'the box as func_detail'),
    ('foreign', 'wall of a Hammer-written map'),
]
COLS = [
    ('cutout', '«Проём…» (card)'),
    ('house_op', '«Строить» → «Проём» in a wall'),
    ('roof_hatch', 'roof window / hatch'),
    ('hole', '«Отверстие…»'),
    ('clip', '«Отрезать по линии»'),
    ('bevel', '«Срезать угол»'),
    ('shapecut', '«Вырезать форму…»'),
    ('decal', '«Наклейка»'),
    ('faces', '«Материал и текстура…»'),
    ('arrange', '«Расставить» mirror / spread'),
    ('ring', '«Копии по кругу…»'),
    ('card_size', '⟲ 90° / «Ширина»'),
    ('grip', 'top grip drag'),
    ('alt', 'Alt height drag'),
    ('kind', '«Сделать основой / деталью»'),
    ('mech', 'mechanism: door / lift'),
    ('outline_edit', '«Править углы»'),
    ('house_edit', '«Строить» → «Править»'),
    ('ladder', '«Приставить лестницу…»'),
    ('rope', 'rope ends'),
]


# ------------------------------------------------------------------------------------------ the maps

def solid(sid, faces):
    """A solid from (three plane points, material) per side, points as Hammer writes them."""
    t = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
    for i, (pl, m) in enumerate(faces):
        t += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid + 1 + i}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{m}"\n'
              '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 0 -1 0] 0.25"\n\t\t\t"rotation" "0"\n'
              '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n')
    return t + '\t}\n'


def box_faces(x0, y0, z0, x1, y1, z1, mats=MATS, f=lambda p: p):
    def P(*p):
        q = f(p)
        return '(' + ' '.join(fmt(c) for c in q) + ')'
    return [(f'{P(x0, y1, z1)} {P(x1, y1, z1)} {P(x1, y0, z1)}', mats['top']),
            (f'{P(x0, y0, z0)} {P(x1, y0, z0)} {P(x1, y1, z0)}', mats['top']),
            (f'{P(x0, y1, z1)} {P(x0, y0, z1)} {P(x0, y0, z0)}', mats['end']),
            (f'{P(x1, y0, z1)} {P(x1, y1, z1)} {P(x1, y1, z0)}', mats['end']),
            (f'{P(x1, y1, z1)} {P(x0, y1, z1)} {P(x0, y1, z0)}', mats['py']),
            (f'{P(x0, y0, z1)} {P(x1, y0, z1)} {P(x1, y0, z0)}', mats['my'])]


def fmt(c):
    c = round(c, 3)
    return str(int(c)) if c == int(c) else f'{c:.3f}'.rstrip('0')


def turn30(p):
    a = math.radians(30)
    x, y = p[0] - X0, p[1] - 6
    return (X0 + x * math.cos(a) - y * math.sin(a), 6 + x * math.sin(a) + y * math.cos(a), p[2])


WALL = (-728, 0, 0, -472, 12, 136)
HELPERS = [(95001, (-1100, 0, 0, -1068, 32, 32)), (95101, (-40, 0, 0, -8, 32, 32))]


def write_map(row, path):
    src = open(TESTMAP, encoding='utf-8', newline='').read()
    nl = '\r\n' if '\r\n' in src else '\n'
    src = src.replace('\r\n', '\n')
    world, ents = '', ''
    for sid, b in HELPERS:
        world += solid(sid, box_faces(*b, mats={k: END for k in MATS}))
    if row == 'box':
        world += solid(90001, box_faces(*WALL))
    elif row == 'slab':
        world += solid(90001, box_faces(-728, 0, 0, -472, 256, 16))
    elif row == 'bigbox':
        world += solid(90001, box_faces(-700, 0, 0, -500, 160, 240))
    elif row == 'cuthalf':
        world += solid(90001, box_faces(-728, 0, 0, -472, 64, 136))
    elif row == 'turned':
        world += solid(90001, box_faces(*WALL, f=turn30))
    elif row == 'detail':
        ents += 'entity\n{\n\t"id" "90500"\n\t"classname" "func_detail"\n' + solid(90001, box_faces(*WALL)) + '}\n'
    i = src.index('"skyname"')
    i = src.index('\n', i) + 1
    src = src[:i] + world + src[i:]
    j = src.index('cameras\n')
    src = src[:j] + ents + src[j:]
    open(path, 'w', encoding='utf-8', newline='').write(src.replace('\n', nl))


def write_foreign(path):
    """A map as Hammer itself writes one: its own ground and sky, editor blocks in every solid, no keys of ours."""
    n = [100]

    def nid():
        n[0] += 1
        return n[0]

    def hsolid(b, mat):
        sid = nid()
        t = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
        for pl, m in box_faces(*b, mats={k: mat for k in MATS}):
            t += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{nid()}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{m}"\n'
                  '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 0 -1 0] 0.25"\n\t\t\t"rotation" "0"\n'
                  '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n')
        return t + '\t\teditor\n\t\t{\n\t\t\t"color" "0 144 233"\n\t\t\t"visgroupshown" "1"\n\t\t\t"visgroupautoshown" "1"\n\t\t}\n\t}\n'
    R, S = 2048, 'TOOLS/TOOLSSKYBOX'
    w = hsolid((-R, -R, -64, R, R, 0), 'NATURE/DIRTFLOOR006A')
    for b in [(-R - 16, -R, -64, -R, R, 1024), (R, -R, -64, R + 16, R, 1024), (-R, -R - 16, -64, R, -R, 1024),
              (-R, R, -64, R, R + 16, 1024), (-R - 16, -R - 16, 1024, R + 16, R + 16, 1040), (-R - 16, -R - 16, -80, R + 16, R + 16, -64)]:
        w += hsolid(b, S)
    for sid, b in HELPERS:
        w += hsolid(b, 'CONCRETE/CONCRETEWALL001')
    wall = n[0] + 1
    w += hsolid(WALL, 'BRICK/BRICKWALL001')
    vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "9540"\n\t"mapversion" "12"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           'visgroups\n{\n}\nviewsettings\n{\n\t"bSnapToGrid" "1"\n\t"bShowGrid" "1"\n\t"bShowLogicalGrid" "0"\n\t"nGridSpacing" "16"\n\t"bShow3DGrid" "0"\n}\n'
           f'world\n{{\n\t"id" "1"\n\t"mapversion" "12"\n\t"classname" "worldspawn"\n\t"detailmaterial" "detail/detailsprites"\n\t"detailvbsp" "detail.vbsp"\n\t"maxpropscreenwidth" "-1"\n\t"skyname" "sky_day01_01"\n{w}}}\n'
           f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-256 -256 16"\n\teditor\n\t{{\n\t\t"color" "0 255 0"\n\t\t"visgroupshown" "1"\n\t\t"visgroupautoshown" "1"\n\t\t"logicalpos" "[0 0]"\n\t}}\n}}\n'
           f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "light_environment"\n\t"_light" "255 255 255 200"\n\t"_ambient" "128 128 128 50"\n\t"angles" "-50 30 0"\n\t"pitch" "-50"\n\t"origin" "0 0 512"\n\teditor\n\t{{\n\t\t"color" "220 30 220"\n\t\t"visgroupshown" "1"\n\t\t"visgroupautoshown" "1"\n\t\t"logicalpos" "[0 500]"\n\t}}\n}}\n'
           'cameras\n{\n\t"activecamera" "-1"\n}\ncordons\n{\n\t"active" "0"\n}\n')
    open(path, 'w', encoding='utf-8', newline='\r\n').write(vmf)
    return wall


# ------------------------------------------------------------------------------------------ input

ed = None


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def send(*steps, frames=4):
    ed.inp(*steps, frames=frames)


def wait(cond, secs=6.0):
    t0 = time.time()
    while time.time() - t0 < secs:
        try:
            if cond():
                return True
        except RuntimeError:
            pass
        ed.settle(2)
    return bool(cond())


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    send({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def esc():
    send({'key': 'Escape'}, frames=4)


def ui():
    return ed.ui() or {}


def rects():
    return ui().get('rects') or {}


def has(mark, secs=2.0):
    return wait(lambda: mark in rects(), secs)


def cclick(name, frames=8):
    """A button of the side card, scrolled into the card's view first."""
    if not has(name, 4):
        raise LookupError(name)
    for _ in range(30):
        rs = rects()
        r, w = rs.get(name), rs.get('card:view') or rs.get('build:view')
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            break
        up = r is not None and r[1] < w[1] + 2
        send({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wait': 2}, {'wheel': 2 if up else -2}, frames=6)
    r = rects().get(name)
    ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def press_chip(name):
    """A chip that acts on the press."""
    if not has(name, 4):
        raise LookupError(name)
    r = rects()[name]
    send({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'press': 'left'}, {'release': 'left'}, frames=6)


def type_into(mark, value):
    cclick(mark, frames=3)
    send({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'}, frames=8)


def at(p, frames=6):
    q = px(p)[0]
    send({'move': [q[0] + 6, q[1] + 4]}, {'wait': 2}, {'move': q}, {'wait': 4}, frames=frames)
    return q


def click_w(p, shift=False):
    q = at(p)
    if shift:
        send({'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    else:
        send({'click': 'left'}, frames=8)
    return q


def drag_w(a, b, release=True, frames=16):
    qa, qb = px(a, b)
    steps = [{'move': [qa[0] + 5, qa[1] + 5]}, {'wait': 2}, {'move': qa}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': qb, 'frames': frames}}, {'wait': 4}]
    if release:
        steps.append({'release': 'left'})
    send(*steps, frames=8)


def binfo():
    return ed.call(cmd='brush', op='info')


def status():
    return ed.call(cmd='status')


def undo_n():
    return status()['undo']


def hinfo():
    return ed.house(op='info')


def said():
    """What the editor says right now: the toast and the status line."""
    u = ui()
    return ' / '.join(x for x in [u.get('toast'), u.get('status_msg')] if x and x != 'Готово')


def text(i):
    ok, r = ed.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def shot(row, col):
    ed.shot(f'{row}_{col}')


# ------------------------------------------------------------------------------------------ the row

class Row:
    """The block under test: where its front and top are, the camera that sees them, the ids it starts as."""

    def __init__(self, key):
        self.key = key
        self.cam = ([X0, -560, 190], [12, 90])
        self.n = [0, -1, 0]
        self.house = None
        self.ids = []

    def setup(self):
        k = self.key
        g = {'box': WALL, 'detail': WALL, 'foreign': WALL, 'slab': (-728, 0, 0, -472, 256, 16), 'bigbox': (-700, 0, 0, -500, 160, 240)}.get(k)
        if g:
            self.span = g
        if k == 'slab':
            self.cam = ([X0, -420, 260], [32, 90])
        if k == 'bigbox':
            self.cam = ([X0, -600, 260], [14, 90])
        if k in ('box', 'detail', 'slab', 'bigbox', 'turned', 'cuthalf'):
            self.ids = [90001]
        if k == 'foreign':
            self.ids = [FOREIGN_WALL]
        if k == 'turned':
            self.cam = (list(turn30((X0, -554, 190))), [12, 120])
            self.n = [math.sin(math.radians(30)), -math.cos(math.radians(30)), 0]
        if k == 'cuthalf':
            ed.call(cmd='brush', op='select', ids=[90001])
            r = ed.call(cmd='brush', op='clip', lo=[-560, 0, 136], hi=[-640, 64, 136], keep='both')
            pieces = r.get('pieces') or []
            self.ids = [p for p in pieces if (text(p) or '').count('-728') > 0] or pieces[:1]
            self.span = (-728, 0, 0, -560, 64, 136)
        if k == 'outline':
            pts = [[-728, 0, 0], [-472, 0, 0], [-472, 64, 0], [-600, 64, 0], [-600, 192, 0], [-728, 192, 0]]
            self.ids = ed.call(cmd='brush', op='outline', **{'from': pts}, dist=136)['created']
            self.span = (-728, 0, 0, -472, 64, 136)
        if k == 'pipe':
            self.ids = ed.call(cmd='brush', op='round', lo=[-700, 0, 0], hi=[-500, 200, 136], shape='pipe')['created']
            b = binfo()['bounds']
            self.span = (b[0][0], b[0][1], b[0][2], b[1][0], b[1][1], b[1][2])
        if k.startswith('h'):
            if ed.rect('tool:Стена') is None:
                ed.click('group:build')
            ed.click('tool:Стена')
            ed.house(op='settings', plinth=(k == 'hplinth'))
            if k in ('hwall', 'hplinth'):
                self.house = ed.house(op='wall', a=[-728, 6], b=[-472, 6])['ent']
            elif k == 'hfloor':
                self.house = ed.house(op='slab', kind='floor', a=[-728, 0], b=[-472, 256])['ents'][0]
                self.cam = ([X0, -420, 260], [32, 90])
            elif k == 'hroof':
                ed.house(op='room', a=[-760, 0], b=[-440, 192], floor=False, ceiling=False)
                r = ed.house(op='roof', at=[X0, 96], kind='gable')
                self.house = r['ents'][0]
                self.cam = ([X0, -520, 420], [26, 90])
            if k == 'hplinth':
                self.house = next(p['ent'] for p in hinfo()['parts'] if p['kind'] == 'found')
            ed.call(cmd='tool', name='select')
            esc()
        cam(*self.cam)

    def part(self):
        # by kind, not by entity: an undo can bring a part back under a new entity
        want = {'hwall': 'wall', 'hplinth': 'found', 'hfloor': 'floor', 'hroof': 'roof'}.get(self.key)
        return next((p for p in hinfo()['parts'] if p['kind'] == want), None) if want else None

    def geom(self):
        # a cut can release a built part into plain blocks; aim where it stood
        p = self.part()
        if p:
            self.last = p
        return p or getattr(self, 'last', None)

    def solids(self):
        p = self.part()
        return p['solids'] if p else self.ids

    def front(self, u, v):
        """A point on the face turned to the camera: u across, v up, both 0..1."""
        k = self.key
        if k == 'turned':
            return turn30((-728 + 256 * u, -0.5, 136 * v))
        if k in ('hwall', 'hplinth', 'hfloor'):
            p = self.geom()
            if k == 'hwall':
                y = p['a'][1] - p['t'] / 2
                return (min(p['a'][0], p['b'][0]) + abs(p['b'][0] - p['a'][0]) * u, y - 0.5, p['base'] + (p['top'] - p['base']) * v)
            xs = [q[0] for q in p['poly']]
            y = min(q[1] for q in p['poly'])
            z0, z1 = max(p['z'][0], 0.0), p['z'][1]
            return (min(xs) + (max(xs) - min(xs)) * u, y - 0.5, z0 + (z1 - z0) * v)
        if k == 'hroof':
            return self.top(u, 0.3 + 0.4 * v)
        if k == 'pipe':
            x0, y0, z0, x1, y1, z1 = self.span
            return ((x0 + x1) / 2 + (u - 0.5) * 48, y0 - 0.5, z0 + (z1 - z0) * v)
        x0, y0, z0, x1, y1, z1 = self.span
        return (x0 + (x1 - x0) * u, y0 - 0.5, z0 + (z1 - z0) * v)

    def top(self, u, w):
        """A point on the top: u across, w from the front back."""
        k = self.key
        if k == 'turned':
            return turn30((-728 + 256 * u, 12 * w, 136.5))
        if k == 'hroof':
            p = self.geom()
            xs = [q[0] for q in p['poly']]
            ys = [q[1] for q in p['poly']]
            d = (max(ys) - min(ys)) / 2
            y = min(ys) + d * w
            return (min(xs) + (max(xs) - min(xs)) * u, y, p['z'] + 8 + (y - min(ys)) * math.tan(math.radians(p['pitch'])))
        if k in ('hwall',):
            p = self.geom()
            return (min(p['a'][0], p['b'][0]) + abs(p['b'][0] - p['a'][0]) * u, p['a'][1] - p['t'] / 2 + p['t'] * w, p['top'] + 0.5)
        if k in ('hplinth', 'hfloor'):
            p = self.geom()
            xs = [q[0] for q in p['poly']]
            ys = [q[1] for q in p['poly']]
            return (min(xs) + (max(xs) - min(xs)) * u, min(ys) + (max(ys) - min(ys)) * w, p['z'][1] + 0.5)
        if k == 'pipe':
            x0, y0, z0, x1, y1, z1 = self.span
            return ((x0 + x1) / 2 + (u - 0.5) * 60, y0 + 8, z1 + 0.5)
        x0, y0, z0, x1, y1, z1 = self.span
        return (x0 + (x1 - x0) * u, y0 + (y1 - y0) * w, z1 + 0.5)

    def aim(self):
        return self.top(0.5, 0.5) if self.key in ('slab', 'hfloor', 'hroof') else self.front(0.5, 0.5)


R = None
FOREIGN_WALL = None


def pick(p=None, structure=False):
    """«Выбор» and a click on the block: what the click picked."""
    esc()
    esc()
    ed.call(cmd='tool', name='select')
    ed.settle(3)
    cam(*R.cam)
    click_w(p or R.aim())
    wait(lambda: binfo()['selected'] > 0, 3)
    return binfo()['ids']


def own_solids():
    """The solids of the row now: a pick at its aim point."""
    return pick()


def restore(base):
    esc()
    esc()
    ed.call(cmd='tool', name='select')
    for _ in range(12):
        if undo_n() <= base:
            break
        ctrl('z')
    if undo_n() != base:
        raise RuntimeError(f'undo did not get back to {base}: {undo_n()}')
    ed.call(cmd='brush', op='clear')


def plural(ids):
    return f'{len(ids)} brush' + ('es' if len(ids) != 1 else '')


# ------------------------------------------------------------------------------------------ the cells

def c_cutout(row):
    ids = pick()
    if not ids:
        return 'wrong: a click does not pick the block'
    if 'brush:cut' not in rects():
        return 'absent'
    n0, b0 = undo_n(), binfo()['brushes']
    cclick('brush:cut')
    wait(lambda: (ui().get('cut') or {}).get('shape'), 5)
    press_chip('cut:shape:rect')
    if row in ('slab', 'hfloor', 'hroof'):
        drag_w(R.top(0.38, 0.3), R.top(0.62, 0.7), release=False)
    else:
        drag_w(R.front(0.38, 0.25), R.front(0.62, 0.7), release=False)
    mid = ui().get('cut') or {}
    send({'release': 'left'}, frames=10)
    ed.settle(8)
    c = ui().get('cut') or {}
    cuts = binfo().get('cuts') or []
    if undo_n() > n0 and (cuts or binfo()['brushes'] > b0):
        return f'works ({len(cuts)} opening on the card, {binfo()["brushes"] - b0:+d} brushes)'
    why = c.get('last') or mid.get('why') or said()
    return f'refuses: {why}' if why else f'wrong: nothing cut, no reason shown (drag {mid.get("rect")})'


def build_tool(seg):
    esc()
    esc()
    ed.call(cmd='tool', name='select')
    if ed.rect('tool:Стена') is None:
        ed.click('group:build')
    ed.click('tool:Стена')
    ed.click(seg)
    cam(*R.cam)


def wall_openings():
    p = R.part()
    if R.key.startswith('h'):
        return p.get('openings') if p and p['kind'] == 'wall' else None
    # a plain block: the wall it became, or the hole cut through it as it is
    return sum(x.get('openings', 0) for x in hinfo()['parts'] if x['kind'] == 'wall') + sum(1 for i in R.ids if text(i) is None)


def slab_holes(kind):
    p = R.part()
    if R.key.startswith('h'):
        return len(p.get('holes') or []) if p else None
    return sum(len(x.get('holes') or []) for x in hinfo()['parts'] if x['kind'] == kind)


def c_house_op(row):
    build_tool('seg:Проём')
    out = []
    kinds = ['door', 'window', 'arch', 'gate'] if row == 'hwall' else ['door']
    for k in kinds:
        n0 = undo_n()
        ed.click(f'build:op:{k}')
        at(R.front(0.5, 0.3 if k != 'window' else 0.55))
        i = hinfo()
        o0 = wall_openings()
        send({'click': 'left'}, frames=10)
        ed.settle(6)
        o1 = wall_openings()
        if undo_n() > n0 and o1 is not None and o0 is not None and o1 > o0:
            out.append(f'{k} works')
            ctrl('z')
        else:
            out.append(f'{k} refuses: {i.get("error") or i.get("hint")}')
            if k == kinds[0]:
                shot(row, 'house_op')
    if row == 'hwall':
        n0 = undo_n()
        ed.click('build:op:door')
        if has('build:op_leaf', 2):
            ed.click('build:op_leaf')
        leaf = hinfo().get('op_leaf')
        at(R.front(0.5, 0.3))
        i = hinfo()
        send({'click': 'left'}, frames=10)
        ed.settle(6)
        p = R.part()
        ops = p.get('ops') or []
        if undo_n() > n0 and any(o.get('leaf') for o in ops):
            out.append('door with leaf works')
            ctrl('z')
        else:
            out.append(f'leaf ({leaf}) refuses: {i.get("error") or said()}')
        if leaf:
            ed.click('build:op_leaf')
    if row != 'hwall' and all('refuses' in x for x in out):
        return f'refuses: «{hinfo().get("hint")}» (window, arch, gate: the same check)'
    return '; '.join(out)


def c_roof_hatch(row):
    if row in ('box', 'detail', 'foreign', 'turned', 'cuthalf', 'hwall', 'pipe', 'outline'):
        return 'n/a: a wall-like block has no roof or floor to open (its top is a wall top)'
    build_tool('seg:Проём')
    out = []
    ed.click('build:op:door')
    n0 = undo_n()
    at(R.top(0.5, 0.5))
    i = hinfo()
    h0 = slab_holes('floor')
    send({'click': 'left'}, frames=10)
    ed.settle(6)
    h1 = slab_holes('floor')
    if undo_n() > n0 and h0 is not None and h1 > h0:
        out.append('hatch works')
        ctrl('z')
    else:
        out.append(f'hatch refuses: «{i.get("error") or i.get("hint")}»')
        shot(row, 'hatch')
    ed.click('build:op:roof_window')
    n0 = undo_n()
    at(R.top(0.5, 0.5))
    i = hinfo()
    h0 = slab_holes('roof')
    send({'click': 'left'}, frames=10)
    ed.settle(6)
    h1 = slab_holes('roof')
    if undo_n() > n0 and h0 is not None and h1 > h0:
        out.append('roof window works')
        ctrl('z')
    else:
        out.append(f'roof window refuses: «{i.get("error") or i.get("hint")}»')
        shot(row, 'roof_window')
    return '; '.join(out)


def shape_ui():
    return ui().get('shape') or {}


def c_hole(row):
    ids = pick()
    if 'brush:hole' not in rects():
        return 'absent'
    n0, b0 = undo_n(), binfo()['brushes']
    cclick('brush:hole')
    wait(lambda: shape_ui().get('hole') is True, 5)
    c = R.front(0.5, 0.5)
    width = math.dist(R.front(0, 0.5), R.front(1, 0.5))
    e = R.front(0.5 + 16 / max(1.0, width), 0.5)
    if row in ('slab', 'hfloor', 'hroof'):
        c, e = R.top(0.5, 0.5), R.top(0.56, 0.5)
    drag_w(c, e)
    ok = wait(lambda: (shape_ui().get('preview') or 0) > 0, 4)
    s = shape_ui()
    if not ok:
        return f'refuses: {s.get("why") or s.get("last") or said() or "no preview, no reason"}'
    if has('hole:through', 2):
        cclick('hole:through')
    cclick('hole:go')
    wait(lambda: undo_n() > n0, 4)
    if undo_n() > n0 and binfo()['brushes'] > b0:
        return f'works ({binfo()["brushes"] - b0:+d} brushes)'
    s = shape_ui()
    return f'refuses: {s.get("why") or s.get("last") or said()}'


def c_clip(row):
    pick()
    if 'brush:clip' not in rects():
        return 'absent'
    n0, b0 = undo_n(), binfo()['brushes']
    cclick('brush:clip')
    wait(lambda: ui().get('tool') == 'Clip', 4)
    if row in ('slab', 'hfloor', 'hroof'):
        a, b = R.top(0.5, 0.1), R.top(0.5, 0.9)
    else:
        a, b = R.front(0.5, 0.1), R.front(0.5, 0.9)
    for p in (a, b):
        stage = (ui().get('cutline') or {}).get('stage')
        click_w(p)
        wait(lambda: (ui().get('cutline') or {}).get('stage') != stage, 3)
    c = ui().get('cutline') or {}
    if c.get('stage') != 2:
        return f'refuses: {c.get("why") or c.get("last") or said() or "the line does not take"}'
    send({'key': 'Enter'}, frames=10)
    wait(lambda: undo_n() > n0, 4)
    if undo_n() > n0 and binfo()['brushes'] > b0:
        return f'works ({binfo()["brushes"] - b0:+d} brushes)'
    c = ui().get('cutline') or {}
    return f'refuses: {c.get("why") or c.get("last") or said()}'


def c_bevel(row):
    ids = pick()
    if 'brush:bevel' not in rects():
        return 'absent'
    t0 = {i: text(i) for i in ids}
    n0 = undo_n()
    cclick('brush:bevel')
    wait(lambda: ui().get('tool') == 'Bevel', 4)
    if row == 'hroof':
        e0, e1 = R.top(0.5, 0.02), R.top(0.5, 0.1)
    else:
        e0 = R.front(0.5, 1.0)
        e0 = (e0[0], e0[1], e0[2] - 0.5)
        h = R.front(0.5, 1.0)[2] - R.front(0.5, 0.0)[2]
        e1 = R.front(0.5, 1.0 - 8.0 / max(h, 1))
    at(e0)
    b = ui().get('bevel') or {}
    if b.get('hover') is None:
        return f'refuses: {b.get("why") or b.get("last") or said() or "no edge lights up under the pointer"}'
    drag_w(e0, e1, frames=14)
    wait(lambda: undo_n() > n0, 4)
    if undo_n() > n0:
        now = own_solids()
        changed = any(text(i) != t0.get(i) for i in set(now) | set(ids))
        return 'works' if changed else 'wrong: an undo step but the block reads the same'
    b = ui().get('bevel') or {}
    return f'refuses: {b.get("why") or b.get("last") or said() or "nothing cut"}'


def c_shapecut(row):
    pick()
    if 'brush:shapecut' not in rects():
        return 'absent'
    n0, b0 = undo_n(), binfo()['brushes']
    cclick('brush:shapecut')
    wait(lambda: bool(shape_ui()), 5)
    press_chip('shape:kind:rect')
    if row in ('slab', 'hfloor', 'hroof'):
        a, b = R.top(0.5, 0.5), R.top(0.62, 0.7)
    else:
        a, b = R.front(0.5, 0.5), R.front(0.62, 0.7) if row != 'pipe' else R.front(0.9, 0.7)
    drag_w(a, b)
    ok = wait(lambda: (shape_ui().get('preview') or 0) > 0, 4)
    s = shape_ui()
    if not ok:
        return f'refuses: {s.get("why") or s.get("last") or said() or "no outline, no reason"}'
    cclick('shape:do:hole')
    wait(lambda: undo_n() > n0, 4)
    if undo_n() > n0 and binfo()['brushes'] > b0:
        return f'works ({binfo()["brushes"] - b0:+d} brushes)'
    s = shape_ui()
    return f'refuses: {s.get("why") or s.get("last") or said()}'


def decals():
    return ed.call(cmd='decal', op='info')['overlays']


def c_decal(row):
    pick()
    if 'bar:decal' not in rects():
        return 'absent'
    ed.click('bar:decal', frames=8)
    wait(lambda: (ui().get('decal') or {}).get('shown', 0) > 0, 8)
    d = ui().get('decal') or {}
    if not d.get('material'):
        found = ed.call(cmd='decal', op='materials')['found']
        mat = found[0]
        cclick('decal:search', frames=4)
        send({'text': mat.split('/')[-1]}, frames=8)
        if has(f'decal:mat:{mat}', 4):
            cclick(f'decal:mat:{mat}')
    n0, k0 = undo_n(), len(decals())
    if row in ('slab', 'hfloor', 'hroof'):
        drag_w(R.top(0.5, 0.5), R.top(0.6, 0.55))
    else:
        drag_w(R.front(0.5, 0.5), R.front(0.6 if row != 'pipe' else 0.9, 0.55))
    wait(lambda: len(decals()) > k0, 4)
    got = decals()
    if len(got) > k0:
        new = got[-1]
        return 'works' + ('' if new.get('sides') else ' (but bound to no face)') + (' (lost)' if new.get('lost') else '')
    d = ui().get('decal') or {}
    return f'refuses: {d.get("last") or said() or "nothing laid"}'


def mats_of(ids):
    out = []
    for i in ids:
        out += [m.upper() for m in re.findall(r'"material" "([^"]*)"', text(i) or '')]
    return out


def c_faces(row):
    ids = pick()
    if 'brush:faces' not in rects():
        return 'absent'
    before = mats_of(ids)
    n0 = undo_n()
    cclick('brush:faces')
    wait(lambda: ui().get('tool') == 'Faces', 4)
    if not has('face:paint', 3):
        return 'absent: no «Кисть» on the faces card'
    cclick('face:paint')
    if not has('mat:search', 3) and 'face:browse' in rects():
        cclick('face:browse', frames=10)
    if has('mat:search', 5):
        cclick('mat:search', frames=4)
        send({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'metalwall'}, frames=10)
        wait(lambda: any(k.startswith('mat:') and k not in ('mat:search', 'mat:only_map') for k in rects()), 8)
        tiles = [k for k in rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map')]
        fresh = [k for k in tiles if k[4:].upper() not in before]
        if not fresh and 'mat:only_map' in rects():
            # a map that holds few materials shows only its own at first
            cclick('mat:only_map', frames=10)
            wait(lambda: any(k.startswith('mat:') and k[4:].upper() not in before and k not in ('mat:search', 'mat:only_map') for k in rects()), 8)
            fresh = [k for k in rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map') and k[4:].upper() not in before]
        tiles = fresh
        if not tiles:
            return f'not covered: no tile other than the block''s own ({sorted(set(before))}) in the browser'
        cclick(tiles[0])
    paint = (ed.call(cmd='face', op='info').get('paint') or '').upper()
    cam(*R.cam)
    click_w(R.aim())
    wait(lambda: undo_n() > n0, 4)
    now = own_solids()
    after = mats_of(now)
    if paint and paint in after and paint not in before:
        return 'works'
    if undo_n() > n0:
        return f'wrong: an undo step but no face wears {paint}'
    return f'refuses: {said() or "nothing painted"} (brush {paint or "none"}, tool {ui().get("tool")})'


def centre_x(ids):
    b = binfo()['bounds']
    return (b[0][0] + b[1][0]) / 2


def c_arrange(row):
    out = []
    ids = pick()
    if 'bar:arrange' not in rects():
        return 'absent'
    t0 = {i: text(i) for i in ids}
    n0 = undo_n()
    ed.click('bar:arrange', frames=6)
    if not has('arrange:sel.mirror_x', 3):
        out.append('mirror absent')
    else:
        ed.click('arrange:sel.mirror_x', frames=10)
        wait(lambda: undo_n() > n0, 4)
        if undo_n() > n0:
            now = own_solids()
            out.append('mirror works' + ('' if any(text(i) != t0.get(i) for i in set(now) | set(ids)) else ' (symmetric: reads the same)'))
        else:
            out.append(f'mirror refuses: {said()}')
        restore(n0)
    # the block between two small helpers: spread evenly along X moves it
    far = ([X0 + 40, -1500, 420], [12, 90])
    esc()
    ed.call(cmd='tool', name='select')
    cam(*far)
    click_w(R.aim())
    mine = binfo()['ids']
    click_w((-1084, -0.5, 16), shift=True)
    click_w((-24, -0.5, 16), shift=True)
    sel = binfo()
    if len(sel['ids']) < len(mine) + 2:
        return '; '.join(out + [f'spread: wrong: the clicks picked {sel["ids"]}'])
    b0 = mine
    x0 = ed.call(cmd='brush', op='select', ids=b0)['bounds']
    ed.call(cmd='brush', op='select', ids=sel['ids'])
    n0 = undo_n()
    ed.click('bar:arrange', frames=6)
    if not has('arrange:sel.spread_x', 3):
        out.append('spread absent')
    else:
        ed.click('arrange:sel.spread_x', frames=10)
        wait(lambda: undo_n() > n0, 4)
        cam(*R.cam)
        now = pick()
        x1 = binfo()['bounds']
        if undo_n() > n0 and abs((x1[0][0] - x0[0][0])) > 1:
            out.append(f'spread works (moved {x1[0][0] - x0[0][0]:+.0f})')
        elif undo_n() > n0:
            out.append(f'spread wrong: an undo step, the block did not move ({x0[0][0]} -> {x1[0][0]})')
        else:
            out.append(f'spread refuses: {said()}')
    return '; '.join(out)


def c_ring(row):
    pick()
    if not has('repeat:ring', 3):
        return 'absent'
    n0, b0 = undo_n(), binfo()['brushes']
    cclick('repeat:ring', frames=6)
    if not has('repeat:ring_wait', 3):
        return f'refuses: {said() or "the ring does not ask for a centre"}'
    click_w((X0 + 150, -150, 0))
    if not has('repeat:ring_done', 3):
        return f'refuses: {said() or "the click on the map sets no centre"}'
    if has('repeat:round', 3):
        type_into('repeat:round', 3)
    cclick('repeat:ring_done', frames=10)
    wait(lambda: undo_n() > n0, 4)
    if undo_n() > n0 and binfo()['brushes'] > b0:
        return f'works ({binfo()["brushes"] - b0:+d} brushes)'
    return f'refuses: {said() or "no copies"}'


def size_of():
    b = binfo()['bounds']
    return [b[1][k] - b[0][k] for k in range(3)]


def c_card_size(row):
    out = []
    pick()
    s0 = size_of()
    n0 = undo_n()
    if 'brush:rot_l' not in rects():
        out.append('⟲ 90° absent')
    else:
        cclick('brush:rot_l', frames=10)
        wait(lambda: undo_n() > n0, 4)
        s1 = size_of()
        if undo_n() > n0 and (abs(s1[0] - s0[1]) < 1.5 and abs(s1[1] - s0[0]) < 1.5 or row in ('turned', 'pipe')):
            out.append('⟲ 90° works')
        elif undo_n() > n0:
            out.append(f'⟲ 90° wrong: size {s0} -> {s1}')
        else:
            out.append(f'⟲ 90° refuses: {said()}')
        restore(n0)
    pick()
    if 'brush:width' not in rects():
        out.append('«Ширина» absent' + (' (the card has «Высота» only)' if 'brush:height' in rects() else ''))
    else:
        own = binfo().get('own') or {}
        w0 = (own.get('size') or [s0[0]])[0]
        type_into('brush:width', f'{(w0 + 26) / M:.2f}')
        wait(lambda: undo_n() > n0, 4)
        pick()
        w1 = ((binfo().get('own') or {}).get('size') or [size_of()[0]])[0]
        if undo_n() > n0 and abs(w1 - w0 - 26) < 2:
            out.append('«Ширина» works')
        elif undo_n() > n0:
            out.append(f'«Ширина» wrong: {w0} -> {w1}')
        else:
            out.append(f'«Ширина» refuses: {said()}')
    return '; '.join(out)


def c_grip(row):
    """The highest square on the picked block, pulled up."""
    pick()
    b = binfo()['bounds']
    n0 = undo_n()
    gs = {k: r for k, r in rects().items() if k.startswith(('grip:', 'stretch:'))}
    if not gs:
        return 'absent: no grip squares on the picked block'
    k, r = min(gs.items(), key=lambda kv: kv[1][1])
    q = [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]
    send({'move': [q[0] + 5, q[1] + 5]}, {'wait': 2}, {'move': q}, {'wait': 4}, {'press': 'left'},
         {'drag': {'to': [q[0], q[1] - 60], 'frames': 14}}, {'wait': 4}, frames=6)
    g = ui().get('grip_drag') or {}
    send({'release': 'left'}, frames=10)
    wait(lambda: undo_n() > n0, 4)
    b1 = binfo()['bounds']
    if undo_n() > n0 and b1[1][2] > b[1][2] + 1:
        return f'works (top {b[1][2]:.0f} -> {b1[1][2]:.0f})'
    if undo_n() > n0:
        return f'wrong: {k} moved, the top stays at {b1[1][2]:.0f}'
    return f'refuses: {g.get("refused") or said() or "the square does not move"}'

def c_alt(row):
    """The block carried by the round handle at its bottom middle, Alt pressed on the way: the hint says it goes up then."""
    pick()
    b = binfo()['bounds']
    n0, c0 = undo_n(), binfo()['brushes']
    q = at(((b[0][0] + b[1][0]) / 2, (b[0][1] + b[1][1]) / 2, b[0][2]))
    send({'press': 'left'}, {'drag': {'to': [q[0] + 30, q[1]], 'frames': 8}}, {'wait': 3}, {'key_down': 'Alt'}, {'wait': 3},
         {'drag': {'to': [q[0] + 30, q[1] - 80], 'frames': 14}}, {'wait': 4}, frames=4)
    hint = said()
    send({'release': 'left'}, {'wait': 2}, {'key_up': 'Alt'}, frames=8)
    ed.settle(6)
    b1 = binfo()['bounds']
    dz = b1[0][2] - b[0][2]
    if undo_n() > n0 and abs(dz) > 1:
        return f'works (lifted {dz:+.0f})'
    copied = binfo()['brushes'] - c0
    if undo_n() == n0:
        return f'refuses: {hint or "nothing moved"}'
    if copied > 0:
        return f'wrong: a copy ({copied:+d} brushes) instead of height'
    return f'wrong: moved along the ground only, height unchanged ({[round(x) for x in b[0]]} -> {[round(x) for x in b1[0]]})'

def c_kind(row):
    ids = pick()
    o0 = binfo()['owners']
    n0 = undo_n()
    world = o0 == 'мир' or o0.startswith('мир ×')
    mark = 'brush:tie' if world else 'brush:to_world'
    if mark not in rects():
        return 'absent'
    cclick(mark, frames=10)
    wait(lambda: undo_n() > n0, 4)
    pick()
    o1 = binfo()['owners']
    word = '«Сделать деталью»' if world else '«Сделать основой»'
    if undo_n() > n0 and o1 != o0:
        return f'{word} works ({o0} -> {o1})'
    if undo_n() > n0:
        return f'{word} wrong: an undo step, still {o1}'
    return f'{word} refuses: {said() or "nothing happens"}'


def owner_class(ids):
    if not ids:
        return None
    ok, r = ed.try_call(cmd='mech', op='owner', brush=ids[0])
    return r.get('class') if ok else None


def c_mech(row):
    out = []
    for key, cls in (('swing', 'func_door_rotating'), ('lift', 'func_door')):
        ids = pick()
        n0 = undo_n()
        if f'mech:make:{key}' not in rects():
            out.append(f'{key} absent')
            continue
        cclick(f'mech:make:{key}', frames=10)
        wait(lambda: undo_n() > n0, 4)
        now = own_solids()
        c = owner_class(now)
        if undo_n() > n0 and c == cls:
            out.append(f'{key} works')
        elif undo_n() > n0:
            out.append(f'{key} wrong: owner {c}')
        else:
            out.append(f'{key} refuses: {said() or "nothing happens"}')
            shot(row, f'mech_{key}')
        restore(n0)
    return '; '.join(out)


def c_outline_edit(row):
    pick()
    if 'brush:outline_edit' not in rects():
        why = 'the card says it is no longer an outline' if 'brush:outline_plain' in rects() else 'only a block made by outline has corners to edit'
        return f'n/a: {why}'
    n0 = undo_n()
    cclick('brush:outline_edit', frames=4)
    wait(lambda: ((ui().get('outline') or {}).get('edit') or {}).get('points'), 4)
    pts = ((ui().get('outline') or {}).get('edit') or {}).get('points') or []
    if not pts:
        return f'refuses: {said()}'
    c = (-472, 64, 136)
    drag_w(c, (-440, 64, 136), frames=12)
    wait(lambda: undo_n() > n0, 4)
    return 'works' if undo_n() > n0 else f'refuses: {(ui().get("outline") or {}).get("why") or said()}'


def c_house_edit(row):
    build_tool('seg:Править')
    click_w(R.aim())
    ed.settle(6)
    i = hinfo()
    if i.get('sel'):
        s = i['sel']
        out = [f'picked as «{s.get("label")}», {len(i.get("ehandles") or [])} arrows']
        if row == 'hplinth' or has('build:unplinth', 1):
            out.append('«Отвязать цоколь» offered' if 'build:unplinth' in rects() else 'no «Отвязать цоколь»')
        n0 = undo_n()
        ed.click('build:edit_delete', frames=10)
        wait(lambda: undo_n() > n0, 4)
        gone = R.part() is None and (R.key.startswith('h') or all(text(x) is None for x in R.ids))
        out.append('«Убрать» works' if undo_n() > n0 and gone else f'«Убрать» refuses: {i.get("error") or said()}')
        return 'works: ' + '; '.join(out)
    pl = i.get('plain')
    shot(row, 'house_edit')
    if pl and pl.get('refused'):
        return f'refuses: «Нельзя: {pl["refused"]}.» (no arrows, no «Убрать»)'
    if pl:
        return 'absent: no arrows or «Убрать»; only «Считать стеной» is offered (turns it into a wall)'
    return f'absent: the click picks nothing («{i.get("hint")}»)'


def c_ladder(row):
    pick()
    if 'mech:ladder' not in rects():
        return 'absent'
    k0 = len(ed.call(cmd='list', **{'class': 'func_useableladder'}, limit=100)['entities'])
    n0 = undo_n()
    cclick('mech:ladder', frames=8)
    wait(lambda: ui().get('ladder') is not None, 5)
    cam(*R.cam)
    if row == 'hroof':
        return 'n/a: a roof slope is not an upright wall'
    drag_w(R.front(0.5, 0.03), R.front(0.5, 0.97), release=False)
    rep = ui().get('ladder') or {}
    send({'release': 'left'}, frames=12)
    ed.settle(6)
    k1 = len(ed.call(cmd='list', **{'class': 'func_useableladder'}, limit=100)['entities'])
    if k1 > k0:
        return 'works'
    plan = rep.get('plan') or {}
    return f'refuses: {plan.get("refuse") or rep.get("last") or (ui().get("ladder") or {}).get("last") or said()}'


def c_rope(row):
    return 'n/a: no rope tool in src (move_rope/keyframe_rope have only names and an icon, src/names.rs:82)'


CELLS = {'cutout': c_cutout, 'house_op': c_house_op, 'roof_hatch': c_roof_hatch, 'hole': c_hole, 'clip': c_clip, 'bevel': c_bevel,
         'shapecut': c_shapecut, 'decal': c_decal, 'faces': c_faces, 'arrange': c_arrange, 'ring': c_ring, 'card_size': c_card_size,
         'grip': c_grip, 'alt': c_alt, 'kind': c_kind, 'mech': c_mech, 'outline_edit': c_outline_edit, 'house_edit': c_house_edit,
         'ladder': c_ladder, 'rope': c_rope}


def start(row):
    global ed, R, FOREIGN_WALL
    path = f'{W}/maps/same_{row}.vmf'
    if row == 'foreign':
        FOREIGN_WALL = write_foreign(path)
    else:
        write_map(row, path)
    install_copy()
    ed = Ed(f'same_{row}', {'WF_SCALE': '1.0'}, args=(path,))
    ed.wait_loaded()
    time.sleep(2)
    R = Row(row)
    R.setup()
    ed.call(cmd='brush', op='clear')
    return undo_n()


def run_row(row, cols):
    res = {}
    path = f'{OUT}/{row}.json'
    if os.path.exists(path):
        res = json.load(open(path, encoding='utf-8'))
    base = start(row)
    try:
        ids = pick()
        print(f'{row}: picked {ids}, card «{(ui().get("brush_card") or {}).get("title")}» kinds {(ui().get("brush_card") or {}).get("kinds")}', flush=True)
        ed.shot(f'{row}_card')
        for col in cols:
            t0 = time.time()
            try:
                v = CELLS[col](row)
            except LookupError as x:
                v = f'absent: no {x.args[0]}'
            except RuntimeError as x:
                if 'connection closed' in str(x) or ed.proc.poll() is not None:
                    raise
                v = f'error: {x}'
            if R.house and col != 'house_edit' and v.startswith('works') and R.part() is None:
                v += ' (the built part becomes plain blocks)'
            if not v.startswith(('works', 'n/a')) and col not in ('house_op', 'roof_hatch', 'mech', 'house_edit'):
                shot(row, col)
            res[col] = v
            print(f'  {col:13} {v}   ({time.time() - t0:.0f} s)', flush=True)
            json.dump(res, open(path, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
            try:
                restore(base)
            except RuntimeError as x:
                print(f'  {row}: {x}; the editor is started again', flush=True)
                ed.stop()
                base = start(row)
    finally:
        ed.stop()
    return res


GATES = """
## Gates in code: where a cell that is not «works» is refused or hidden

Line numbers are of `src/` at the commit under test (HEAD of the branch).

- **«Строить» → «Проём» (door, window, arch, gate) on any block that is not a built wall** —
  `src/build/mod.rs:2924` `wall_under` looks only at parts of a built house, `:2930` keeps `Part::Wall` only;
  `src/build/mod.rs:3303` `opening_frame` then shows the hint at `:3411` «наведите на построенную стену».
  The control path refuses the same at `:2237` «это не стена».
- **Hatch on a plain slab, a plain box top, a roof, a plinth** — `src/build/mod.rs:2997` `slab_under` keeps
  `Part::Slab` only (`:3005`) and skips the plinth, kind "found" (`:3006`); `hatch_frame` `:3444`.
  Control path: `:2116` «это не пол и не потолок».
- **Roof window on anything but a built roof** — `src/build/mod.rs:3146` `roof_under` keeps `Part::Roof` only (`:3151`);
  hint `:3272` «наведите на скат построенной крыши». Control path: `:2189` «это не крыша».
- **«Проём…» (card) on a top face (slab, floor, roof)** — `src/cutout.rs:344-354` `frame_of` takes only an upright
  face (`n[2] == 0`) of a block no thicker than `MAX_THICK` 256 (`src/cutout.rs:27`); message
  `src/ui/cutout.rs:58` «Проём режется сбоку: наведите на отвесную грань стены». On the plain slab and the plinth the
  upright face is only 16 / 12 units tall, so the drag stops at the minimum size `src/ui/cutout.rs:132`
  (`MIN_SIZE` 8, `src/cutout.rs:23`): a real size limit, not a kind gate.
- **«Строить» → «Править» on a plain block** — `src/build/edit.rs:1097-1101`: a plain brush is offered only as a wall
  to adopt (`as_wall`, `:361`), a flat one (`FLAT`, `:293`) is taken for the ground and the click picks nothing.
  No arrows, no «Убрать», no plinth or ladder tools for plain blocks; the section is «Простой брусок» with
  «Считать стеной» (`src/ui/build.rs:468-476`). `as_wall` refusals: `:369` six faces only, `:375` slanted faces,
  `:381`/`:385` base not a rectangle (the pipe), `:396` «брусок толще 128 — это не стена» (the big box).
- **Any card tool on a built wall / floor / roof / plinth turns that part into plain blocks** — `src/brushes.rs:583`
  `release_parts`, called for every hand edit at `:656`; the notice `src/brushes.rs:2424`. The tool works, but the
  part leaves «Строить»: its openings, arrows and roof tools are gone after a cut, a corner cut, a grip pull.
- **Ladder on a slab or a floor** — `src/ladder.rs:122` refuses below `MIN_HEIGHT` 48 (`src/ladder.rs:30`): the
  16-unit edge of a slab is too low; `src/ui/ladder.rs:93` «Лестницу ставят к отвесной стене» for a top face.
- **«Ширина» / «Глубина» on a block by outline and a pipe** — `src/brushes.rs:4232`: the fields need one brush with
  its own frame (`v.own`, `src/brushes.rs:1783`); an outline or a pipe is several brushes, so only «Высота» shows.
- **«Править углы»** — `src/brushes.rs:4398`: only a block by outline whose record is still editable.
- **«Отверстие…» on the plinth front** — `src/shapecut.rs:733` «Форма должна целиком лежать на грани, хотя бы в 2 ед.
  от её края»: the plinth face is too low for the test's 32-unit circle (a size limit).
- **Lift on the plinth** — `src/mech.rs:1287` «Лифту здесь некуда ехать: над площадкой нужно хотя бы 80 ед. до потолка»
  (the wall stands on it). The card button gives no toast or status line: the reason is seen only in the
  control reply (`mech op=make kind=lift`).
- **«Убрать» on a picked plinth** — `src/build/edit.rs:969-972` sends `house delete` with the part's room; by the
  button nothing is removed and nothing is said, while `house op=delete ent=<plinth>` without a room removes it.
- **Hatch over the plinth top** — the plinth is skipped by `slab_under` (`src/build/mod.rs:3006`); the pointer then
  falls to the wall standing on it and the hint offers a door there.
- **Not covered: «Срезать угол» on the roof slope** — the test's pointer at the eave lit no edge
  (`ui.bevel.hover` empty); whether that is the aim or a gate is not settled.
- **Rope ends** — no tool: `src/names.rs:82-83` only names `move_rope` / `keyframe_rope`.
"""


def table():
    rows = []
    for key, name in ROWS:
        p = f'{OUT}/{key}.json'
        r = json.load(open(p, encoding='utf-8')) if os.path.exists(p) else {}
        if 'house_edit' in r:
            r['house_edit'] = r['house_edit'].replace(' (the built part becomes plain blocks)', '')
        rows.append((key, name, r))
    md = ['# Block kinds × tools, tried by real input', '', f'Build under test: `{BUILT}`, UI scale 1.0, {time.strftime("%Y-%m-%d %H:%M")}.', '']
    md.append('| block \\ tool | ' + ' | '.join(c[1] for c in COLS) + ' |')
    md.append('|' + '---|' * (len(COLS) + 1))
    for key, name, r in rows:
        md.append(f'| **{name}** | ' + ' | '.join((r.get(c[0]) or 'not run').replace('|', '/') for c in COLS) + ' |')
    md.append('')
    md.append('Shots of every cell that is not «works»: `' + SHOTS + '/same_<row>_<column>.png`.')
    md.append(GATES)
    open(REPORT, 'w', encoding='utf-8').write('\n'.join(md) + '\n')
    print('\n'.join(md))
    print('written', REPORT)


if __name__ == '__main__':
    args = sys.argv[1:]
    if args != ['--table']:
        cols = [c[0] for c in COLS]
        if '--cols' in args:
            i = args.index('--cols')
            cols = args[i + 1].split(',')
            args = args[:i] + args[i + 2:]
        for row in (args or [k for k, _ in ROWS]):
            run_row(row, cols)
    table()
