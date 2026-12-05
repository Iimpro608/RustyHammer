"""Helpers of the ground and tier checks: the control port, the map text and the built BSP."""
import re, struct, time

from terlib import *  # noqa: F401,F403

MAP = {}


TILE = 512


def rects(e):
    return (e.ui() or {}).get('rects', {})


def wait_rect(e, name, secs=10):
    t0 = time.time()
    while time.time() - t0 < secs:
        r = rects(e).get(name)
        if r:
            return r
        e.settle(4)
    return None


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6):
    r = wait_rect(e, name, 5)
    if not r:
        check(False, f'«{name}» on screen')
        return False
    # a button of the card below its fold (bigger letters, more buttons): roll the card to it as a beginner would
    rolled = False
    for _ in range(20):
        v = rects(e).get('card:view')
        if not v or not (v[0] <= mid(r)[0] <= v[2]) or (v[1] - 1 <= r[1] and r[3] <= v[3] + 1):
            break
        e.inp({'move': mid(v)}, {'wait': 2}, {'wheel': -2 if r[3] > v[3] else 2}, frames=4)
        rolled = True
        r = rects(e).get(name) or r
    if rolled:
        # the roll is animated: aim where the button comes to rest, not where it was passing
        e.settle(20)
        r = rects(e).get(name) or r
    e.inp({'move': mid(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def px(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def gs(e):
    return e.call(cmd='ground_sel', op='info')


def last_label(e):
    h = e.call(cmd='history').get('undo') or []
    return h[-1].get('label') if h else None


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def save(e):
    ctrl(e, 's')
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if rects(e).get('report:ok'):
                click(e, 'report:ok')
            return open(MAP['path'], 'rb').read()
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def to_select(e):
    for _ in range(4):
        if e.ui().get('tool') == 'Select':
            return
        e.key('Escape', frames=4)


def solids(text):
    """{id: body} of the world's brushes."""
    return {int(m.group(1)): m.group(0) for m in re.finditer(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)".*?\n\t\}', text, re.S)}


def ground_ids(text):
    return {k for k, v in solids(text).items() if 'dispinfo' in v}


def box(body):
    pts = [[float(x) for x in p.split()] for p in re.findall(r'\(([-\d. e]+)\)', body)]
    return [min(p[a] for p in pts) for a in range(3)], [max(p[a] for p in pts) for a in range(3)]


def sky_x(text):
    """West and east outside of the sky box: the slabs of TOOLSSKYBOX."""
    xs = [box(b) for b in solids(text).values() if 'TOOLS/TOOLSSKYBOX' in b and 'dispinfo' not in b]
    return min(b[0][0] for b in xs), max(b[1][0] for b in xs)


def distances(body):
    return [float(x) for row in re.findall(r'"row\d+" "([^"]*)"', re.search(r'distances\s*\{(.*?)\}', body, re.S).group(1)) for x in row.split()]


def text_of(b):
    return b.decode('utf-8').replace('\r\n', '\n')


def audit(e, where, box_names):
    u = e.ui() or {}
    r = u.get('rects') or {}
    boxes = [r[n] for n in box_names if n in r]
    t = u.get('texts') or {}

    def inside(rc):
        return any(rc[0] >= b[0] - 2 and rc[2] <= b[2] + 2 and rc[1] >= b[1] - 2 and rc[3] <= b[3] + 2 for b in boxes)
    cut = [c for c in t.get('cut') or [] if inside(c['rect'])]
    over = [o for o in t.get('overlap') or [] if inside(o['a_rect'])]
    check(boxes and not cut and not over, f'{where}: no cut or overlapping text ({len(cut)} cut {[c["text"] for c in cut][:4]}, {len(over)} over)')


def drag(e, a, b, frames=16):
    e.inp({'move': a}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 200}, frames=10)


def take_ground(e, at):
    to_select(e)
    e.inp({'move': px(e, at)}, {'sleep': 150}, {'click': 'left'}, {'sleep': 100}, frames=10)
    return gs(e)


def edge_drag(e, side, units, z):
    """Drag the handle of `side` by `units` along its axis, measured on screen where the handle stands."""
    r = wait_rect(e, f'ground:edge:{side}', 5)
    if not r:
        check(False, f'handle {side} on screen')
        return
    p = gs(e)['piece']
    lo, hi = p['lo'], p['hi']
    a = 0 if side in ('west', 'east') else 1
    at = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, z]
    at[a] = hi[a] if side in ('east', 'north') else lo[a]
    to = list(at)
    to[a] += units
    s0, s1 = px(e, at), px(e, to)
    c = mid(r)
    drag(e, c, [c[0] + s1[0] - s0[0], c[1] + s1[1] - s0[1]])


def cross_visible(path, split_z):
    """Pairs of clusters, one under `split_z` and one over it, that the visibility data lets see each other."""
    data = open(path, 'rb').read()

    def lump(i):
        o, n = struct.unpack_from('<ii', data, 8 + i * 16)
        return data[o:o + n]
    vis, leaves = lump(4), lump(10)
    if len(vis) < 4:
        return None
    n = struct.unpack_from('<i', vis, 0)[0]
    zs = {}
    for k in range(len(leaves) // 32):
        contents, cluster = struct.unpack_from('<ih', leaves, k * 32)
        if cluster < 0:
            continue
        lo = struct.unpack_from('<3h', leaves, k * 32 + 8)
        hi = struct.unpack_from('<3h', leaves, k * 32 + 14)
        zs.setdefault(cluster, []).append((lo[2] + hi[2]) / 2)
    low = {c for c, z in zs.items() if max(z) < split_z}
    high = {c for c, z in zs.items() if min(z) > split_z}
    pairs = 0
    for c in low:
        i = struct.unpack_from('<i', vis, 4 + c * 8)[0]
        bits = bytearray((n + 7) // 8)
        o = 0
        while o < len(bits):
            b = vis[i]
            i += 1
            if b:
                bits[o] = b
                o += 1
            else:
                o += vis[i]
                i += 1
        pairs += sum(1 for h in high if bits[h >> 3] & (1 << (h & 7)))
    return pairs if low and high else None

def calm(e):
    """Close what a fresh map offers over the view (first steps, the game-light offer), so drags land on the map."""
    for name in ('starter:close', 'daylight:offer_no'):
        if wait_rect(e, name, 2):
            click(e, name, frames=6)

def same_map(a, b):
    """The same brushes and entities, in any order: a save in between lets undo put a restored brush at the end."""
    ents = lambda t: sorted(re.findall(r'\nentity\n\{.*?\n\}', t, re.S))
    return solids(a) == solids(b) and ents(a) == ents(b)


def finish():
    print(f'\n{len(FAILS)} failed' if FAILS else '\nall passed', flush=True)
    raise SystemExit(1 if FAILS else 0)

def reopened(e):
    """Open the map again and write it from the editor's memory (a thing put and taken back), so a load that lost
    something shows in the file."""
    e.call(cmd='open', path=MAP['path'], force=True)
    e.opened()
    e.settle(8)
    e.call(cmd='place', **{'class': 'info_target'}, pos=[0, 0, 4000])
    save(e)
    ctrl(e, 'z')
    return text_of(save(e))