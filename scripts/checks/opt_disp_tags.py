"""«Облегчить рельеф» keeps what the ground carries besides its shape. A small map made by «Новая карта», then two
copies of it with hand-made data written into the file, each opened and handled by real input («Ещё» → «Что тяжёлое»):

  marked: one triangle in an odd tag row of one square carries a different flag — the fix lowers nothing (doing it
  would drop that row), says why in plain words, also for the neighbours it holds back, and offers no button;
  mixed: every quad centre 0.4 units above the plane, one square «flags» 2 (no collision for physics objects), one
  square painted in a gradient, one square with a mark filling a whole coarse cell, barrels standing on dropped
  vertices — «Применить», Ctrl+S: all squares 5×5, the flags kept, the paint at kept vertices unchanged, the mark
  carried to the coarse cell, the ground under every barrel within 1 unit of where it was, low side shots.

usage: python opt_disp_tags.py [scale]"""
import os, re, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'dtg{int(scale * 10)}'
A.W = A.SB + '/sbdisptags'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wfdtg.exe'
for d in ('maps', 'out', 'lad', 'autosave', 'fixtures'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(A.W + '/fixtures')
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
NL = '\r\n'


def blocks(lines):
    """(solid id, dispinfo first line, last line) for every displacement."""
    out, solid, i = [], None, 0
    while i < len(lines):
        s = lines[i].strip()
        if s == 'solid' and lines[i + 1].strip() == '{':
            m = re.match(r'"id" "(\d+)"', lines[i + 2].strip())
            solid = int(m.group(1)) if m else None
        if s == 'dispinfo':
            depth, j = 0, i + 1
            while True:
                t = lines[j].strip()
                depth += (t == '{') - (t == '}')
                if depth == 0:
                    break
                j += 1
            out.append((solid, i, j))
            i = j
        i += 1
    return out


def group(lines, a, b, name):
    """Line numbers of the `"rowK"` lines of group `name` inside one dispinfo."""
    for i in range(a, b):
        if lines[i].strip() == name:
            rows, j = [], i + 2
            while lines[j].strip() != '}':
                if lines[j].strip().startswith('"row'):
                    rows.append(j)
                j += 1
            return rows
    return []


def values(line):
    return line.split('"')[3].split()


def set_values(lines, i, vals):
    head = lines[i][:lines[i].index('"row')]
    k = values_key(lines[i])
    lines[i] = f'{head}"{k}" "{" ".join(vals)}"'


def values_key(line):
    return line.split('"')[1]


def key_line(lines, a, b, key):
    return next(i for i in range(a, b) if lines[i].strip().startswith(f'"{key}"'))


def info(text):
    """{solid: {power, flags, alphas, tags}} of a VMF text."""
    lines = text.split(NL) if NL in text else text.split('\n')
    out = {}
    for sid, a, b in blocks(lines):
        out[sid] = {
            'power': int(lines[key_line(lines, a, b, 'power')].split('"')[3]),
            'flags': lines[key_line(lines, a, b, 'flags')].split('"')[3],
            'alphas': [[float(x) for x in values(lines[i])] for i in group(lines, a, b, 'alphas')],
            'tags': [values(lines[i]) for i in group(lines, a, b, 'triangle_tags')],
        }
    return out


def heavy(e):
    import optnav
    check(optnav.open_heavy(e), '«Ещё» → «Что тяжёлое» opens')
    e.settle(8)


def side_shot(e, name, x, y, z):
    e.call(cmd='camera', pos=[x, y - 260, z + 26], ang=[4, 90])
    e.settle(10)
    time.sleep(1)
    return e.shot(name)


# 1. a fresh small map, as a beginner makes it
e = A.Ed(tag, args=['--start'], scale=scale, size=SIZE)
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:size:small')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t = time.time()
    while time.time() - t < 8:
        if e.call(cmd='ui').get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.ctrl('s', frames=20)
    src = e.call(cmd='status').get('map')
    check(src and os.path.exists(src), f'new map saved: {src}')
finally:
    e.stop()

base = open(src, encoding='utf-8').read()
nl = NL if NL in base else '\n'
lines0 = base.split(nl)
bl = blocks(lines0)
p0 = int(lines0[key_line(lines0, bl[0][1], bl[0][2], 'power')].split('"')[3])
check(len(bl) == 64 and p0 == 3, f'64 ground squares of power 3: {len(bl)}, power {p0}')
default_tag = values(lines0[group(lines0, bl[0][1], bl[0][2], 'triangle_tags')[0]])[0]
mark = '1' if default_tag != '1' else '9'

# 2. «marked»: one triangle in tag row 1 of the first square
L = list(lines0)
sid_marked, a, b = bl[0]
r1 = group(L, a, b, 'triangle_tags')[1]
v = values(L[r1])
v[2] = mark
set_values(L, r1, v)
marked = f'{A.W}/fixtures/marked/marked.vmf'
os.makedirs(os.path.dirname(marked))
open(marked, 'w', encoding='utf-8', newline='').write(nl.join(L))

e = A.Ed(tag + 'm', args=[marked], scale=scale, size=SIZE)
try:
    e.wait_loaded()
    e.settle(10)
    heavy(e)
    d = e.call(cmd='opt', op='disp')['plan'] or {}
    check(d.get('lowered') == 0 and d.get('held_tags') == 1 and d.get('held_near') == 63,
          f'nothing lowered, 1 square held by its mark and 63 by touching it: {d}')
    held = e.wait_rect('opt:disp:held')
    check(held is not None and e.rect('opt:disp:apply') is None, 'the window says why, and offers no button')
    print('  says:', d.get('held'))
    check('треугольники' in (d.get('held') or '') and '63 участка рядом' in (d.get('held') or ''), 'the reason names the marks and the neighbours')
    check(True, 'shot ' + e.shot('1_marked'))
    e.ctrl('s', frames=10)
    check(open(marked, encoding='utf-8').read() == nl.join(L), 'the file is untouched')
finally:
    e.stop()

# 3. «mixed»: a gentle ripple, physics flags, paint, a mark filling a coarse cell, barrels on dropped vertices
L = list(lines0)
for sid, a, b in bl:
    for r, i in enumerate(group(L, a, b, 'distances')):
        v = values(L[i])
        v = [('0.4' if r % 2 and c % 2 else x) for c, x in enumerate(v)]
        set_values(L, i, v)
sid_flags, sid_paint, sid_cell = bl[9][0], bl[18][0], bl[27][0]
a, b = bl[9][1], bl[9][2]
fi = key_line(L, a, b, 'flags')
L[fi] = L[fi].replace('"flags" "0"', '"flags" "2"')
a, b = bl[18][1], bl[18][2]
for r, i in enumerate(group(L, a, b, 'alphas')):
    set_values(L, i, [str(round(255 * c / 8)) for c in range(9)])
a, b = bl[27][1], bl[27][2]
for i in group(L, a, b, 'triangle_tags')[:2]:
    v = values(L[i])
    v[:4] = [mark] * 4
    set_values(L, i, v)
ground_z = float(re.search(r'"startposition" "\[\S+ \S+ (\S+)\]"', base).group(1))
BARRELS = [(64 + 128 * i, 64 + 128 * j) for i, j in [(-8, -8), (-3, 2), (0, 0), (5, -6), (7, 7), (-1, 6)]]
ents = ''.join(
    f'entity{nl}{{{nl}\t"id" "{90000 + k}"{nl}\t"classname" "prop_static"{nl}\t"angles" "0 0 0"{nl}'
    f'\t"model" "models/props_c17/oildrum001.mdl"{nl}\t"solid" "6"{nl}\t"origin" "{x} {y} {ground_z + 0.4}"{nl}}}{nl}'
    for k, (x, y) in enumerate(BARRELS))
text = nl.join(L)
at = text.rindex(f'cameras{nl}') if f'cameras{nl}' in text else len(text)
text = text[:at] + ents + text[at:]
mixed = f'{A.W}/fixtures/mixed/mixed.vmf'
os.makedirs(os.path.dirname(mixed))
open(mixed, 'w', encoding='utf-8', newline='').write(text)
before = info(text)

e = A.Ed(tag + 'x', args=[mixed], scale=scale, size=SIZE)
try:
    e.wait_loaded()
    e.settle(10)
    pts = [[x, y] for x, y in BARRELS]
    z0 = e.call(cmd='heightmap', op='sample', at=pts)['z']
    check(None not in z0 and all(abs(z - (ground_z + 0.4)) < 0.05 for z in z0), f'barrels stand on the ripple tops before: {z0}')
    bx, by = BARRELS[2]
    check(True, 'shot ' + side_shot(e, '2_before_side', bx, by, ground_z))
    heavy(e)
    d = e.call(cmd='opt', op='disp')['plan'] or {}
    check(d.get('lowered') == 64 and not d.get('held_tags'), f'all 64 squares can go lower: {d}')
    u = e.call(cmd='status')['undo']
    e.click('opt:disp:apply', frames=12)
    for _ in range(40):
        if e.call(cmd='status')['undo'] != u:
            break
        time.sleep(0.25)
    e.settle(6)
    check(e.call(cmd='status')['undo'] == u + 1, 'applied in one undo step')
    check(True, 'shot ' + e.shot('3_applied'))
    z1 = e.call(cmd='heightmap', op='sample', at=pts)['z']
    gap = [round(ground_z + 0.4 - z, 2) for z in z1] if None not in z1 else None
    check(gap is not None and all(-1.0 <= g <= 1.0 for g in gap), f'ground under each barrel within 1 unit (2 cm) of its bottom: {gap}')
    w = e.rect('opt:win')
    if w:
        e.inp({'move': [w[0] + 40, w[1] + 40]}, {'key': 'Escape'}, frames=6)
    check(True, 'shot ' + side_shot(e, '4_after_side', bx, by, ground_z))
    e.ctrl('s', frames=20)
    check(not e.unsaved(), 'saved')
finally:
    e.stop()

after = info(open(mixed, encoding='utf-8').read())
check(set(after) == set(before) and all(x['power'] == 2 for x in after.values()), f'every square now 5×5: {sorted({x["power"] for x in after.values()})}')
check(after[sid_flags]['flags'] == '2' and all(x['flags'] == '0' for s, x in after.items() if s != sid_flags), 'the «no physics collision» flag stays on its square, nowhere else')
pa, pb = before[sid_paint]['alphas'], after[sid_paint]['alphas']
check(len(pb) == 5 and all(pb[r][c] == pa[2 * r][2 * c] for r in range(5) for c in range(5)), f'the paint at kept vertices unchanged: row 0 {pb[0] if pb else None}')
tg = after[sid_cell]['tags']
check(len(tg) == 4 and tg[0][:2] == [mark, mark] and all(v == default_tag for v in tg[0][2:] + sum(tg[1:], [])), f'the mark carried to its coarse cell: {tg[:2]}')
others = [s for s in after if s != sid_cell]
check(all(v == default_tag for s in others for v in sum(after[s]['tags'], [])), 'no other square got a mark')


def bsp_disp_tags(path):
    """(start position, power, triangle tags) of every displacement: lump 26 DISPINFO (176 bytes each: start
    position, first vertex, first triangle, power), lump 48 DISP_TRIS (one ushort per triangle)."""
    b = open(path, 'rb').read()
    lump = lambda i: struct.unpack_from('<ii', b, 8 + 16 * i)
    o, n = lump(26)
    to, tn = lump(48)
    tags = struct.unpack_from(f'<{tn // 2}H', b, to)
    out = []
    for k in range(n // 176):
        x, y, z, _vs, ts, p = struct.unpack_from('<fffiii', b, o + 176 * k)
        cnt = 2 * (1 << p) ** 2
        out.append(((x, y, z), p, list(tags[ts:ts + cnt])))
    return out


# the marks reach the map: a draft build of the lowered map, then the triangle tags vbsp wrote
lines = open(mixed, encoding='utf-8').read().split(nl)
cell = next((a, b) for s, a, b in blocks(lines) if s == sid_cell)
cell_at = [float(v) for v in lines[key_line(lines, cell[0], cell[1], 'startposition')].split('"')[3].strip('[]').split()]
e = A.Ed(tag + 'b', args=[mixed], scale=scale, size=SIZE)
try:
    e.wait_loaded()
    e.call(cmd='compile', op='start', mode='draft')
    t = time.time()
    j = {}
    while time.time() - t < 600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if not j.get('running', True):
            break
        time.sleep(1)
    check(j.get('exit') == 0, f'draft build of the lowered map: exit {j.get("exit")} {j.get("error")}')
    bsp = (j.get('finished') or {}).get('out')
finally:
    e.stop()
if bsp and os.path.isfile(bsp):
    log = os.path.join(os.path.dirname(bsp), os.path.splitext(os.path.basename(bsp))[0] + '.log')
    if os.path.isfile(log):
        bad = [l for l in open(log, encoding='utf-8', errors='replace').read().splitlines() if 'disp' in l.lower() and ('error' in l.lower() or 'warning' in l.lower())]
        check(not bad, f'the compiler log has no displacement errors: {bad[:3]}')
    disps = bsp_disp_tags(bsp)
    check(len(disps) == 64 and all(p == 2 for _, p, _ in disps), f'64 displacements of power 2 in the map: {len(disps)}')
    common = max(set(sum((t for _, _, t in disps), [])), key=lambda v: sum(t.count(v) for _, _, t in disps))
    odd = [(at, [i for i, v in enumerate(t) if v != common]) for at, _, t in disps if any(v != common for v in t)]
    near = lambda at: max(abs(at[i] - cell_at[i]) for i in range(3)) < 1
    check(len(odd) == 1 and near(odd[0][0]) and odd[0][1] == [0, 1],
          f'in the map only the marked square differs, in its two marked triangles: {[(tuple(round(c) for c in at), ix) for at, ix in odd]}, others {common}')
A.finish()
