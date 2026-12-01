"""The per-press cap of «Поднять» and «Опустить», through real input on Вдовье поле. One press moves any point of
the ground by at most 96 units, so: the left button held with the cursor still while the view flies back and forth
(right button held, W and S tapped), a slow rub in place, and a slow drift in steps just over a quarter of the
radius all stay at or under 96 everywhere, and the cursor says why the brush stopped; a second press on the same
spot goes deeper. Strokes across, away from and toward a low camera, and one up a steep slope, dig evenly along
their length. Heights from the saved map.
usage: t2h.py   env TER_SCALE for the UI scale, TER_EXE for another build"""
import math, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f't2h{int(scale * 10)}' + os.environ.get('TER_TAG', '')
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
C = (-1216.0, 5644.0)
C2 = (-1216.0, 5364.0)
CAP = 96.0 + 0.05


def verts(path):
    import re
    out = []
    text = open(path, encoding='utf-8').read()
    for m in re.finditer(r'\n\t\tside\n\t\t\{\n(.*?)\n\t\t\}\n', text, re.S):
        s = m.group(1)
        if 'dispinfo' in s:
            p = T.Patch(s)
            out += [tuple(v) for row in p.pos for v in row]
    return out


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


g0 = verts(VMF)
z0 = T.Terrain(VMF).height(*C)
e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    ww, wh = e.window()
    cx, cy = ww / 2, wh / 2
    pitch, dist = 40, 900
    a = math.radians(pitch)
    e.call(cmd='camera', pos=[C[0] - dist * math.cos(a), C[1], z0 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    at0 = e.ui()['terrain_tool']['at']
    r = e.ui()['terrain_tool']['radius']
    cam0 = e.call(cmd='camera')
    # 2 s still, 4 s with the view flying a few units forward and back, 4 s still again
    steps = [{'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'sleep': 2000}, {'press': 'right'}, {'sleep': 100}]
    for _ in range(20):
        steps += [{'key_down': 'w'}, {'sleep': 50}, {'key_up': 'w'}, {'sleep': 50}, {'key_down': 's'}, {'sleep': 50}, {'key_up': 's'}, {'sleep': 50}]
    steps += [{'release': 'right'}, {'sleep': 4000}, {'release': 'left'}]
    t0 = time.time()
    e.call(cmd='input', steps=steps)
    said = set()
    while e.call(cmd='status')['input_pending']:
        w_ = (e.ui().get('terrain_tool') or {}).get('wheel_said')
        if w_:
            said.add(w_)
        time.sleep(0.2)
    held = time.time() - t0
    cam1 = e.call(cmd='camera')
    e.settle(10)
    save(e)
    g1 = verts(VMF)
    rise = max(b[2] - a_[2] for a_, b in zip(g0, g1))
    where = max(zip(g0, g1), key=lambda q: q[1][2] - q[0][2])[0]
    print(f'held {held:.1f} s; camera {cam0.get("pos")} -> {cam1.get("pos")}; brush at {at0}; highest rise {rise:.1f} at {where[:2]}')
    check(10 < rise <= CAP, f'a still cursor with the view flying a little stays under the cap: +{rise:.2f} (cap 96)')
    check(math.hypot(where[0] - at0[0], where[1] - at0[1]) < r, 'the rise is under the brush')
    check(any('нажмите снова' in x for x in said), f'while the cap holds the brush, the cursor says to press again: {sorted(said)}')

    # a second press on the same spot goes deeper
    e.call(cmd='camera', pos=[C[0] - dist * math.cos(a), C[1], z0 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(6)
    e.call(cmd='input', steps=[{'move': [cx + 1, cy]}, {'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'sleep': 6000}, {'release': 'left'}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(10)
    save(e)
    g1b = verts(VMF)
    again = max(b[2] - a_[2] for a_, b in zip(g1, g1b))
    total = max(b[2] - a_[2] for a_, b in zip(g0, g1b))
    print(f'second press: +{again:.1f}, both presses +{total:.1f}')
    check(10 < again <= CAP and total > CAP + 10, f'a second press on the same spot raises it further: +{again:.1f}, +{total:.1f} in all')

    # a slow rub: the cursor goes back and forth 30 units each side of the spot for 12 s
    z2 = T.Terrain(VMF).height(*C2)
    e.call(cmd='camera', pos=[C2[0] - dist * math.cos(a), C2[1], z2 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    p0 = e.ui()['terrain_tool']['at']
    e.inp({'move': [cx, cy + 40]}, {'move': [cx, cy + 41]}, frames=6)
    p1 = e.ui()['terrain_tool']['at']
    per_px = math.hypot(p1[0] - p0[0], p1[1] - p0[1]) / 41
    amp = 30 / per_px
    steps = [{'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}]
    t0 = time.time()
    k = 0
    while k < 240:
        # one sweep a second, 20 cursor moves per sweep
        steps += [{'move': [cx, cy + amp * math.sin(k / 20 * 2 * math.pi)]}, {'sleep': 50}]
        k += 1
    steps += [{'release': 'left'}]
    g1 = verts(VMF)
    e.call(cmd='input', steps=steps)
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    rubbed = time.time() - t0
    e.settle(10)
    save(e)
    g2 = verts(VMF)
    rise2 = max(b[2] - a_[2] for a_, b in zip(g1, g2))
    print(f'rubbed {rubbed:.1f} s, ±{amp:.0f} px (30 units): highest rise {rise2:.2f}')
    check(10 < rise2 <= CAP, f'a slow rub in place stops at the cap: +{rise2:.2f} (cap 96)')

    # a slow drift: ten steps of 0.3 radius, resting 0.8 s at each, all in one press
    C3 = (-1216.0, 6000.0)
    z3 = T.Terrain(VMF).height(*C3)
    e.call(cmd='camera', pos=[C3[0] - dist * math.cos(a), C3[1], z3 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    q0 = e.ui()['terrain_tool']['at']
    e.inp({'move': [cx + 40, cy]}, {'move': [cx + 41, cy]}, frames=6)
    q1 = e.ui()['terrain_tool']['at']
    step_px = 0.3 * r / (math.hypot(q1[0] - q0[0], q1[1] - q0[1]) / 41)
    steps = [{'move': [cx - 5 * step_px, cy]}, {'wait': 2}, {'press': 'left'}]
    for i in range(11):
        x_ = cx + (i - 5) * step_px
        if i:
            for k in range(1, 5):
                steps += [{'move': [x_ - step_px + step_px * k / 4, cy]}, {'sleep': 30}]
        steps += [{'sleep': 800}]
    steps += [{'release': 'left'}]
    g3 = verts(VMF)
    e.call(cmd='input', steps=steps)
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(10)
    save(e)
    g4 = verts(VMF)
    d = [(b[2] - a_[2], a_) for a_, b in zip(g3, g4)]
    rise3 = max(x for x, _ in d)
    span = [q for x, q in d if x > 24]
    reach = max((math.hypot(q[0] - u[0], q[1] - u[1]) for q in span for u in span[:1] + span[-1:]), default=0)
    print(f'drift in {step_px:.0f} px steps (0.3 radius): highest rise {rise3:.2f}, ground raised over 24 spans {reach:.0f} units')
    check(10 < rise3 <= CAP, f'a slow drift in quarter-radius steps keeps every point at or under the cap: +{rise3:.2f}')
    check(reach > 2 * r, f'the drift raised a long strip, not one spot ({reach:.0f} units, radius {r})')

    # the castle lesson's hill: press, hold 1.5 s, then circle ±150 around the spot, 1.5 s at each corner; the
    # lesson wants 72 (a person's height) from that one press
    C4 = (-1216.0, 6500.0)
    z4 = T.Terrain(VMF).height(*C4)
    e.call(cmd='camera', pos=[C4[0] - dist * math.cos(a), C4[1], z4 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    o = e.ui()['terrain_tool']['at']
    e.inp({'move': [cx + 40, cy]}, {'move': [cx + 41, cy]}, frames=6)
    sx = e.ui()['terrain_tool']['at']
    e.inp({'move': [cx, cy + 40]}, {'move': [cx, cy + 41]}, frames=6)
    sy = e.ui()['terrain_tool']['at']
    ux_, uy_ = 150 / (math.hypot(sx[0] - o[0], sx[1] - o[1]) / 41), 150 / (math.hypot(sy[0] - o[0], sy[1] - o[1]) / 41)
    q = [(cx, cy), (cx - ux_, cy - uy_), (cx + ux_, cy - uy_), (cx + ux_, cy + uy_), (cx - ux_, cy + uy_), (cx, cy)]
    steps = [{'move': q[0]}, {'wait': 3}, {'press': 'left'}, {'sleep': 1500}]
    for a_, b_ in zip(q, q[1:]):
        steps += [{'move': [a_[0] + (b_[0] - a_[0]) * k / 6, a_[1] + (b_[1] - a_[1]) * k / 6]} for k in range(1, 7)]
        steps.append({'sleep': 1500})
    steps += [{'wait': 3}, {'release': 'left'}]
    g5 = verts(VMF)
    e.call(cmd='input', steps=steps)
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(10)
    save(e)
    g6 = verts(VMF)
    hill = max(b[2] - a_[2] for a_, b in zip(g5, g6))
    print(f'lesson stroke: hill +{hill:.1f}')
    check(72 <= hill <= CAP, f'hold and circle as the lesson asks: a hill of +{hill:.1f}, at least the lesson\'s 72 and at most the cap')
finally:
    e.stop()

# strokes from a low camera: away from it, toward it and across, and one up a steep slope. «Опустить» at strength 100
# (one pass would take about 206 off): every point the stroke passes over stops at the cap, so the stroke is as deep
# at its far end as at its start; lowered ground does not rise in front of a low camera and catch the cursor
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
M = (-1250.0, 5420.0)
# the slope rises about 400 over the 400 of the stroke (45 degrees), seen from the side
SLOPE_M = (-852.0, 10028.0)
STROKES = {'across': [(-1250.0, 5220.0), (-1250.0, 5620.0)], 'away': [(-1450.0, 5420.0), (-1050.0, 5420.0)], 'toward': [(-1050.0, 5420.0), (-1450.0, 5420.0)],
           'slope': [(-852.0, 9828.0), (-852.0, 10228.0)]}
e = Ed(tag + 's', fresh_exe=False)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    ww, wh = e.window()
    cx, cy = ww / 2, wh / 2
    zm = T.Terrain(VMF).height(*M)
    pitch = 15
    e.call(cmd='camera', pos=[M[0] - 1000, M[1], zm + 1000 * math.tan(math.radians(pitch))], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.click('terrain:brush:lower')
    e.inp({'move': [cx, cy]}, {'key_down': 'Shift'}, {'wheel': 13}, {'key_up': 'Shift'}, frames=6)
    check(e.ui()['terrain_tool']['strength'] == 100, f'strength 100 by Shift+wheel ({e.ui()["terrain_tool"]["strength"]})')

    def at(sx, sy):
        e.inp({'move': [sx + 1, sy]}, {'move': [sx, sy]}, frames=6)
        return e.ui()['terrain_tool']['at']

    def find(p, s0):
        """The screen point whose ground hit is at `p`: Newton steps with the slope measured by hovers."""
        s_ = list(s0)
        for _ in range(8):
            g = at(*s_)
            if g is None:
                s_ = [s_[0], s_[1] + 20]
                continue
            dx, dy = p[0] - g[0], p[1] - g[1]
            if math.hypot(dx, dy) < 6:
                return s_, g
            gx, gy = at(s_[0] + 6, s_[1]), at(s_[0], s_[1] + 6)
            j = [[(gx[0] - g[0]) / 6, (gy[0] - g[0]) / 6], [(gx[1] - g[1]) / 6, (gy[1] - g[1]) / 6]]
            det = j[0][0] * j[1][1] - j[0][1] * j[1][0]
            s_ = [s_[0] + (j[1][1] * dx - j[0][1] * dy) / det, s_[1] + (-j[1][0] * dx + j[0][0] * dy) / det]
        return s_, at(*s_)
    def aim(m, pitch_, back):
        zm_ = T.Terrain(VMF).height(*m)
        e.call(cmd='camera', pos=[m[0] - back * math.cos(math.radians(pitch_)), m[1], zm_ + back * math.sin(math.radians(pitch_))], ang=[pitch_, 0])
        e.settle(10)
    paths = {}
    for name, (a_, b_) in STROKES.items():
        if name == 'slope':
            aim(SLOPE_M, 35, 1100)
        sp, last = [], (cx, cy)
        for f in (0.0, 0.25, 0.5, 0.75, 1.0):
            p = (a_[0] + (b_[0] - a_[0]) * f, a_[1] + (b_[1] - a_[1]) * f)
            last, got = find(p, last)
            check(got is not None and math.hypot(got[0] - p[0], got[1] - p[1]) < 25, f'{name}: the cursor finds {p} ({got})')
            sp.append(last)
        paths[name] = sp
    rises, vols = {}, {}
    aim(M, pitch, 1000 / math.cos(math.radians(pitch)))
    for name, (a_, b_) in STROKES.items():
        if name == 'slope':
            aim(SLOPE_M, 35, 1100)
        v0 = verts(VMF)
        t0 = T.Terrain(VMF)
        sp = paths[name]
        steps = [{'move': sp[0]}, {'wait': 2}, {'press': 'left'}, {'sleep': 30}]
        for q0, q1 in zip(sp, sp[1:]):
            for k in range(1, 11):
                steps += [{'move': [q0[0] + (q1[0] - q0[0]) * k / 10, q0[1] + (q1[1] - q0[1]) * k / 10]}, {'sleep': 40}]
        steps += [{'release': 'left'}]
        e.call(cmd='input', steps=steps)
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(8)
        save(e)
        v1 = verts(VMF)
        # over every patch the stroke reached, seams included: nothing past the cap, and the copies of a seam vertex
        # in neighbouring patches still at one height
        moved = [(w[2] - q[2], q) for q, w in zip(v0, v1) if abs(w[2] - q[2]) > 0.01]
        seams, split = {}, 0.0
        for q, w in zip(v0, v1):
            seams.setdefault((round(q[0], 1), round(q[1], 1)), []).append((q[2], w[2]))
        for c_ in seams.values():
            if len(c_) > 1 and max(x for x, _ in c_) - min(x for x, _ in c_) < 0.01:
                split = max(split, max(y for _, y in c_) - min(y for _, y in c_))
        shared = sum(1 for _, q in moved if len(seams[(round(q[0], 1), round(q[1], 1))]) > 1)
        deepest = max((abs(d_) for d_, _ in moved), default=0.0)
        check(deepest <= CAP and split < 0.05 and shared > 0, f'{name}: {shared} seam vertices moved, deepest change {deepest:.2f} (cap 96), widest gap at a seam {split:.3f}')
        L = math.hypot(b_[0] - a_[0], b_[1] - a_[1])
        ux, uy = (b_[0] - a_[0]) / L, (b_[1] - a_[1]) / L
        # the deepest point of each cross-section of the stroke: from a low camera the cursor's ground point slides
        # away as the ground under it sinks, so the dug line is not exactly the drawn one
        rises[name] = []
        for f in (0.25, 0.5, 0.75):
            p = (a_[0] + (b_[0] - a_[0]) * f, a_[1] + (b_[1] - a_[1]) * f)
            sec = [q[2] - w[2] for q, w in zip(v0, v1) if abs((q[0] - p[0]) * ux + (q[1] - p[1]) * uy) < 40 and abs(-(q[0] - p[0]) * uy + (q[1] - p[1]) * ux) < 320]
            rises[name].append(max(sec) if sec else 0.0)
        t1 = T.Terrain(VMF)
        # ground taken away over the stroke's band, on a 16-unit grid; the band runs past both ends because the
        # brush is where the cursor's ray meets the sunk ground, which slides it along the view
        vol = 0.0
        for i in range(-25, int(L / 16) + 26):
            for k in range(-20, 21):
                x, y = a_[0] + ux * i * 16 - uy * k * 16, a_[1] + uy * i * 16 + ux * k * 16
                h0, h1 = t0.height(x, y), t1.height(x, y)
                if h0 is not None and h1 is not None:
                    vol += (h0 - h1) * 256
        vols[name] = vol
        print(f'   {name}: lowered at a quarter, half, three quarters of the stroke {[round(x, 1) for x in rises[name]]}')
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
        save(e)
    print(f'   ground taken away: {", ".join(f"{k} {v / 1e6:.2f}" for k, v in vols.items())} (million cubic units)')
    for name, got in rises.items():
        # from a low camera a stroke away covers far ground in few dabs and falls a little short of the cap
        check(all(0.7 * 96 < g <= CAP for g in got), f'{name}: every quarter of the stroke lowered near the cap, no deeper ({[round(x, 1) for x in got]})')
    for name in ('away', 'toward'):
        check(vols[name] > 0.7 * vols['across'], f'{name} from a low camera: as much ground taken as across ({vols[name] / 1e6:.2f} vs {vols["across"] / 1e6:.2f})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
