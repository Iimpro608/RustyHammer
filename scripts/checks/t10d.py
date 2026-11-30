"""«Канава» led by the mouse on an open field of Вдовье поле, through real input: press, drag an L that turns back
over its own second leg, release. Results read from the saved map:
  - while the button is held a preview shows and nothing is written yet;
  - along both legs every vertex is lowered by the ditch's cross-section at its distance from the drawn path
    (full depth on the middle line, nothing past the edge), so the width across is the stamp's;
  - nowhere deeper than one depth: not at the corner, not where the path comes back over itself;
  - ground away from the stroke unchanged; no displacement added;
  - one undo step «Штамп» (the lessons count by the tool's name); one Ctrl+Z gives the file back byte for byte; redo, save, reopen: the editor stands on
    the dug ground.
usage: t10d.py   env TER_SCALE for the UI scale, TER_EXE for another build"""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
from PIL import Image, ImageChops

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f't10d{int(scale * 10)}'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, 'rb').read()
C = (7968.0, -4950.0)
# east, north, then back south over the second leg 40 units beside it
PATH = [(7450.0, -5300.0), (8400.0, -5300.0), (8400.0, -4500.0), (8360.0, -4900.0)]


def verts(path):
    out = []
    text = open(path, encoding='utf-8').read()
    for m in re.finditer(r'\n\t\tside\n\t\t\{\n(.*?)\n\t\t\}\n', text, re.S):
        s = m.group(1)
        if 'dispinfo' in s:
            p = T.Patch(s)
            out += [tuple(v) for row in p.pos for v in row]
    return out


def seg(p, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    t = max(0.0, min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)))
    return math.hypot(a[0] + dx * t - p[0], a[1] + dy * t - p[1]), t


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def drained(e):
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(4)


def open_tool(e):
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    v = e.rect('view') or [88, 38, 1228, 873]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    tr = T.Terrain(VMF)
    disp0 = orig.decode('utf-8').count('dispinfo')
    e.call(cmd='camera', pos=[C[0], C[1], tr.height(*C) + 2600], ang=[89.9, 90])
    e.settle(20)
    open_tool(e)

    def at(sx, sy):
        e.inp({'move': [sx + 1, sy]}, {'move': [sx, sy]}, frames=6)
        return e.ui()['terrain_tool']['at']

    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        dx, dy = p[0] - a0[0], p[1] - a0[1]
        return [cx + (m[1][1] * dx - m[0][1] * dy) / det, cy + (-m[1][0] * dx + m[0][0] * dy) / det]

    e.click('terrain:brush:stamp')
    e.click('terrain:stamp:ditch')
    e.inp({'move': scr(PATH[0])}, frames=2)
    e.inp({'wheel': 4}, frames=4)
    tt = e.ui()['terrain_tool']
    r = tt['radius']
    h = r * 0.35 * tt['strength'] / 35
    depth, half = 0.6 * h, 0.3 * r
    print(f'radius {r:.0f}: ditch {2 * half:.0f} wide, {depth:.1f} deep')
    rects = e.ui()['rects']
    check('terrain:stamp:tip' in rects, 'the card tells how to lead a ditch')
    shot_tip = e.shot('card')
    print(shot_tip)

    g0 = verts(VMF)
    u0 = e.call(cmd='status')['undo']
    e.inp({'move': [v[0] + 4, v[1] + 4]}, frames=3)
    e.settle(10)
    bare = e.shot('before')
    # press and lead the first two legs; look while still holding
    steps = [{'move': scr(PATH[0])}, {'sleep': 60}, {'press': 'left'}, {'sleep': 40}]
    for a, b in zip(PATH[:2], PATH[1:3]):
        for k in range(1, 25):
            f = k / 24
            steps += [{'move': scr((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f))}, {'sleep': 25}]
    e.call(cmd='input', steps=steps)
    drained(e)
    sh = e.call(cmd='disp', op='shapes')
    check(sh.get('leading') and sh['leading'] >= 8 and e.call(cmd='status')['undo'] == u0,
          f'while held: the path is being drawn ({sh.get("leading")} points) and nothing written yet')
    held = e.shot('held')
    print(held)
    # the preview: the screen changed along the drawn legs
    a_img, b_img = Image.open(bare).convert('L'), Image.open(held).convert('L')
    k = a_img.size[0] / e.window()[0]
    diff = ImageChops.difference(a_img, b_img)
    hits = 0
    probes = 0
    for a, b in zip(PATH[:2], PATH[1:3]):
        for f in (0.25, 0.5, 0.75):
            p = scr((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f))
            x, y = int(p[0] * k), int(p[1] * k)
            box = diff.crop((x - 40, y - 40, x + 40, y + 40))
            probes += 1
            hits += box.getextrema()[1] > 60
    check(hits == probes, f'the preview shows along both legs ({hits} of {probes} spots changed on screen)')
    # the last leg back over the second, then release
    steps = []
    a, b = PATH[2], PATH[3]
    for k2 in range(1, 13):
        f = k2 / 12
        steps += [{'move': scr((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f))}, {'sleep': 25}]
    steps += [{'release': 'left'}]
    e.call(cmd='input', steps=steps)
    drained(e)
    e.settle(8)
    n = e.call(cmd='status')['undo'] - u0
    hist = e.call(cmd='history').get('undo') or []
    check(n == 1 and hist and hist[-1].get('label') == 'Штамп', f'one undo step «Штамп» ({n}, {hist[-1].get("label") if hist else None})')
    sh = e.call(cmd='disp', op='shapes')
    check(sh['ditches'] == 1 and not sh.get('leading'), f'one ditch laid along {sh["ditch_len"]:.0f} units, {sh["moved"]} vertices moved')
    save(e)
    g1 = verts(VMF)
    check(len(g1) == len(g0) and open(VMF, encoding='utf-8').read().count('dispinfo') == disp0, 'no vertex or displacement added')

    bell = lambda q: math.cos(math.pi / 2 * q) ** 2 if q < 1 else 0.0
    legs = [(PATH[0], PATH[1]), (PATH[1], PATH[2])]
    worst_leg, n_leg, bottom, deepest, away, n_away = 0.0, 0, [], 0.0, 0.0, 0
    for (x, y, z0), (_, _, z1) in zip(g0, g1):
        dug = z0 - z1
        deepest = max(deepest, dug)
        dists = [seg((x, y), a, b) for a, b in zip(PATH, PATH[1:])]
        d = min(q[0] for q in dists)
        if d > half + 70:
            if d < half + 900:
                away = max(away, abs(dug))
                n_away += 1
            continue
        # well inside a leg (away from its ends and the corner, where the drawn line was rounded) and away from
        # the return leg: the cross-section of the stamp
        for i, (a, b) in enumerate(legs):
            dl, t = seg((x, y), a, b)
            L = math.hypot(b[0] - a[0], b[1] - a[1])
            if t * L > half + 140 and (1 - t) * L > half + 140 and dl < half + 40 and seg((x, y), PATH[2], PATH[3])[0] > half + 40:
                want = depth * bell(dl / half)
                worst_leg = max(worst_leg, abs(dug - want))
                n_leg += 1
                if dl < half * 0.25:
                    bottom.append(dug)
    check(n_leg > 20 and worst_leg < 0.04 * depth + 0.5, f'along both legs the ground follows the ditch\'s cross-section ({n_leg} vertices, worst {worst_leg:.2f})')
    check(bottom and min(bottom) > 0.85 * depth, f'the bottom is lowered by the depth: {[round(b, 1) for b in sorted(bottom)[:5]]} of {depth:.1f}')
    check(deepest <= depth + 0.05, f'nowhere deeper than one depth, corner and the doubled leg included (deepest {deepest:.2f} of {depth:.2f})')
    corner = [z0 - z1 for (x, y, z0), (_, _, z1) in zip(g0, g1) if math.hypot(x - PATH[1][0], y - PATH[1][1]) < half * 0.6]
    check(corner and max(corner) > 0.5 * depth, f'the corner is dug too (deepest there {max(corner) if corner else 0:.1f})')
    doubled = [z0 - z1 for (x, y, z0), (_, _, z1) in zip(g0, g1) if seg((x, y), PATH[2], PATH[3])[0] < half * 0.5]
    check(doubled and max(doubled) <= depth + 0.05, f'where the path came back over itself: deepest {max(doubled):.2f}')
    check(n_away > 100 and away < 0.01, f'ground away from the stroke as it was ({n_away} vertices, worst {away:.3f})')
    z = tr.height(*PATH[1])
    e.inp({'move': [v[0] + 4, v[1] + 4]}, frames=3)
    e.call(cmd='camera', pos=[PATH[0][0] - 300, PATH[0][1] - 500, z + 380], ang=[22, 45])
    e.settle(25)
    print(e.shot('low'))

    # one Ctrl+Z puts every height back
    e.call(cmd='camera', pos=[C[0], C[1], tr.height(*C) + 2600], ang=[89.9, 90])
    e.settle(10)
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    save(e)
    check(open(VMF, 'rb').read() == orig, 'one Ctrl+Z: the saved file byte for byte the original')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=8)
    save(e)
    g2 = verts(VMF)
    check(all(abs(a[2] - b[2]) < 1e-3 for a, b in zip(g1, g2)), 'redo brings the ditch back')

    # interrupted drags: Esc and the right button cancel, leaving the tool drops; nothing is dug later
    Q = [(7300.0, -4700.0), (7700.0, -4700.0), (7700.0, -4450.0)]

    def lead(pts, n=12):
        st = [{'move': scr(pts[0])}, {'sleep': 60}, {'press': 'left'}, {'sleep': 40}]
        for a_, b_ in zip(pts, pts[1:]):
            for k in range(1, n + 1):
                st += [{'move': scr((a_[0] + (b_[0] - a_[0]) * k / n, a_[1] + (b_[1] - a_[1]) * k / n))}, {'sleep': 25}]
        e.call(cmd='input', steps=st)
        drained(e)

    def unchanged(what):
        save(e)
        g = verts(VMF)
        worst = max(abs(a_[2] - b_[2]) for a_, b_ in zip(g2, g))
        check(worst < 1e-3, f'{what}: every height as it was (worst {worst:.4f})')

    for how, step in (('Esc', {'key': 'Escape'}), ('the right button', None)):
        u0 = e.call(cmd='status')['undo']
        d0 = e.call(cmd='disp', op='shapes')['ditch_dropped']
        lead(Q)
        hint = 'terrain:ditch_hint' in (e.ui().get('rects') or {})
        if step:
            print(e.shot('drag_hint'))
        if step:
            e.inp(step, frames=4)
        else:
            e.inp({'press': 'right'}, {'sleep': 60}, {'release': 'right'}, frames=4)
        u = e.ui()
        sh = e.call(cmd='disp', op='shapes')
        said = (u.get('terrain_tool') or {}).get('wheel_said')
        check(hint and not sh.get('leading') and sh['ditch_dropped'] == d0 + 1 and u.get('tool') == 'Terrain' and said and 'отмен' in said,
              f'{how} mid-drag: the drag is dropped, the tool stays, it says so ({said!r}; hint shown while drawing: {hint})')
        e.call(cmd='input', steps=[{'move': scr((7750.0, -4400.0))}, {'sleep': 40}, {'release': 'left'}])
        drained(e)
        check(e.call(cmd='status')['undo'] == u0 and not (e.ui().get('rects') or {}).get('ctx:menu'), f'{how}: no undo step after the release')
        unchanged(how)
        if e.ui().get('rects', {}).get('report:ok'):
            e.click('report:ok')

    # another tool mid-drag (Q), back to the ditch, a click elsewhere: only the click's piece is dug
    u0 = e.call(cmd='status')['undo']
    lead(Q)
    e.inp({'key': 'q'}, frames=4)
    tool_mid = e.ui().get('tool')
    e.call(cmd='input', steps=[{'release': 'left'}])
    drained(e)
    check(tool_mid != 'Terrain' and not e.call(cmd='disp', op='shapes').get('leading') and e.call(cmd='status')['undo'] == u0,
          f'another tool mid-drag ({tool_mid}): the drag is dropped, nothing written')
    open_tool(e)
    e.click('terrain:brush:stamp')
    e.click('terrain:stamp:ditch')
    P = (8000.0, -4200.0)
    e.call(cmd='input', steps=[{'move': scr(P)}, {'sleep': 60}, {'press': 'left'}, {'sleep': 60}, {'release': 'left'}])
    drained(e)
    check(e.call(cmd='status')['undo'] == u0 + 1, 'back on the ditch, a click: one undo step')
    save(e)
    g3 = verts(VMF)
    far = [abs(a_[2] - b_[2]) for a_, b_ in zip(g2, g3) if math.hypot(a_[0] - P[0], a_[1] - P[1]) > r * 1.05]
    near_p = [a_[2] - b_[2] for a_, b_ in zip(g2, g3) if math.hypot(a_[0] - P[0], a_[1] - P[1]) < r * 0.3]
    check(max(far) < 1e-3 and max(near_p) > 0.3 * depth, f'only the clicked piece was dug, not the dropped path (worst elsewhere {max(far):.4f}, dug at the click {max(near_p):.1f})')

    # a release over the panel lays what was drawn over the map, at that release
    u0 = e.call(cmd='status')['undo']
    n0 = e.call(cmd='disp', op='shapes')['ditches']
    R2 = [(7300.0, -4100.0), (7700.0, -4100.0)]
    lead(R2)
    ww_, _ = e.window()
    e.call(cmd='input', steps=[{'move': [ww_ - 120, scr(R2[1])[1]]}, {'sleep': 60}, {'release': 'left'}])
    drained(e)
    sh = e.call(cmd='disp', op='shapes')
    check(e.call(cmd='status')['undo'] == u0 + 1 and sh['ditches'] == n0 + 1 and abs(sh['ditch_len'] - 400) < 40,
          f'released over the panel: the drawn ditch is dug then ({sh["ditch_len"]:.0f} units)')
finally:
    e.stop()

# reopen: the editor stands on the dug ground
mid = ((PATH[0][0] + PATH[1][0]) / 2, PATH[0][1])
want = T.Terrain(VMF).height(*mid)
e = Ed(tag + 'b', fresh_exe=False)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    v = e.rect('view') or [88, 38, 1228, 873]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    e.call(cmd='camera', pos=[mid[0], mid[1], want + 2000], ang=[89.9, 90])
    e.settle(20)
    open_tool(e)

    def at(sx, sy):
        e.inp({'move': [sx + 1, sy]}, {'move': [sx, sy]}, frames=6)
        return e.ui()['terrain_tool']['at']

    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]
    dx, dy = mid[0] - a0[0], mid[1] - a0[1]
    got = at(cx + (m[1][1] * dx - m[0][1] * dy) / det, cy + (-m[1][0] * dx + m[0][0] * dy) / det)
    print(f'   hovered {got}')
    check(got is not None and abs(got[2] - T.Terrain(VMF).height(got[0], got[1])) < 1.0,
          f'reopened: the ground under the cursor is the saved ditch ({got[2] if got else None:.1f} vs file {T.Terrain(VMF).height(got[0], got[1]) if got else 0:.1f})')
    old = T.Terrain(PRI + '/rp_widowsfield_a1.vmf').height(got[0], got[1]) if got else 0
    check(got is not None and old - got[2] > 0.5 * depth, f'and it is lower than the field was ({old:.1f} -> {got[2]:.1f})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
