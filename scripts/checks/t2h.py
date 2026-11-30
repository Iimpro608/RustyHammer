"""The «Поднять» hold cap with the camera moving, through real input on Вдовье поле: the left button held with the
cursor still while the view flies back and forth a little (right button held, W and S tapped), then held still
again; then a slow rub back and forth in place. The ground near the brush must not rise past the cap (48 units)
however the view or the cursor moved; from the saved map.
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
CAP = 48.0 + 0.05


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
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    held = time.time() - t0
    cam1 = e.call(cmd='camera')
    e.settle(10)
    save(e)
    g1 = verts(VMF)
    rise = max(b[2] - a_[2] for a_, b in zip(g0, g1))
    where = max(zip(g0, g1), key=lambda q: q[1][2] - q[0][2])[0]
    print(f'held {held:.1f} s; camera {cam0.get("pos")} -> {cam1.get("pos")}; brush at {at0}; highest rise {rise:.1f} at {where[:2]}')
    check(10 < rise <= CAP, f'a still cursor with the view flying a little stays under the cap: +{rise:.2f} (cap 48)')
    check(math.hypot(where[0] - at0[0], where[1] - at0[1]) < r, 'the rise is under the brush')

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
    check(10 < rise2 <= CAP, f'a slow rub in place stops at the cap: +{rise2:.2f} (cap 48)')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
