"""Shared steps of the checks of «Труба» and «Купол»: real input waited for on the editor's state."""
import fixlib as F
import freegeo as G
from fixlib import check

M = 52.4934
PAINT = 'DEV/DEV_MEASUREGENERIC01B'
NODRAW = 'TOOLS/TOOLSNODRAW'


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def send(e, *steps):
    e.call(cmd='input', steps=list(steps))
    F.until(lambda: not e.status()['input_pending'], 10, 0.02)


def until(f, secs=5.0):
    return F.until(f, secs, 0.05)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def owner(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r.get('owner') if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def undo_n(e):
    return e.status()['undo']


def keys(e, *ks, ctrl=False):
    steps = [{'key_down': 'Control'}] if ctrl else []
    steps += [{'key': k} for k in ks]
    if ctrl:
        steps.append({'key_up': 'Control'})
    send(e, *steps)


def card(e):
    return e.call(cmd='ui').get('brush_card') or {}


def rnd(e):
    return card(e).get('round') or {}


def recipe(e):
    return rnd(e).get('recipe') or {}


def block(e):
    return e.call(cmd='ui').get('block') or {}


def type_into(e, mark, value):
    e.click(mark, frames=2)
    send(e, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'})


def pick(e, p):
    e.call(cmd='tool', name='select')
    until(lambda: e.call(cmd='ui').get('tool') == 'Select')
    keys(e, 'Escape')
    q = px(e, p)[0]
    send(e, {'move': [q[0] + 6, q[1] + 4]})
    send(e, {'move': q})
    send(e, {'click': 'left'})
    until(lambda: picked(e))
    return picked(e)


def whole(e, p, name, n=None):
    got = pick(e, p)
    o = {owner(e, i) for i in got}
    check(len(o) == 1 and len(got) >= 2 and (n is None or len(got) == n), f'{name}: a click picks the whole block: {len(got)} pieces, owners {o}')
    until(lambda: rnd(e).get('editable') is not None)
    return sorted(got)


def drag(e, a, b, alt_px=0):
    """The button pressed at ground point `a`, dragged to `b`; with `alt_px` Alt is held and the mouse goes up."""
    p, q = px(e, a, b)
    send(e, {'move': [p[0] + 6, p[1] + 4]})
    send(e, {'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2], 'frames': 8}}, {'drag': {'to': q, 'frames': 8}}, {'wait': 3})
    until(lambda: block(e).get('box') is not None)
    if alt_px:
        h0 = block(e).get('height')
        send(e, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [q[0], q[1] - alt_px], 'frames': 16}}, {'wait': 3})
        until(lambda: block(e).get('height') != h0)
    return q


def release(e, alt=False):
    send(e, {'release': 'left'}, {'wait': 2})
    if alt:
        send(e, {'key_up': 'Alt'})


def proper(name, texts):
    bad = [f for f in (G.fault(t) for t in texts) if f]
    check(not bad, f'{name}: every piece is a closed convex block: {bad[:3]}')


def look(texts):
    """How many sides are nodraw, smoothed, and the materials of the outside of the curve."""
    ss = [s for t in texts for s in G.sides(t)]
    return (sum(1 for s in ss if s['material'] == NODRAW), sum(1 for s in ss if s['smooth'] == '1'),
            [s['material'] for s in ss if s['smooth'] == '1' and abs(s['n'][2]) < 0.1 and s['w'] > 40])


def outer_sides(texts, c):
    out = []
    for i, t in texts.items():
        for k, s in enumerate(G.sides(t)):
            if s['smooth'] == '1' and s['w'] - (s['n'][0] * c[0] + s['n'][1] * c[1]) > 40:
                out.append((i, k))
    return out




def turned_corners(rc, deg):
    """Where a pipe of recipe `rc` turned `deg` about the upright has its corners: each snapped to whole units
    in the pipe's own frame (the frame turned by `deg`), and the exact circle beside them."""
    import math
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    o, (rx, ry), t, h, n = rc['centre'], rc['r'], rc['wall'], rc['h'], rc['sides']
    steps = n * rc['arc'] // 360
    snapped, exact = [], []
    for k in range(steps + (0 if rc['arc'] == 360 else 1)):
        a = ((k + 0.5) * 2 * math.pi / n - math.pi / 2) if rc['arc'] == 360 else k * 2 * math.pi / n
        for ax, ay in ((rx, ry), (rx - t, ry - t)):
            for (x, y), out in (((round(ax * math.cos(a)), round(ay * math.sin(a))), snapped), ((ax * math.cos(a), ay * math.sin(a)), exact)):
                for z in (0, round(h)):
                    out.append((o[0] + x * c - y * s, o[1] + x * s + y * c, o[2] + z))
    return snapped, exact


def turned_right(e, name, deg):
    """Every corner of the picked pipe where the turned pipe puts it, within a unit of the turned circle."""
    rc = recipe(e)
    along = rc.get('along') or [1, 0, 0]
    import math
    want = (math.cos(math.radians(deg)), math.sin(math.radians(deg)))
    check(abs(along[0] - want[0]) < 1e-6 and abs(along[1] - want[1]) < 1e-6, f"{name}: the frame of the pipe turned {deg}°: {along}")
    snapped, exact = turned_corners(rc, deg)
    bad = []
    for i in picked(e):
        for c in G.corners(text(e, i))[0]:
            ds = min(math.dist(c, w) for w in snapped)
            de = min(math.dist(c, w) for w in exact)
            if ds > 0.01 or de > 1.0:
                bad.append((i, [round(x, 3) for x in c], round(ds, 3), round(de, 3)))
    check(not bad, f"{name}: every corner on its turned place (snapped in the frame of the pipe, within a unit of the circle): {bad[:3]}")


def lit_shot(e, name, cam):
    """A frame in «Как в игре (запечённый)», the light of the last build: smoothing groups reach the light
    only through the compiler, the editor's quick view shades every face flat. Switched on the light bar of
    «Свет» and back."""
    import time
    if e.rect('job:close'):
        e.click('job:close', frames=4)
        until(lambda: e.rect('job:win') is None)
    e.call(cmd='camera', **cam)
    e.click('tool:Свет', frames=6)
    until(lambda: e.rect('light:mode') is not None, 10)
    q = e.rect('light:mode')
    w = (q[2] - q[0]) / 3
    e.click_at(q[0] + w * 2.5, (q[1] + q[3]) / 2, frames=10)
    light = lambda: e.call(cmd='status').get('light') or {}
    ready = lambda: light().get('mode') == 'Как в игре (запечённый)' and not any(x in (light().get('status') or '') for x in ('читаю', 'раскладываю'))
    t0 = time.time()
    while time.time() - t0 < 120 and not ready():
        time.sleep(0.5)
    check(ready() and not light().get('error'), f'the baked light of the build is on: {light().get("mode")} {light().get("status")} {light().get("error")}')
    until(lambda: True, 1.5)
    print(e.shot(name))
    e.click_at(q[0] + w * 0.5, (q[1] + q[3]) / 2, frames=10)
    until(lambda: light().get('mode') == 'Ровный свет', 20)
    e.call(cmd='tool', name='select')
