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
