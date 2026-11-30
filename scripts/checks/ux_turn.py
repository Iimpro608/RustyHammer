"""Fine steps, Ctrl without snapping, three turning rings and the step strip, through real input.

On a small new map of its own: a crate placed in the middle.
- defaults: grid 1, angle 5°, snapping on;
- an X arrow drag ends on a whole unit that is not a multiple of 16; with Ctrl held it ends off whole units,
  and the status line says «без привязки» while Ctrl is down;
- «Вращать» shows three rings; each one hovered offers itself and turns only its own number of «angles»
  (П yaw, Н pitch, К roll) by a multiple of 5°; the readout names the angle while dragging;
- Ctrl+S writes those angles into the VMF; the map reopened reads them back;
- the step strip beside the tools: its buttons change the move step and the angle step, its box turns
  snapping off and on.

usage: ux_turn.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, math, os, re, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, dist, lerp, new_map, until

e = Ed()
e.wait_loaded()
folder = new_map(e, 'turn')
e.settle(10)

MODELS = ['models/props_junk/wood_crate001a.mdl', 'models/props_c17/oildrum001.mdl', 'models/props_borealis/bluebarrel001.mdl']
pid = None
for m in MODELS:
    r = e.try_call(cmd='place', model=m)
    if 'error' not in r:
        pid = r['entity']['id']
        break
if not e.check(pid is not None, f'a prop placed on the new map ({MODELS})'):
    sys.exit(e.done() or 1)
e.call(cmd='select', clear=True)
PLACED = len(e.call(cmd='history')['undo'])
o = e.ent(pid)['origin']
CAM = dict(pos=[o[0] - 150, o[1] - 150, o[2] + 110], ang=[28, 45])


def view():
    return e.ui().get('view_rect') or [78, 38, 1228, 874]


def fresh():
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='camera', **CAM)
    e.settle(10)


def undo_moves():
    """Takes back the drags since the prop was placed, never the placing itself."""
    while len(e.call(cmd='history')['undo']) > PLACED:
        e.call(cmd='undo')
    e.settle(3)


def ang(i):
    return e.ent(i).get('angles') or [0.0, 0.0, 0.0]


def is_whole(v):
    return abs(v - round(v)) < 0.01


def handles():
    return e.ui()['handles']


def pick():
    """Clicks the prop where it is on screen. Its handles, shown once through the port, say where its origin
    is; the click itself is a real one a little above it, on the body."""
    e.call(cmd='select', ids=[pid])
    e.settle(4)
    c = handles().get('centre')
    e.call(cmd='select', clear=True)
    e.settle(3)
    if not c:
        return None
    for _ in range(20):
        for dy in (-12, -20, -6, -30, 0):
            p = [c[0], c[1] + dy * e.ui().get('zoom', 1.0)]
            e.inp({'move': p}, frames=3)
            if pid in (e.ui().get('hover_ids') or []):
                e.click(p)
                if pid not in [x['id'] for x in e.call(cmd='list', selected=True, limit=3)['entities']]:
                    return None
                # the card opening on the right narrows the view: F brings the prop into its middle
                e.inp({'move': [view()[0] + 20, view()[3] - 20]}, {'key': 'f'}, frames=4)
                last = [None]

                def still():
                    c2 = handles().get('centre')
                    ok = c2 is not None and last[0] is not None and dist(c2, last[0]) < 0.5
                    last[0] = c2
                    return ok
                until(still, 8)
                time.sleep(0.5)
                return handles().get('centre')
        e.settle(10)
    return None


# ---------------------------------------------------------------- defaults
v = e.call(cmd='view')
e.check(v['grid'] == 1 and v['angle_snap'] == 5 and v['snap'] is True, f'D defaults: grid 1, angle 5°, snapping on ({v})')

# ---------------------------------------------------------------- arrow drag: whole units, not 16s
fresh()
p = pick()
e.check(p is not None, f'A the prop is under the pointer ({p})')
e.key('w', frames=4)
e.shot('A_selected')
print('  handles', {k: handles().get(k) for k in ('centre', 'tips', 'hover')})
e.check(e.ui().get('tool') == 'Move', f'A W takes «Двигать» ({e.ui().get("tool")})')
def arrow():
    """An arrow along the ground (X or Y) whose tip lies well inside the view: its index, grab and direction."""
    h = handles()
    vr = view()
    for i in (0, 1):
        tip = (h.get('tips') or [None, None])[i]
        if tip and vr[0] + 90 < tip[0] < vr[2] - 90 and vr[1] + 90 < tip[1] < vr[3] - 90:
            c = h['centre']
            d = [tip[0] - c[0], tip[1] - c[1]]
            n = math.hypot(*d) or 1
            return i, lerp(c, tip, 0.85), [d[0] / n, d[1] / n]
    return None


AX = 'xy'
got = arrow()
e.check(got is not None, f'A an X or Y arrow lies inside the view ({handles().get("tips")})')
moved = None
if got:
    i, a, u = got
    o0 = e.ent(pid)['origin'][i]
    for px in (47, 61, 83, 29):
        b = [a[0] + u[0] * px, a[1] + u[1] * px]
        e.inp({'move': a}, frames=3)
        hv = handles()['hover']
        e.drag(a, b, frames=10)
        o1 = e.ent(pid)['origin'][i]
        moved = (hv, o1)
        if abs(o1 - o0) > 0.5 and abs(o1 % 16) > 0.01 and abs(o1 % 16 - 16) > 0.01:
            break
        undo_moves()
    e.shot('A_arrow_moved')
    e.check(moved is not None and moved[0] == AX[i], f'A the {AX[i].upper()} arrow took the press ({moved})')
    if moved:
        o1 = moved[1]
        e.check(abs(o1 - o0) > 0.5 and is_whole(o1) and abs(o1 % 16) > 0.01, f'A moved by the arrow it ends on a whole unit, not on a 16: {AX[i]} {o0} -> {o1:.3f}')
        undo_moves()

# ---------------------------------------------------------------- Ctrl: off the grid, and the status line says so
got = arrow()
if got:
    i, a, u = got
    b = [a[0] + u[0] * 53, a[1] + u[1] * 53]
    o0 = e.ent(pid)['origin'][i]
    e.inp({'move': a}, {'wait': 2}, {'key_down': 'Control'}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': b, 'frames': 10}}, {'wait': 2}, frames=3)
    hint = handles().get('drag_hint') or ''
    e.shot('C_ctrl_drag')
    e.inp({'release': 'left'}, {'wait': 2}, {'key_up': 'Control'}, frames=4)
    o1 = e.ent(pid)['origin'][i]
    e.check('без привязки' in hint, f'C while Ctrl is held the status line says «без привязки» ({hint!r})')
    e.check(abs(o1 - o0) > 1 and not is_whole(o1), f'C with Ctrl the arrow drag ends off whole units: {AX[i]} {o0} -> {o1:.3f}')
    undo_moves()
e.settle(3)

# ---------------------------------------------------------------- the step strip
e.inp({'move': [view()[0] + 300, view()[1] + 300]}, frames=3)
strip = e.mark('step:strip')
e.check(strip is not None, f'S the step strip is shown with «Двигать» ({strip})')
if strip:
    vr = view()
    e.check(strip[0] >= vr[0] - 2 and strip[2] <= vr[2], f'S the strip lies inside the view {strip} / {vr}')
    e.shot('S_strip_move')
    for name, want in (('step:bigger', 2), ('step:bigger', 4), ('step:smaller', 2)):
        e.click(centre(e.mark(name)), frames=6)
        g = e.call(cmd='view')['grid']
        e.check(g == want, f'S «{name.split(":")[1]}» sets the move step to {want} (now {g})')
    e.click(centre(e.mark('step:smaller')), frames=6)
    e.click(centre(e.mark('step:snap')), frames=6)
    e.check(e.call(cmd='view')['snap'] is False, 'S the box turns snapping off')
    e.shot('S_snap_off')
    e.click(centre(e.mark('step:snap')), frames=6)
    e.check(e.call(cmd='view')['snap'] is True and e.call(cmd='view')['grid'] == 1, 'S and on again; the step is back at 1')

# ---------------------------------------------------------------- three rings
fresh()
pick()
e.key('e', frames=6)
e.inp({'move': [view()[0] + 40, view()[1] + 40]}, frames=4)
h = handles()
rings = {'ring': h.get('ring'), 'ring_pitch': h.get('ring_pitch'), 'ring_roll': h.get('ring_roll')}
e.shot('R_rings')
e.check(all(rings.values()), f'R «Вращать» shows three rings ({[k for k, v in rings.items() if v]})')
strip = e.mark('step:strip')
e.check(strip is not None, 'R the strip is shown with «Вращать»')
if strip:
    e.click(centre(e.mark('step:bigger')), frames=6)
    a15 = e.call(cmd='view')['angle_snap']
    e.click(centre(e.mark('step:smaller')), frames=6)
    e.click(centre(e.mark('step:smaller')), frames=6)
    a1 = e.call(cmd='view')['angle_snap']
    e.click(centre(e.mark('step:bigger')), frames=6)
    e.check(a15 == 15 and a1 == 1 and e.call(cmd='view')['angle_snap'] == 5, f'R the strip steps the angle 5 -> 15, then 1, then back to 5 ({a15}, {a1})')

# which number of «angles» each ring turns
OWN = {'ring': 1, 'ring_pitch': 0, 'ring_roll': 2}
WORD = {'ring': 'поворот', 'ring_pitch': 'наклон', 'ring_roll': 'крен'}
vr = view()


def inside(q):
    return vr[0] + 30 < q[0] < vr[2] - 30 and vr[1] + 30 < q[1] < vr[3] - 30


for code in ('ring_pitch', 'ring_roll', 'ring'):
    e.inp({'move': [vr[0] + 40, vr[1] + 40]}, frames=4)
    h = handles()
    pts = h.get(code) or []
    others = [q for k in rings if k != code for q in (h.get(k) or [])]
    # the grab point farthest from the other rings, with its neighbour on the ring in view
    best = None
    for j in range(len(pts) - 1):
        a, b = pts[j], pts[j + 1]
        q = lerp(a, b, 0.5)
        if not (inside(a) and inside(q)) or dist(a, b) < 25:
            continue
        sep = min((dist(a, o) for o in others), default=999)
        if best is None or sep > best[0]:
            best = (sep, a, q)
    if not e.check(best is not None and best[0] > 20, f'{code}: a grab point clear of the other rings ({best and best[0]:.0f} px)'):
        continue
    _, a, q = best
    e.inp({'move': a}, frames=4)
    hv = handles()['hover']
    e.shot(f'R_{code}_hover')
    e.check(hv == code, f'{code}: the ring takes the pointer (hover {hv})')
    before = ang(pid)
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': q, 'frames': 12}}, {'wait': 3}, frames=3)
    ro = handles().get('readout') or ''
    e.shot(f'R_{code}_drag')
    e.inp({'release': 'left'}, frames=6)
    after = ang(pid)
    k = OWN[code]
    turned = after[k] - before[k]
    turned = (turned + 180) % 360 - 180
    rest = [i for i in range(3) if i != k]
    e.check(WORD[code] in ro, f'{code}: the readout names «{WORD[code]}» while dragging ({ro!r})')
    e.check(abs(turned) >= 5 and abs(turned / 5 - round(turned / 5)) < 0.01, f'{code}: its own angle [{k}] turned by a multiple of 5°: {before} -> {after}')
    e.check(all(abs(after[i] - before[i]) < 0.01 for i in rest), f'{code}: the other two angles stay: {before} -> {after}')
    e.shot(f'R_{code}_after')
final = ang(pid)
e.check(sum(1 for x in final if abs(x) > 0.01) >= 2, f'R the crate is tilted: angles {final}')
e.inp({'move': [vr[0] + 40, vr[1] + 40]}, {'key': 'Escape'}, frames=6)
e.call(cmd='select', clear=True)
e.settle(6)
e.shot('R_tilted')

# ---------------------------------------------------------------- save, the VMF, reopen
e.inp({'move': [vr[0] + 300, vr[1] + 300]}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
path = until(lambda: (lambda m: m if m and os.path.exists(m) else None)(e.call(cmd='app', op='state').get('map')), 20)
e.check(path is not None and path.lower().endswith('.vmf'), f'V Ctrl+S wrote the map ({path})')
if path:
    want = ' '.join(f'{x:g}' for x in final)

    def saved():
        t = open(path, encoding='utf-8', errors='replace').read()
        for blk in re.findall(r'entity\s*\{(.*?)\n\}', t, re.S):
            if '"model"' in blk and re.search(r'"classname"\s+"prop_', blk):
                m = re.search(r'"angles"\s+"([^"]+)"', blk)
                return [float(x) for x in m.group(1).split()] if m else None
        return None
    got = until(lambda: (lambda s: s if s and all(abs(s[i] - final[i]) < 0.01 for i in range(3)) else None)(saved()), 20) or saved()
    e.check(got is not None and all(abs(got[i] - final[i]) < 0.01 for i in range(3)), f'V the VMF holds the new angles: {got} (want {want})')
    e.call(cmd='app', op='open', path=path, force=True)
    end = time.time() + 120
    while time.time() < end:
        s = e.call(cmd='status')
        if s.get('loaded') or s.get('state') == 'ready':
            break
        time.sleep(0.5)
    e.settle(10)
    ents = [x for x in e.call(cmd='list', limit=50)['entities'] if x.get('model')]
    back = (ents[0].get('angles') or [0.0, 0.0, 0.0]) if ents else None
    e.check(back is not None and all(abs(back[i] - final[i]) < 0.01 for i in range(3)), f'V reopened, the prop reads the same angles: {back}')
    e.call(cmd='camera', **CAM)
    e.settle(20)
    e.shot('V_reopened')

sys.exit(1 if e.done() else 0)
