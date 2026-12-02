"""Every block is a block: «Проём» of «Строить» cuts a door, window, hatch or roof window straight through a plain
block, and the block stays what it was. Real input on a copy of the sbhouse test map with blocks written into it
the way Hammer writes them; every row asserts the result in the saved file:
a. a sealed room of world blocks takes a door: its pieces are still world, the leaf stands in it, vbsp++ finds
   no leak and nothing wrong;
b. a block with a different look on every face keeps each face to the byte (plane points, material, axes,
   rotation, lightmap scale, smoothing); only the sides round the hole are new, all of one default material;
c. a door in a block 200 thick goes through it, the leaf stands in the clicked face's plane;
d. a pentagon prism, a wedge and a three-sided prism take a door: the hole comes out on an oblique face,
   every piece is a closed convex brush;
e. an outline L and a pipe: the hole goes through every brush it crosses, the object is an ordinary block
   after, all in one undo step;
f. a hatch through a slab 200 thick and through the map's ground, both still world;
g. the door of (c) slid by a drag: the leaf goes along, one undo step;
h. a roof window in a sloped block: the hole and the glass in it;
i. tool blocks, water, relief, a road, an entity: refused with words by the pointer, the map unchanged;
j. Ctrl+Z gives every block back to the byte; saved, reopened and saved again the file is the same; a block
   turned 30° keeps its corners to the byte.
usage: same_blocks.py [scale]"""
import math, os, re, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import flushlib as F

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'same_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
SNAP = f'{W}/maps/{tag}_snap.vmf'
STONE = 'BRICK/BRICKWALL001'
ROWS = {}

_ids = iter(range(90000, 99000))


def nid():
    return next(_ids)


def plane(a, b, c, out):
    """Three points read by Source as a plane facing `out`: its normal is (c - a) × (b - a)."""
    n = F.cross(F.sub(c, a), F.sub(b, a))
    if F.dot(n, out) < 0:
        b, c = c, b
    return ' '.join('(' + ' '.join(f'{x:g}' for x in p) + ')' for p in (a, b, c))


def side_text(pl, mat, u='[1 0 0 0] 0.25', v='[0 0 -1 0] 0.25', rot='0', lm='16', sm='0', extra=''):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{nid()}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{mat}"\n'
            f'\t\t\t"uaxis" "{u}"\n\t\t\t"vaxis" "{v}"\n\t\t\t"rotation" "{rot}"\n'
            f'\t\t\t"lightmapscale" "{lm}"\n\t\t\t"smoothing_groups" "{sm}"\n{extra}\t\t}}\n')


def solid(sides, sid=None):
    sid = sid or nid()
    return sid, f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n' + ''.join(sides) + '\t}\n'


def prism(poly, z0, z1, mats=None, looks=None):
    """An upright prism on the counter-clockwise outline `poly`: top, bottom, then the side on edge i."""
    k = len(poly)
    mats = mats or [STONE] * (k + 2)
    looks = looks or [{}] * (k + 2)
    c = [sum(p[0] for p in poly) / k, sum(p[1] for p in poly) / k]
    s = [side_text(plane([*poly[0], z1], [*poly[1], z1], [*poly[2], z1], [0, 0, 1]), mats[0], **looks[0]),
         side_text(plane([*poly[0], z0], [*poly[1], z0], [*poly[2], z0], [0, 0, -1]), mats[1], **looks[1])]
    for i in range(k):
        a, b = poly[i], poly[(i + 1) % k]
        out = [(a[0] + b[0]) / 2 - c[0], (a[1] + b[1]) / 2 - c[1], 0]
        s.append(side_text(plane([*a, z1], [*b, z1], [*b, z0], out), mats[i + 2], **looks[i + 2]))
    return solid(s)


def box(lo, hi, mat=STONE):
    return prism([(lo[0], lo[1]), (hi[0], lo[1]), (hi[0], hi[1]), (lo[0], hi[1])], lo[2], hi[2], [mat] * 6)


def convex(planes, mat=STONE):
    """A solid from (three points, outward) pairs."""
    return solid([side_text(plane(a, b, c, out), mat) for (a, b, c), out in planes])


def disp_top(text, start, power=2):
    n = 2 ** power + 1
    rows = lambda name, row, k: f'\t\t\t{name}\n\t\t\t{{\n' + ''.join(f'\t\t\t\t"row{r}" "{row}"\n' for r in range(k)) + '\t\t\t}\n'
    d = ('\t\t\tdispinfo\n\t\t\t{\n' + f'\t\t\t\t"power" "{power}"\n\t\t\t\t"startposition" "[{start[0]} {start[1]} {start[2]}]"\n'
         '\t\t\t\t"flags" "0"\n\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n'
         + rows('normals', ' '.join(['0 0 1'] * n), n) + rows('distances', ' '.join(['0'] * n), n)
         + rows('offsets', ' '.join(['0 0 0'] * n), n) + rows('offset_normals', ' '.join(['0 0 1'] * n), n)
         + rows('alphas', ' '.join(['0'] * n), n) + rows('triangle_tags', ' '.join(['9'] * (2 * (n - 1))), n - 1)
         + '\t\t\tallowed_verts\n\t\t\t{\n\t\t\t\t"10" "-1 -1 -1 -1 -1 -1 -1 -1 -1 -1"\n\t\t\t}\n\t\t\t}\n')
    first = text.index('\t\t}\n')
    return text[:first] + d + text[first:]


def entity(cls, solids, kv=()):
    t = f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "{cls}"\n' + ''.join(f'\t"{k}" "{v}"\n' for k, v in kv)
    return t + ''.join(solids) + '}\n'


def turned(c, l, t, deg):
    a = math.radians(deg)
    u, n = (math.cos(a), math.sin(a)), (-math.sin(a), math.cos(a))
    return [(round(c[0] + u[0] * x + n[0] * y, 3), round(c[1] + u[1] * x + n[1] * y, 3)) for x, y in [(-l / 2, -t / 2), (l / 2, -t / 2), (l / 2, t / 2), (-l / 2, t / 2)]]


# ------------------------------------------------------------------------------------------------ the map
world, ents = [], []
B = {}

# a. a sealed room of world blocks, inner -1628..-1372 both ways, 128 high, a ceiling over it
for name, lo, hi in [('a_s', (-1644, -1644, 0), (-1356, -1628, 128)), ('a_n', (-1644, -1372, 0), (-1356, -1356, 128)),
                     ('a_w', (-1644, -1628, 0), (-1628, -1372, 128)), ('a_e', (-1372, -1628, 0), (-1356, -1372, 128)),
                     ('a_c', (-1644, -1644, 128), (-1356, -1356, 144))]:
    B[name], t = box(lo, hi)
    world.append(t)
# b. a different look on every face
LOOKS = [dict(u='[1 0 0 3] 0.25', v='[0 -1 0 5] 0.25', rot='0', lm='16', sm='0'),
         dict(u='[1 0 0 7] 0.5', v='[0 -1 0 1] 0.5', rot='0', lm='32', sm='1'),
         dict(u='[1 0 0 11] 0.25', v='[0 0 -1 13] 0.25', rot='15', lm='8', sm='2'),
         dict(u='[0 1 0 17] 0.125', v='[0 0 -1 19] 0.25', rot='0', lm='16', sm='4'),
         dict(u='[1 0 0 23] 0.25', v='[0 0 -1 29] 1', rot='90', lm='64', sm='0'),
         dict(u='[0 1 0 31] 0.25', v='[0 0 -1 37] 0.25', rot='0', lm='4', sm='8')]
LOOK_MATS = ['WOOD/WOODFLOOR001', 'CONCRETE/CONCRETEFLOOR001A', 'PLASTER/PLASTERWALL001', 'METAL/METALWALL001A', 'BRICK/BRICKWALL003A', 'TILE/TILEFLOOR001A']
B['b'], t = prism([(-1000, -1500), (-744, -1500), (-744, -1484), (-1000, -1484)], 0, 128, LOOK_MATS, LOOKS)
world.append(t)
# c. 200 thick
B['c'], t = box((-400, -1500, 0), (-144, -1300, 160))
world.append(t)
# d. a pentagon prism, a wedge falling away behind its upright front, a three-sided prism
B['d_pent'], t = prism([(-1600, -608), (-1400, -608), (-1380, -552), (-1500, -512), (-1620, -552)], 0, 128)
world.append(t)
B['d_wedge'], t = convex([(((-1100, -700, 0), (-900, -700, 0), (-900, -572, 0)), (0, 0, -1)),
                          (((-1100, -700, 0), (-900, -700, 0), (-900, -700, 128)), (0, -1, 0)),
                          (((-1100, -700, 0), (-1100, -572, 0), (-1100, -700, 128)), (-1, 0, 0)),
                          (((-900, -700, 0), (-900, -572, 0), (-900, -700, 128)), (1, 0, 0)),
                          (((-1100, -700, 128), (-900, -700, 128), (-900, -572, 0)), (0, 1, 1))])
world.append(t)
B['d_tri'], t = prism([(-600, -608), (-400, -608), (-500, -450)], 0, 128)
world.append(t)
# f. a slab 200 thick
B['f_slab'], t = box((-400, -700, 0), (-144, -444, 200))
world.append(t)
# h. a lean-to block, its slope facing the front
B['h'], t = convex([(((0, 1200, 0), (256, 1200, 0), (256, 1456, 0)), (0, 0, -1)),
                    (((0, 1200, 0), (256, 1200, 0), (0, 1200, 32)), (0, -1, 0)),
                    (((0, 1456, 0), (256, 1456, 0), (0, 1456, 160)), (0, 1, 0)),
                    (((0, 1200, 0), (0, 1456, 0), (0, 1200, 32)), (-1, 0, 0)),
                    (((256, 1200, 0), (256, 1456, 0), (256, 1200, 32)), (1, 0, 0)),
                    (((0, 1200, 32), (256, 1200, 32), (0, 1456, 160)), (0, -1, 2))])
world.append(t)
# i. what is refused
B['i_nodraw'], t = box((-1600, 1200, 0), (-1500, 1216, 128), 'TOOLS/TOOLSNODRAW')
world.append(t)
B['i_clip'], t = box((-1300, 1200, 0), (-1200, 1216, 128), 'TOOLS/TOOLSPLAYERCLIP')
world.append(t)
B['i_water'], t = box((-1000, 1200, 0), (-900, 1300, 48), 'NATURE/WATER_CANALS_CITY')
world.append(t)
# a zone block; trigger_* entities are not blocks to the editor at all, the pointer goes through them
B['i_trigger'], t = box((-700, 1200, 0), (-600, 1216, 128), 'TOOLS/TOOLSTRIGGER')
world.append(t)
B['i_door'], t = box((-400, 1200, 0), (-300, 1216, 128))
ents.append(entity('func_door', [t], [('speed', '100'), ('movedir', '0 90 0')]))
sid, t = box((-1600, 1600, 0), (-1344, 1856, 16), 'DE_CBBLE/GROUNDDIRT')
B['i_relief'] = sid
world.append(disp_top(t, (-1600, 1600, 16)))
# j. turned 30°
B['j_turn'], t = prism(turned((200, 700), 256, 16, 30), 0, 128)
world.append(t)

src = open(TESTMAP, encoding='utf-8', newline='').read()
nl = '\r\n' if '\r\n' in src else '\n'
src = src.replace('\r\n', '\n')
i = src.index('"skyname"')
i = src.index('\n', i) + 1
src = src[:i] + ''.join(world) + src[i:]
src = src.rstrip('\n') + '\n' + ''.join(ents)
open(MAP, 'w', encoding='utf-8', newline='').write(src.replace('\n', nl))

install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


# ------------------------------------------------------------------------------------------------ helpers
def info():
    return ed.house(op='info')


def plain():
    return info().get('plain') or {}


def undo_n():
    return ed.call(cmd='status')['undo']


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def until(f, t=15):
    t0 = time.time()
    while time.time() - t0 < t:
        v = f()
        if v:
            return v
        ed.settle(3)
    return f()


def text_of(i):
    ok, r = ed.try_call(cmd='brush', op='text', brush=i)
    return r.get('text') if ok else None


def snap():
    """The map as the editor would save it now, parsed: {solid id: (owner, raw sides, solid)}."""
    if os.path.exists(SNAP):
        os.remove(SNAP)
    ed.call(cmd='save', path=SNAP)
    until(lambda: os.path.exists(SNAP), 20)
    time.sleep(0.3)
    txt = open(SNAP, encoding='utf-8', errors='replace').read()
    return solids_of(txt), txt


def raw_sides(body):
    """Each side of a solid's text as its lines without the id: what «kept to the byte» compares."""
    out = []
    for m in re.finditer(r'\n\t*side\n\t*\{\n(.*?)\n\t*\}', body, re.S):
        out.append(tuple(l.strip() for l in m.group(1).split('\n') if l.strip() and not l.strip().startswith('"id"')))
    return out


def solids_of(txt):
    txt = txt.replace('\r\n', '\n')
    geo = {}
    for kv, ss in F.parse(txt):
        owner = 'world' if kv.get('classname') == 'worldspawn' else f'{kv.get("classname")}#{kv.get("id")}'
        for s in ss:
            geo[s['id']] = (owner, kv, s)
    out = {}
    for m in re.finditer(r'\n(\t*)solid\n\1\{\n\1\t"id" "(\d+)"(.*?)\n\1\}', txt, re.S):
        sid = int(m.group(2))
        if sid in geo:
            out[sid] = (geo[sid][0], raw_sides(m.group(3)), geo[sid][2], geo[sid][1])
    return out


def verts(s):
    return [p for f in F.faces(s) for p in f]


def bbox(s):
    v = verts(s)
    return [min(p[k] for p in v) for k in range(3)], [max(p[k] for p in v) for k in range(3)]


def within(s, lo, hi, m=0.05):
    a, b = bbox(s)
    return all(lo[k] - m <= a[k] and b[k] <= hi[k] + m for k in range(3))


def pieces_in(sols, lo, hi, skip=()):
    return {k: v for k, v in sols.items() if k not in skip and within(v[2], lo, hi)}


def props():
    out = []
    for cls in ('prop_door_rotating', 'prop_static', 'prop_dynamic'):
        out += [dict(e, cls=cls) for e in ed.call(cmd='list', **{'class': cls}, limit=200)['entities']]
    return out


def hover(p, want=lambda pl: pl.get('ready') or pl.get('why'), t=10):
    ed.inp({'move': [p[0] + 30, p[1]]}, {'wait': 2}, {'move': p}, {'wait': 4}, frames=4)
    return until(lambda: (lambda pl: pl if want(pl) else None)(plain()), t) or plain()


def click_here(frames=10):
    ed.inp({'press': 'left'}, {'wait': 2}, {'release': 'left'}, frames=frames)


def row(name, ok, msg):
    ROWS.setdefault(name, []).append(ok)
    check(ok, f'{name}: {msg}')


def kept_look(orig_sides, pieces, name):
    """Every side of the pieces is a side of the block to the byte, or a new side round the hole; the new
    ones are all of one material. Returns that material."""
    olds = set(orig_sides)
    new_mats = set()
    bad = []
    for sid, (owner, sides, s, kv) in pieces.items():
        for sd in sides:
            if sd in olds:
                continue
            mat = next((l.split('"')[3] for l in sd if l.startswith('"material"')), None)
            pl = next((l for l in sd if l.startswith('"plane"')), None)
            if any(pl == next((x for x in o if x.startswith('"plane"')), None) for o in olds):
                bad.append(('changed look on an old plane', sd))
            new_mats.add(mat)
    row(name, not bad, f'every side on a plane of the block is the block\'s own to the byte ({len(bad)} changed){" " + str(bad[:1]) if bad else ""}')
    row(name, len(new_mats) == 1, f'the sides round the hole are all of one material: {sorted(m or "" for m in new_mats)}')
    return next(iter(new_mats), None)


def kept_planes(orig_sides, pieces):
    """How many of the block's faces are still there in the pieces, to the byte."""
    have = {sd for v in pieces.values() for sd in v[1]}
    return sum(1 for o in orig_sides if o in have)


def door_row(name, sid, lo, hi, face_pt, cpos, cang, hole_pt, owner='world', leaf=True):
    """Hovers the face of block `sid` at `face_pt`, clicks, and checks the cut; Ctrl+Z gives the block back to
    the byte, Ctrl+Y cuts it again. The pieces and their snapshot."""
    cam(cpos, cang)
    sols0, _ = snap()
    orig = text_of(sid)
    orig_sides = sols0[sid][1] if sid in sols0 else []
    props0 = props()
    p = px(face_pt)[0]
    pl = hover(p)
    ed.shot(f'{name}_1_hover')
    print(f'   {name} hover: {pl} hint {info()["hint"]!r}')
    row(name, bool(pl.get('ready')) and not pl.get('why'), f'under the pointer the hole is ready: {pl.get("ready")} {pl.get("why")}')
    u0 = undo_n()
    click_here()
    until(lambda: text_of(sid) is None)
    row(name, text_of(sid) is None and undo_n() == u0 + 1, f'one click, one undo step ({u0}→{undo_n()})')
    sols, _ = snap()
    pieces = pieces_in(sols, lo, hi, skip=set(sols0) - {sid})
    owners = {v[0] for v in pieces.values()}
    row(name, len(pieces) >= 2 and owners == {owner} if owner else len(pieces) >= 2, f'{len(pieces)} pieces, owner {sorted(owners)} (want {owner})')
    row(name, all(F.valid(v[2]) for v in pieces.values()), 'every piece is a closed brush')
    row(name, not any(F.inside(v[2], hole_pt) for v in pieces.values()), f'nothing left in the hole at {hole_pt}')
    new_props = [e for e in props() if e['id'] not in {x['id'] for x in props0}]
    if leaf:
        row(name, len(new_props) == 1, f'the leaf is its own entity: {[(e["cls"], e.get("model"), e.get("origin")) for e in new_props]}')
    cam(cpos, cang)
    ed.shot(f'{name}_2_cut')
    ctrl('z')
    back = text_of(sid)
    row(name, back == orig and not [e for e in props() if e['id'] not in {x['id'] for x in props0}], f'Ctrl+Z: the block back to the byte ({back == orig}), the leaf gone')
    ctrl('y')
    row(name, text_of(sid) is None, 'Ctrl+Y: cut again')
    return pieces, orig_sides, new_props, sols


def guard(name, f):
    try:
        f()
    except Exception as e:
        import traceback
        traceback.print_exc()
        row(name, False, f'stopped: {e}')


def pick_card(op, leaf):
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Проём')
    ed.click(f'build:op:{op}')
    if bool(info().get('op_leaf')) != leaf and ed.rect('build:op_leaf') is not None:
        ed.click('build:op_leaf')


# ------------------------------------------------------------------------------------------------ the rows
state = {}
try:
    ed.wait_loaded()
    time.sleep(2)
    pick_card('door', True)
    check(info()['kind'] == 'Opening' and info().get('op_leaf'), 'card on «Проём», a door with its leaf')

    def a():
        pieces, olds, leaves, sols = door_row('a', B['a_s'], (-1644, -1644, 0), (-1356, -1628, 128), (-1500, -1644, 40), [-1500, -2000, 100], [6, 90], (-1500, -1636, 40))
        n_world = sum(1 for v in sols.values() if v[0] == 'world')
        row('a', all(v[0] == 'world' for v in pieces.values()), f'pieces still world ({n_world} world brushes)')
    guard('a', a)

    def b():
        lo, hi = (-1000, -1500, 0), (-744, -1484, 128)
        pieces, olds, leaves, sols = door_row('b', B['b'], lo, hi, (-872, -1500, 40), [-872, -1900, 100], [6, 90], (-872, -1492, 40))
        m = kept_look(olds, pieces, 'b')
        row('b', m not in [x.upper() for x in LOOK_MATS] and m is not None, f'the new sides take the default material {m}, none of the block\'s')
        row('b', kept_planes(olds, pieces) == 6, f'all six faces of the block are there to the byte: {kept_planes(olds, pieces)}')
    guard('b', b)

    def c():
        lo, hi = (-400, -1500, 0), (-144, -1300, 160)
        pieces, olds, leaves, sols = door_row('c', B['c'], lo, hi, (-272, -1500, 40), [-272, -1950, 110], [6, 90], (-272, -1400, 40))
        kept_look(olds, pieces, 'c')
        if leaves:
            o = leaves[0]['origin']
            row('c', abs(o[1] - (-1500)) <= 8 and 0 <= o[2] <= 112, f'the leaf stands at the clicked face y=-1500, not in the block\'s middle: origin {o}')
            state['c_leaf'] = leaves[0]
        # the hole goes all the way: a point just in front of the back face is free too
        row('c', not any(F.inside(v[2], (-272, -1302, 40)) for v in pieces.values()), 'the hole goes through all 200')
    guard('c', c)

    def d():
        for nm, sid, lo, hi, at, hole in [('d_pent', B['d_pent'], (-1620, -608, 0), (-1380, -512, 128), (-1500, -608, 40), (-1500, -540, 40)),
                                          ('d_wedge', B['d_wedge'], (-1100, -700, 0), (-900, -572, 128), (-1000, -700, 40), (-1000, -620, 40)),
                                          ('d_tri', B['d_tri'], (-600, -608, 0), (-400, -450, 128), (-500, -608, 40), (-500, -560, 40))]:
            pieces, olds, leaves, sols = door_row('d', sid, lo, hi, at, [at[0], -1100, 100], [6, 90], hole)
            print(f'   {nm}: {len(pieces)} pieces')
    guard('d', d)

    def e():
        L = [[-1600, 300, 0], [-1300, 300, 0], [-1300, 316, 0], [-1584, 316, 0], [-1584, 600, 0], [-1600, 600, 0]]
        ids = ed.call(cmd='brush', op='outline', **{'from': L}, dist=128)['created']
        pipe = ed.call(cmd='brush', op='round', lo=[-1100, 200, 0], hi=[-700, 600, 136], shape='pipe')['created']
        ed.settle(6)
        sols, txt = snap()
        own = {sols[i][0] for i in ids if i in sols}
        print(f'   outline {len(ids)} brushes owner {own}; pipe {len(pipe)} brushes')
        for nm, group, lo, hi, at, hole, op, leaf in [('e_L', ids, (-1600, 300, 0), (-1300, 600, 128), (-1450, 300, 40), (-1450, 308, 40), 'door', True),
                                                      ('e_pipe', pipe, (-1100, 200, 0), (-700, 600, 136), (-900, 200, 70), (-900, 204, 72), 'window', False)]:
            pick_card(op, leaf)
            cam([at[0], -300, 100], [6, 90])
            s0, t0 = snap()
            owner = s0[group[0]][0]
            okey = 'rh_outline' if nm == 'e_L' else 'rh_round'
            row('e', any(v[3].get(okey, 'plain') != 'plain' for k, v in s0.items() if k in group), f'{nm}: before, the object is shaped ({okey})')
            p = px(at)[0]
            pl = hover(p)
            print(f'   {nm} hover: {pl} hint {info()["hint"]!r}')
            ed.shot(f'{nm}_1_hover')
            u0 = undo_n()
            click_here()
            until(lambda: undo_n() == u0 + 1)
            s1, t1 = snap()
            gone = [i for i in group if i not in s1]
            pieces = {k: v for k, v in s1.items() if k not in s0 and within(v[2], lo, hi)}
            row('e', undo_n() == u0 + 1 and gone, f'{nm}: one undo step, {len(gone)} of {len(group)} brushes cut, {len(pieces)} new pieces')
            row('e', not any(F.inside(v[2], hole) for v in s1.values() if within(v[2], lo, hi)), f'{nm}: nothing left in the hole at {hole}')
            row('e', not any(v[3].get(okey, 'plain') != 'plain' for k, v in s1.items() if within(v[2], lo, hi)), f'{nm}: after, an ordinary block ({okey} {sorted({v[3].get(okey) for k, v in s1.items() if within(v[2], lo, hi)})})')
            row('e', {v[0] for v in pieces.values()} <= {owner}, f'{nm}: the pieces stay with the object\'s owner {owner}')
            row('e', all(F.valid(v[2]) for v in pieces.values()), f'{nm}: every piece closed')
            cam([at[0], -300, 100], [6, 90])
            ed.shot(f'{nm}_2_cut')
            ctrl('z')
            s2, _ = snap()
            row('e', all(i in s2 for i in group) and any(v[3].get(okey, 'plain') != 'plain' for k, v in s2.items() if k in group), f'{nm}: Ctrl+Z gives the shaped object back in one step')
            ctrl('y')
        pick_card('door', True)
    guard('e', e)

    def f():
        for nm, sid, lo, hi, at, cpos, hole in [('f_slab', B['f_slab'], (-400, -700, 0), (-144, -444, 200), (-272, -572, 200), [-272, -1000, 500], (-272, -572, 100)),
                                               ('f_ground', None, (-2048, -2048, -64), (2048, 2048, 0), (0, 1000, 0), [0, 650, 350], (0, 1000, -32))]:
            cam(cpos, [45, 90])
            s0, _ = snap()
            if sid is None:
                sid = next(k for k, v in s0.items() if v[0] == 'world' and abs(bbox(v[2])[0][2] + 64) < 0.1 and bbox(v[2])[1][0] - bbox(v[2])[0][0] > 4000)
            orig = text_of(sid)
            p = px(at)[0]
            pl = hover(p)
            print(f'   {nm} hover: {pl} hint {info()["hint"]!r}')
            ed.shot(f'{nm}_1_hover')
            row('f', (pl.get('ready') or {}).get('kind') == 'hatch', f'{nm}: a hatch is ready: {pl.get("ready")} {pl.get("why")}')
            u0 = undo_n()
            click_here()
            until(lambda: text_of(sid) is None)
            s1, _ = snap()
            pieces = {k: v for k, v in s1.items() if k not in s0 and within(v[2], lo, hi)}
            row('f', text_of(sid) is None and undo_n() == u0 + 1 and pieces and all(v[0] == 'world' for v in pieces.values()), f'{nm}: one step, {len(pieces)} pieces, all world')
            row('f', not any(F.inside(v[2], hole) for v in s1.values()), f'{nm}: the hatch goes through: nothing at {hole}')
            if nm == 'f_slab':
                row('f', any(F.inside(v[2], (-272, -572, -32)) for v in s1.values()), 'f_slab: the ground under the slab is another block and stays whole')
            ed.shot(f'{nm}_2_cut')
            ctrl('z')
            row('f', text_of(sid) == orig, f'{nm}: Ctrl+Z gives it back to the byte')
            ctrl('y')
    guard('f', f)

    def g():
        leaf = state.get('c_leaf')
        cam([-272, -1950, 110], [6, 90])
        s0, _ = snap()
        lo, hi = (-400, -1500, 0), (-144, -1300, 160)
        before = {k for k, v in s0.items() if within(v[2], lo, hi)}
        # first over the block's face beside the hole, then into the hole
        side = px((-340, -1500, 130))[0]
        ed.inp({'move': side}, {'wait': 4}, frames=4)
        ed.settle(4)
        p0, p1 = px((-272, -1500, 60), (-240, -1500, 60))
        pl = hover(p0, want=lambda pl: pl.get('hole') is not None)
        print(f'   g hover: {pl} hint {info()["hint"]!r}')
        row('g', pl.get('hole') is not None, f'the hole is found under the pointer: {pl}')
        u0 = undo_n()
        ed.inp({'press': 'left'}, {'drag': {'to': p1, 'frames': 14}}, {'wait': 3}, frames=4)
        held = plain()
        print(f'   held: {held.get("slide")} error {info()["error"]} readout {info()["readout"]!r}')
        ed.shot('g_1_drag')
        ed.inp({'release': 'left'}, frames=10)
        until(lambda: undo_n() == u0 + 1)
        s1, _ = snap()
        after = {k: v for k, v in s1.items() if within(v[2], lo, hi)}
        row('g', undo_n() == u0 + 1, f'one undo step ({u0}→{undo_n()})')
        row('g', not any(F.inside(v[2], (-240, -1400, 40)) for v in after.values()) and any(F.inside(v[2], (-300, -1400, 40)) for v in after.values()),
            'the hole moved +32 along: free at x=-240, the block back at x=-300')
        lf = next((e for e in props() if leaf and e['id'] == leaf['id']), None)
        dx = lf['origin'][0] - leaf['origin'][0] if lf and leaf else None
        row('g', dx is not None and abs(dx - 32) < 0.6 and abs(lf['origin'][1] - leaf['origin'][1]) < 0.01, f'the leaf went along: {dx}')
        ed.shot('g_2_moved')
        ctrl('z')
        s2, _ = snap()
        row('g', {k for k, v in s2.items() if within(v[2], lo, hi)} == before, 'Ctrl+Z puts the pieces back as they were')
        ctrl('y')
    guard('g', g)

    def h():
        pick_card('roof_window', False)
        cam([128, 800, 400], [35, 90])
        s0, _ = snap()
        sid = B['h']
        orig = text_of(sid)
        p = px((128, 1328, 96))[0]
        pl = hover(p)
        print(f'   h hover: {pl} hint {info()["hint"]!r}')
        ed.shot('h_1_hover')
        row('h', (pl.get('ready') or {}).get('kind') == 'roof', f'a roof window is ready: {pl.get("ready")} {pl.get("why")}')
        u0 = undo_n()
        click_here()
        until(lambda: text_of(sid) is None)
        s1, _ = snap()
        pieces = {k: v for k, v in s1.items() if k not in s0 and within(v[2], (0, 1200, 0), (256, 1456, 160))}
        glass = {k: v for k, v in pieces.items() if any('"material" "GLASS/' in l.upper() or '"MATERIAL" "GLASS/' in l.upper() for sd in v[1] for l in sd)}
        row('h', undo_n() == u0 + 1 and len(glass) == 1 and len(pieces) >= 3, f'one step: {len(pieces) - len(glass)} pieces and {len(glass)} glass pane')
        row('h', {v[0] for v in pieces.values()} == {'world'}, f'the pane and the pieces keep the block\'s owner: {sorted({v[0] for v in pieces.values()})}')
        ed.shot('h_2_cut')
        ctrl('z')
        row('h', text_of(sid) == orig, 'Ctrl+Z gives it back to the byte')
        ctrl('y')
        pick_card('door', True)
    guard('h', h)

    def i():
        layers = ed.call(cmd='layers')['layers']
        off = [l['code'] for l in layers if not l['visible']]
        print(f'   layers off: {off}')
        if off:
            ed.call(cmd='layers', show=off)
            ed.settle(6)
        for nm, sid, at, cpos, ang, words in [
                ('nodraw', B['i_nodraw'], (-1550, 1200, 60), [-1550, 800, 100], [6, 90], 'не видно в игре'),
                ('clip', B['i_clip'], (-1250, 1200, 60), [-1250, 800, 100], [6, 90], 'невидимая стена'),
                ('water', B['i_water'], (-950, 1250, 48), [-950, 900, 300], [35, 90], 'вода'),
                ('trigger', B['i_trigger'], (-650, 1200, 60), [-650, 800, 100], [6, 90], 'триггер'),
                ('func_door', B['i_door'], (-350, 1200, 60), [-350, 800, 100], [6, 90], 'func_door'),
                ('relief', B['i_relief'], (-1472, 1728, 16), [-1472, 1300, 300], [35, 90], 'рельеф')]:
            cam(cpos, ang)
            s0, t0 = snap()
            u0 = undo_n()
            pl = hover(px(at)[0])
            hint = info()['hint'] or ''
            print(f'   {nm}: {pl} hint {hint!r}')
            ed.shot(f'i_{nm}')
            row('i', words in (pl.get('why') or '') and words in hint and not pl.get('ready'), f'{nm}: refused by the pointer with «{words}»: {pl.get("why")!r}')
            click_here()
            ed.settle(6)
            s1, t1 = snap()
            row('i', undo_n() == u0 and t1 == t0 and words in (info()['hint'] or ''), f'{nm}: a click changes nothing and the words stay')
        # a road: its pieces are made again from its points
        road = ed.call(cmd='shape', op='make', what='road', pts=[[-1900, -300, 0], [-1700, -300, 0], [-1500, -300, 0]], width=192)
        ed.settle(10)
        cam([-1700, -700, 300], [35, 90])
        s0, t0 = snap()
        u0 = undo_n()
        pl = hover(px((-1700, -300, 2))[0])
        print(f'   road: {pl} hint {info()["hint"]!r}')
        ed.shot('i_road')
        row('i', 'дорога' in (pl.get('why') or ''), f'road: refused with «дорога»: {pl.get("why")!r}')
        click_here()
        ed.settle(6)
        s1, t1 = snap()
        row('i', undo_n() == u0 and t1 == t0, 'road: a click changes nothing')
    guard('i', i)

    def j():
        global ed
        lo, hi = (60, 560, 0), (340, 840, 128)
        pts = turned((200, 700), 256, 16, 30)
        n = (-math.sin(math.radians(30)), math.cos(math.radians(30)))
        # the face towards -n, a little up
        at = (200 - n[0] * 8, 700 - n[1] * 8, 40)
        cpos = [200 - n[0] * 400, 700 - n[1] * 400, 100]
        yaw = math.degrees(math.atan2(n[1], n[0]))
        pieces, olds, leaves, sols = door_row('j', B['j_turn'], lo, hi, at, cpos, [6, yaw], (200, 700, 40))
        kept_look(olds, pieces, 'j')
        row('j', kept_planes(olds, pieces) == 6, f'every face of the turned block kept to the byte, its corners as written: {kept_planes(olds, pieces)} of 6')
        # save, reopen, save again
        os.remove(MAP)
        ed.call(cmd='save', path=MAP)
        until(lambda: os.path.exists(MAP), 20)
        time.sleep(0.5)
        saved = open(MAP, 'rb').read()
        ed.stop()
        ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
        ed.wait_loaded()
        time.sleep(1)
        again = f'{W}/maps/{tag}_again.vmf'
        if os.path.exists(again):
            os.remove(again)
        ed.call(cmd='save', path=again)
        until(lambda: os.path.exists(again), 20)
        time.sleep(0.5)
        row('j', open(again, 'rb').read() == saved, 'saved, reopened and saved again: the same bytes')
    guard('j', j)
finally:
    ed.stop()

r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), MAP], capture_output=True, text=True, errors='replace')
print(r.stdout[-1500:])
row('a', r.returncode == 0, 'vbsp++ on the saved map: no leak, no bad brush, no warning')
row('d', r.returncode == 0, 'the cut prisms and wedge compile')
print('ROWS', ' '.join(f'{k}:{"pass" if all(v) else "FAIL"}' for k, v in sorted(ROWS.items())))
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
