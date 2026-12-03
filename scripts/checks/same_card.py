"""The block card on any block, through real input on a copy of the sbhouse test map:
1. a plain world box 256 long, 16 thick, 128 high: picked by a click, «Проём…» on its card, a rectangle dragged
   on its front cuts a hole; the pieces picked again, the card's «ширина» and «высота» typed: the hole in the
   saved map has that size (measured as the gap between the pieces), the pieces stay world, Ctrl+Z gives the
   map back to the byte;
2. «Срезать угол» on a slope of a «Строить» roof: the slope picked by a click, the pointer on its gable-end
   edge, a drag across the slope cuts that corner: the slope's brush changes at that corner and nowhere else,
   the rest of the roof is untouched, one undo step; the draft compile of the saved map finds no problem.
usage: same_card.py"""
import math, os, re, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import flushlib as F

tag = 'same_card'
MAP = f'{W}/maps/{tag}.vmf'
SNAP = f'{W}/maps/{tag}_snap.vmf'
ROOF_MAP = f'{W}/maps/{tag}_roof.vmf'
STONE = 'BRICK/BRICKWALL001'
ROWS = {}
LO, HI = (-1000, -1500, 0), (-744, -1484, 128)
WANT_W, WANT_H = 112, 64
# the roof slab's gable end is only a few units thick: the corner cut can be no wider than that
BEVEL = 5


def plane(a, b, c, out):
    n = F.cross(F.sub(c, a), F.sub(b, a))
    if F.dot(n, out) < 0:
        b, c = c, b
    return ' '.join('(' + ' '.join(f'{x:g}' for x in p) + ')' for p in (a, b, c))


def box_text(sid, lo, hi):
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    c = [(x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2]
    faces = [((x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (0, 0, 1)), ((x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (0, 0, -1)),
             ((x0, y0, z0), (x0, y1, z0), (x0, y1, z1), (-1, 0, 0)), ((x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (1, 0, 0)),
             ((x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (0, -1, 0)), ((x0, y1, z0), (x1, y1, z0), (x1, y1, z1), (0, 1, 0))]
    t = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
    for i, (a, b, cc, out) in enumerate(faces):
        t += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid + 1 + i}"\n\t\t\t"plane" "{plane(a, b, cc, out)}"\n\t\t\t"material" "{STONE}"\n'
              '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 0 -1 0] 0.25"\n\t\t\t"rotation" "0"\n'
              '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n')
    return t + '\t}\n'


BOX = 90001
src = open(TESTMAP, encoding='utf-8', newline='').read()
nl = '\r\n' if '\r\n' in src else '\n'
src = src.replace('\r\n', '\n')
i = src.index('"skyname"')
i = src.index('\n', i) + 1
src = src[:i] + box_text(BOX, LO, HI) + src[i:]
open(MAP, 'w', encoding='utf-8', newline='').write(src.replace('\n', nl))

install_copy()
# the shared GPU-slot mutex file can be mid-delete by another check: Windows then refuses to create it
for _try in range(10):
    try:
        ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
        break
    except PermissionError as e:
        print(f'  slot mutex busy ({e}); again', flush=True)
        time.sleep(2)
else:
    raise RuntimeError('could not take a GPU slot')


# ------------------------------------------------------------------------------------------------ helpers
def row(name, ok, msg):
    ROWS.setdefault(name, []).append(bool(ok))
    check(ok, f'{name}: {msg}')


def ui():
    return ed.ui() or {}


def rects():
    return ui().get('rects') or {}


def status():
    return ed.call(cmd='status')


def undo_n():
    return status()['undo']


def binfo():
    return ed.call(cmd='brush', op='info')


def hinfo():
    return ed.house(op='info')


def text(i):
    ok, r = ed.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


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
    ed.call(cmd='camera', pos=list(pos), ang=list(ang))
    ed.settle(8)


def look(eye, target):
    d = [target[k] - eye[k] for k in range(3)]
    yaw = math.degrees(math.atan2(d[1], d[0]))
    pitch = math.degrees(math.atan2(-d[2], math.hypot(d[0], d[1])))
    cam(eye, [pitch, yaw])


def ctrl(k):
    send({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def esc():
    send({'key': 'Escape'}, frames=4)


def said():
    u = ui()
    return ' / '.join(x for x in [u.get('toast'), u.get('status_msg')] if x and x != 'Готово')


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


def click_w(p):
    q = at(p)
    send({'click': 'left'}, frames=8)
    return q


def pick(p):
    esc()
    esc()
    ed.call(cmd='tool', name='select')
    ed.settle(3)
    click_w(p)
    wait(lambda: binfo()['selected'] > 0, 3)
    return binfo()['ids']


def save(path):
    if os.path.exists(path):
        os.remove(path)
    ed.call(cmd='save', path=path)
    wait(lambda: os.path.exists(path), 20)
    time.sleep(0.4)
    return open(path, 'rb').read()


def raw_sides(body):
    out = []
    for m in re.finditer(r'\n\t*side\n\t*\{\n(.*?)\n\t*\}', body, re.S):
        out.append(tuple(l.strip() for l in m.group(1).split('\n') if l.strip() and not l.strip().startswith('"id"')))
    return out


def solids_of(txt):
    """{solid id: (owner, raw sides, parsed solid)}"""
    txt = txt.replace('\r\n', '\n')
    geo = {}
    for kv, ss in F.parse(txt):
        owner = 'world' if kv.get('classname') == 'worldspawn' else f'{kv.get("classname")}#{kv.get("id")}'
        for s in ss:
            geo[s['id']] = (owner, s)
    out = {}
    for m in re.finditer(r'\n(\t*)solid\n\1\{\n\1\t"id" "(\d+)"(.*?)\n\1\}', txt, re.S):
        sid = int(m.group(2))
        if sid in geo:
            out[sid] = (geo[sid][0], raw_sides(m.group(3)), geo[sid][1])
    return out


def snap():
    b = save(SNAP)
    return solids_of(b.decode('utf-8', 'replace')), b


def bbox(s):
    v = [p for f in F.faces(s) for p in f]
    return [min(p[k] for p in v) for k in range(3)], [max(p[k] for p in v) for k in range(3)]


def within(s, lo, hi, m=0.05):
    a, b = bbox(s)
    return all(lo[k] - m <= a[k] and b[k] <= hi[k] + m for k in range(3))


def guard(name, f):
    try:
        f()
    except Exception as e:
        import traceback
        traceback.print_exc()
        try:
            ed.shot(f'{name}_stopped')
        except Exception:
            pass
        row(name, False, f'stopped: {e!r}')


# ------------------------------------------------------------------------------------------------ the rows
def row1():
    n = '1'
    eye = [-872, -1900, 100]
    cam(eye, [6, 90])
    _, before = snap()
    u0 = undo_n()
    ids = pick((-960, -1500, 100))
    row(n, ids == [BOX], f'a click picks the box: {ids}')
    cclick('brush:cut')
    wait(lambda: (ui().get('cut') or {}).get('shape'), 5)
    press_chip('cut:shape:rect')
    row(n, (ui().get('cut') or {}).get('shape') == 'rect', f'«Проём…» is on, a rectangle: {ui().get("cut")}')
    qa, qb = px((-912, -1500, 16), (-832, -1500, 96))
    send({'move': [qa[0] + 5, qa[1] + 5]}, {'wait': 2}, {'move': qa}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': qb, 'frames': 16}}, {'wait': 4}, frames=8)
    mid = ui().get('cut') or {}
    ed.shot('1_1_drag')
    print(f'   drag: {mid}')
    send({'release': 'left'}, frames=10)
    wait(lambda: undo_n() > u0, 6)
    row(n, undo_n() == u0 + 1 and text(BOX) is None, f'the drag cuts a hole: one undo step ({u0}→{undo_n()}), the box replaced; {said()!r} {(ui().get("cut") or {}).get("last")!r}')
    # the pieces picked again: the card of a block with an opening
    esc()
    esc()
    ids = pick((-980, -1500, 64))
    v = binfo()
    cuts = v.get('cuts') or []
    print(f'   picked {ids}, cuts {cuts}')
    row(n, len(cuts) == 1, f'the card of a piece shows the one opening: {[(c.get("name"), c.get("w"), c.get("h")) for c in cuts]}')
    ed.shot('1_2_card')
    u1 = undo_n()
    type_into('hole:0:size0', WANT_W)
    wait(lambda: undo_n() > u1, 6)
    cuts = binfo().get('cuts') or []
    if not cuts:
        pick((-980, -1500, 64))
        cuts = binfo().get('cuts') or []
    row(n, cuts and abs(cuts[0]['w'] - WANT_W) < 0.01, f'«ширина» typed {WANT_W}: the card reads {cuts and cuts[0]["w"]}, undo {u1}→{undo_n()}')
    u2 = undo_n()
    type_into('hole:0:size1', WANT_H)
    wait(lambda: undo_n() > u2, 6)
    cuts = binfo().get('cuts') or []
    if not cuts:
        pick((-980, -1500, 64))
        cuts = binfo().get('cuts') or []
    row(n, cuts and abs(cuts[0]['h'] - WANT_H) < 0.01, f'«высота» typed {WANT_H}: the card reads {cuts and cuts[0]["h"]}, undo {u2}→{undo_n()}')
    ed.shot('1_3_sized')
    at_c = cuts[0]['at'] if cuts else [-872, -1492, 56]
    print(f'   opening now {cuts}')
    sols, _ = snap()
    pieces = {k: v for k, v in sols.items() if k != BOX and within(v[2], LO, HI) and k not in solids_of(before.decode('utf-8', 'replace'))}
    owners = {v[0] for v in pieces.values()}
    row(n, len(pieces) >= 2 and owners == {'world'}, f'{len(pieces)} pieces, owners {sorted(owners)}')
    row(n, all(F.valid(v[2]) for v in pieces.values()), 'every piece is a closed brush')
    # the gap: across at the opening's middle height, up at its middle
    cx, cz, y = at_c[0], at_c[2], (LO[1] + HI[1]) / 2
    filled = lambda p: any(F.inside(v[2], p, 1e-6) for v in pieces.values())
    row(n, not filled((cx, y, cz)), f'the opening\'s middle {cx, y, cz} is empty')

    def edge(axis, sign):
        # walk out from the middle to the first filled point, then close in on the boundary
        p = [cx, y, cz]
        lo, hi = 0.0, None
        for k in range(1, 1200):
            q = list(p)
            q[axis] += sign * k * 0.5
            if filled(q):
                lo, hi = (k - 1) * 0.5, k * 0.5
                break
        if hi is None:
            return float('nan')
        for _ in range(40):
            m = (lo + hi) / 2
            q = list(p)
            q[axis] += sign * m
            if filled(q):
                hi = m
            else:
                lo = m
        return p[axis] + sign * (lo + hi) / 2
    x0, x1, z0, z1 = edge(0, -1), edge(0, 1), edge(2, -1), edge(2, 1)
    gw, gh = x1 - x0, z1 - z0
    print(f'   gap x {x0:.3f}..{x1:.3f}  z {z0:.3f}..{z1:.3f}')
    row(n, abs(gw - WANT_W) < 0.05 and abs(gh - WANT_H) < 0.05, f'the gap between the pieces in the saved map is {gw:.2f} × {gh:.2f}, want {WANT_W} × {WANT_H}')
    row(n, all(filled((xx, y, z1 + 4)) for xx in (x0 + 2, cx, x1 - 2)) and filled((x0 - 4, y, cz)) and filled((x1 + 4, y, cz)), 'the block is there round the gap')
    row(n, not filled((cx, HI[1] - 0.5, cz)) and not filled((cx, LO[1] + 0.5, cz)), 'the gap goes right through, front to back')
    cam([cx, -1700, cz + 20], [5, 90])
    ed.shot('1_4_cut')
    cam(eye, [6, 90])
    esc()
    esc()
    ed.call(cmd='tool', name='select')
    for _ in range(8):
        if undo_n() <= u0:
            break
        ctrl('z')
        wait(lambda: False, 0.5)
    _, back = snap()
    row(n, undo_n() == u0 and back == before, f'Ctrl+Z ({undo_n()} of {u0}) gives the map back to the byte: {back == before} ({len(back)} / {len(before)} bytes)')
    ed.shot('1_5_undone')


def row2():
    n = '2'
    esc()
    if ed.rect('tool:Стена') is None:
        ed.click('group:build')
    ed.click('tool:Стена')
    ed.house(op='room', a=[-760, 0], b=[-440, 192], floor=False, ceiling=False)
    r = ed.house(op='roof', at=[-600, 96], kind='gable')
    ed.call(cmd='tool', name='select')
    esc()
    ed.settle(6)
    roof = next(p for p in hinfo()['parts'] if p['kind'] == 'roof')
    print(f'   roof: pitch {roof.get("pitch")} z {roof.get("z")} solids {roof["solids"]} poly {roof.get("poly")}')
    sols0, before = snap()
    rs = [k for k in roof['solids'] if k in sols0]
    # the front slope: the brush whose biggest face looks to -y and up
    best = None
    for k in rs:
        s = sols0[k][2]
        for sd, fc in zip(s['sides'], F.faces(s)):
            nn = sd['n']
            if len(fc) >= 3 and nn[1] < -0.2 and nn[2] > 0.2:
                a = F.area(fc)
                if best is None or a > best[0]:
                    best = (a, k, sd, fc)
    row(n, best is not None, f'the roof has a front slope among {len(rs)} brushes')
    _, slope, top, face = best
    # the gable-end edge of the slope's top: both ends at the face's smallest x
    xmin = min(p[0] for p in face)
    ends = [p for p in face if abs(p[0] - xmin) < 0.01]
    ends.sort(key=lambda p: p[2])
    a, b = ends[0], ends[-1]
    L = math.dist(a, b)
    print(f'   slope {slope} top normal {[round(x, 3) for x in top["n"]]} edge {a} → {b} ({L:.1f} long)')
    t = 0.45
    on = [a[k] + (b[k] - a[k]) * t for k in range(3)]
    hov = [on[0] + 1.0, on[1], on[2]]
    to = [on[0] + BEVEL, on[1], on[2]]
    look([on[0] - 220, on[1] - 300, on[2] + 220], on)
    ids = pick([on[0] + 60, on[1], on[2] + 0.2])
    row(n, slope in ids, f'a click picks the slope: {ids} (slope {slope})')
    u0 = undo_n()
    cclick('brush:bevel')
    wait(lambda: ui().get('tool') == 'Bevel', 4)
    row(n, ui().get('tool') == 'Bevel', f'«Срезать угол» on: tool {ui().get("tool")}')
    at(hov)
    bv = wait(lambda: (ui().get('bevel') or {}).get('hover') is not None, 4)
    b0 = ui().get('bevel') or {}
    ed.shot('2_1_hover')
    hv = b0.get('hover')
    lit = hv is not None and all(min(math.dist(q, a), math.dist(q, b)) < 0.05 for q in hv)
    row(n, bv and lit, f'the pointer lights the gable-end edge of the slope: {hv} (want {a} → {b}); {b0.get("why") or b0.get("last") or ""}')
    qa, qb = px(hov, to)
    # Ctrl held: off the grid, so a cut of a few units can be measured
    send({'key_down': 'Control'}, {'press': 'left'}, {'drag': {'to': qb, 'frames': 14}}, {'wait': 4}, frames=6)
    held = ui().get('bevel') or {}
    ed.shot('2_2_drag')
    print(f'   drag: {held}')
    send({'release': 'left'}, {'key_up': 'Control'}, frames=10)
    wait(lambda: undo_n() > u0, 6)
    row(n, undo_n() == u0 + 1, f'one undo step ({u0}→{undo_n()}); {(ui().get("bevel") or {}).get("last") or said()!r}; drag said {held.get("why")!r}')
    size = held.get('size')
    row(n, size is not None and abs(size - BEVEL) < 0.01, f'the drag measured {size} across the slope (want {BEVEL})')
    sols1, after = snap()
    old = {k: sols0[k] for k in rs}
    # a cut releases the built roof into plain blocks, which may write every brush again under a new id:
    # brushes are matched by their sides, not by id
    key = lambda v: tuple(sorted(v[1]))
    now = {}
    for k, v in sols1.items():
        now.setdefault(key(v), []).append(k)
    unmatched = []
    for k in rs:
        if k != slope and not now.get(key(sols0[k])):
            unmatched.append(k)
        elif k != slope:
            now[key(sols0[k])].pop()
    others_kept = not unmatched
    old_keys = {key(v) for v in sols0.values()}
    new = [k for k, v in sols1.items() if key(v) not in old_keys]
    row(n, len(new) == 1 and not now.get(key(sols0[slope])), f'only the slope\'s brush changed: brushes not in the old map {new}; the old slope still there: {bool(now.get(key(sols0[slope])))}')
    row(n, others_kept, f'every other roof brush is the same to the byte (unmatched {unmatched})')
    cut = [sols1[k][2] for k in new]
    row(n, cut and all(F.valid(s) for s in cut), f'the cut slope is closed brushes: {len(cut)}')
    # just under the top at the edge: there before, gone now; at the other end and the middle: still there
    nrm = top['n']
    probe = lambda p, d: [p[k] - nrm[k] * d for k in range(3)]
    s_old = sols0[slope][2]
    corner = probe([on[0] + 2, on[1], on[2]], 1.0)
    xmax = max(p[0] for p in face)
    far = probe([xmax - 2, on[1], on[2]], 1.0)
    midp = probe([(xmin + xmax) / 2, on[1], on[2]], 1.0)
    inside_now = lambda p: any(F.inside(s, p) for s in cut)
    row(n, F.inside(s_old, corner) and not inside_now(corner), f'at the cut corner {[round(x, 2) for x in corner]}: solid before, empty now')
    row(n, inside_now(far) and inside_now(midp), 'the slope\'s far end and middle are still there')
    keep_sides = sum(1 for sd in sols0[slope][1] if any(sd in sols1[k][1] for k in [slope] + new if k in sols1))
    print(f'   slope sides kept to the byte: {keep_sides} of {len(sols0[slope][1])}')
    look([on[0] - 160, on[1] - 220, on[2] + 160], on)
    esc()
    ed.shot('2_3_cut')
    ctrl('z')
    s2, back = snap()
    row(n, back == before, f'Ctrl+Z gives the roof back to the byte: {back == before}')
    ctrl('y')
    wait(lambda: undo_n() == u0 + 1, 4)
    b3 = save(ROOF_MAP)
    row(n, b3 == after, f'Ctrl+Y cuts it again, the same file: {b3 == after}')


try:
    ed.wait_loaded()
    time.sleep(2)
    guard('1', row1)
    guard('2', row2)
finally:
    ed.stop()

if os.path.exists(ROOF_MAP):
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), ROOF_MAP], capture_output=True, text=True, errors='replace')
    print(r.stdout[-1500:])
    row('2', r.returncode == 0, 'vbsp++ on the saved map: no leak, no bad brush, no warning')
else:
    row('2', False, 'no saved map to compile')
print('ROWS', ' '.join(f'{k}:{"pass" if all(v) else "FAIL"}' for k, v in sorted(ROWS.items())))
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
