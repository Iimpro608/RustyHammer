"""Turning blocks by the ring with a step, on a map from «Новая карта», through input.
- a block picked by a click, «Вращать» (E): the step strip offers 5° 15° 45° 90° for blocks, 15° is on;
- a ring drag ends on a multiple of 15° (the long side's direction says so); one undo step gives the block
  back byte for byte; with Ctrl held the turn is free;
- 90° picked on the strip: four ring drags of +90° each are one undo step each, every corner stays on whole
  units, and after the fourth the block's text is the same as at the start, byte for byte;
- 15°: the readout says the corners go off the grid, the card says so after; the texture did not slide (the
  texture coordinates at each corner of each face are the same before and after);
- save → reopen keeps the turned block; vbsp++ on the saved map is quiet and the BSP has the 15° planes.
Usage: turn_blocks.py [scale]
Own sandbox scratchpad/sbturn, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import math, os, re, shutil, struct, subprocess, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbturn'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfturn.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'turn{int(scale * 100)}'
for d in ('maps', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
import json  # noqa: E402
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def wait(cond, limit=20, step=0.3):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def px(p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def info():
    return ed.call(cmd='brush', op='info')


def text(b):
    return ed.call(cmd='brush', op='text', brush=b)['text']


def corners(b):
    return ed.call(cmd='brush', op='corners', brush=b)['corners']


def undo_len():
    return len(ed.call(cmd='history')['undo'])


def nums(s):
    return [float(x) for x in re.findall(r'-?[\d.]+(?:e-?\d+)?', s)]


def sides(t):
    """Per side: plane points, (u axis, u shift, u scale), (v axis, ...)."""
    out = []
    for blk in re.findall(r'side\s*\{(.*?)\}', t, re.S):
        pl = nums(re.search(r'"plane" "([^"]+)"', blk).group(1))
        u = nums(re.search(r'"uaxis" "([^"]+)"', blk).group(1))
        v = nums(re.search(r'"vaxis" "([^"]+)"', blk).group(1))
        out.append(([pl[0:3], pl[3:6], pl[6:9]], u, v))
    return out


def plane_of(pts):
    a, b, c = pts
    e1 = [a[i] - b[i] for i in range(3)]
    e2 = [c[i] - b[i] for i in range(3)]
    n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]]
    ln = math.sqrt(sum(x * x for x in n))
    n = [x / ln for x in n]
    return n, sum(n[i] * b[i] for i in range(3))


def uv(ax, p):
    return sum(ax[i] * p[i] for i in range(3)) / ax[4] + ax[3]


def long_dir(b):
    """Direction of the block's long bottom edge, in degrees 0..180."""
    cs = corners(b)
    zl = min(c[2] for c in cs)
    bot = [c for c in cs if abs(c[2] - zl) < 0.01]
    best = None
    for i in range(len(bot)):
        for j in range(i + 1, len(bot)):
            d = math.dist(bot[i][:2], bot[j][:2])
            # the long side, not the diagonal: of the edges from the lowest-x corner
            if best is None or d > best[0]:
                best = (d, bot[i], bot[j])
    # the diagonal is the longest pair; the long side is the longer of the two edges at its end
    d, a, c = best
    others = [p for p in bot if p is not a and p is not c]
    e = max(((math.dist(a[:2], o[:2]), o) for o in others), key=lambda x: x[0])[1]
    return math.degrees(math.atan2(e[1] - a[1], e[0] - a[0])) % 180


def whole(b):
    return all(abs(x - round(x)) < 1e-9 for c in corners(b) for x in c)


def ring():
    return (ed.call(cmd='ui').get('handles') or {}).get('ring') or []


def readout():
    return (ed.call(cmd='ui').get('handles') or {}).get('readout') or ''


def read_deg(ro):
    m = re.search(r'поворот ([+-]?\d+(?:,\d+)?)°', ro or '')
    return float(m.group(1).replace(',', '.')) if m else None


def view():
    return ed.ui().get('view_rect') or [0, 0, 1280, 800]


def ring_start():
    """A ring point well inside the view and its index."""
    vr = view()
    pts = ring()
    inside = [j for j, q in enumerate(pts) if vr[0] + 60 < q[0] < vr[2] - 60 and vr[1] + 60 < q[1] < vr[3] - 60]
    if not inside:
        return None, pts
    # the one nearest the bottom of the screen: the ring there faces the eye best
    j = max(inside, key=lambda k: pts[k][1])
    return j, pts


def turn_to(target, hold_ctrl=False, steps=30):
    """Presses on the ring and goes round it point by point until the readout says `target`; returns the
    readout seen last before the release (and releases)."""
    j, pts = ring_start()
    if j is None:
        return None
    n = len(pts)
    a = pts[j]
    pre = [{'key_down': 'Control'}] if hold_ctrl else []
    ed.inp({'move': a}, {'wait': 3}, *pre, {'press': 'left'}, {'wait': 2}, frames=3)
    seen = ''
    for way in (1, -1):
        stop = False
        for s in range(1, n // 2 + 1):
            p0, p1 = pts[(j + way * (s - 1)) % n], pts[(j + way * s) % n]
            # small steps along each chord of the ring: its points lie tens of degrees apart
            for k in range(1, 9):
                q = [p0[0] + (p1[0] - p0[0]) * k / 8, p0[1] + (p1[1] - p0[1]) * k / 8]
                ed.inp({'drag': {'to': q, 'frames': 2}}, {'wait': 2}, frames=2)
                seen = readout()
                d = read_deg(seen)
                if d is not None and (d == target or (target is None and abs(d) > 20)):
                    stop = True
                    break
                if d is not None and target is not None and abs(d) > abs(target) + 1:
                    stop = True
                    break
            if stop:
                break
        if read_deg(seen) == target or target is None:
            break
        ed.inp({'drag': {'to': a, 'frames': 6}}, {'wait': 2}, frames=3)
    ed.shot(f'drag_{target}')
    post = [{'key_up': 'Control'}] if hold_ctrl else []
    ed.inp({'release': 'left'}, {'wait': 3}, *post, frames=8)
    return seen


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Поворот блоков'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    if ed.rect('daylight:hint_ok'):
        ed.click('daylight:hint_ok')
    for s in ed.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
        ed.call(cmd='move', ids=[s['id']], to=[-900, -900, ground_z(-900, -900) + 8])

    g = round(max(ground_z(x, y) for x in (-100, 0, 100) for y in (-100, 0, 100))) + 32
    ed.call(cmd='brush', op='box', lo=[0, 0, g], hi=[56, 24, g + 64])
    A = info()['ids'][0]
    ed.key('Escape', frames=4)
    T0 = text(A)
    cam([28 - 170, 12 - 170, g + 230], [42, 45])

    # 1. picked by a click, «Вращать»: the strip has the block steps, 15° on
    ed.inp({'move': px((28, 12, g + 64))}, {'wait': 4}, {'click': 'left'}, frames=8)
    check(info()['ids'] == [A], f'a click picks the block: {info()["ids"]}')
    ed.key('e', frames=8)
    ed.inp({'move': [view()[0] + 40, view()[1] + 40]}, frames=4)
    strip = wait(lambda: ed.rect('step:turn:15'), 10)
    check(strip is not None and all(ed.rect(f'step:turn:{a}') for a in (5, 45, 90)), 'the step strip shows 5° 15° 45° 90° for blocks')
    check(info().get('turn_step') == 15, f'15° is the default step for blocks: {info().get("turn_step")}')
    check(ed.rect('step:smaller') is None, 'no −/+ for blocks: the chips are the choice')
    check(len(ring()) > 8, f'the turning ring is shown for the block ({len(ring())} points)')
    print(ed.shot('1_rings'))

    # 2. a drag on the ring ends on a multiple of 15°; one undo step back, byte for byte
    n0 = undo_len()
    ro = turn_to(None)
    d = long_dir(A)
    check(read_deg(ro) is not None and abs(read_deg(ro)) % 15 == 0, f'the readout by the cursor says a multiple of 15°: {ro!r}')
    dev = min(d % 15, 15 - d % 15)
    check(text(A) != T0 and dev < 1e-3, f'the block turned by a multiple of 15°: long side at {d:.4f}°')
    check(undo_len() == n0 + 1, f'one undo step: {n0} -> {undo_len()}')
    print(ed.shot('2_turned_15s'))
    ctrl('z')
    check(text(A) == T0, 'Ctrl+Z gives the block back byte for byte')

    # 3. Ctrl held: free
    ro = turn_to(None, hold_ctrl=True)
    d = long_dir(A)
    dev = min(d % 15, 15 - d % 15)
    check(dev > 0.05, f'with Ctrl the turn is free: long side at {d:.3f}° ({ro!r})')
    ctrl('z')
    check(text(A) == T0, 'undone')

    # 4. 90°: four quarter turns by the ring, then the block is the same text
    ed.click('step:turn:90', frames=6)
    check(info().get('turn_step') == 90, f'the 90° chip sets the step: {info().get("turn_step")}')
    n0 = undo_len()
    ok = []
    for k in range(4):
        ro = turn_to(90)
        ok.append((read_deg(ro), whole(A)))
        if k == 0:
            print(ed.shot('4_quarter'))
    check(all(r == 90 for r, _ in ok), f'four ring drags of +90°: {ok}')
    check(all(w for _, w in ok), 'every corner on whole units after each quarter turn')
    check(undo_len() == n0 + 4, f'one undo step each: {n0} -> {undo_len()}')
    T4 = text(A)
    check(T4 == T0, 'after four quarter turns the block\'s text is the same as at the start, byte for byte')
    if T4 != T0:
        print(T0, '\n----\n', T4)

    # 5. 15°: the warning, texture lock
    ed.click('step:turn:15', frames=6)
    piv = info().get('turn_pivot')
    ro = turn_to(15)
    check(read_deg(ro) == 15 and 'не на сетке' in ro, f'the readout warns the corners go off the grid: {ro!r}')
    T15 = text(A)
    d = long_dir(A)
    check(abs(d - 15) < 1e-3, f'turned by 15°: long side at {d:.4f}°')
    s0, s1 = sides(T0), sides(T15)
    th = math.radians(15)

    def rot(p):
        x, y = p[0] - piv[0], p[1] - piv[1]
        return [piv[0] + x * math.cos(th) - y * math.sin(th), piv[1] + x * math.sin(th) + y * math.cos(th), p[2]]
    worst, n = 0.0, 0
    cs0 = [[x, y, z] for x in (0, 56) for y in (0, 24) for z in (g, g + 64)]
    for k, (a, b) in enumerate(zip(s0, s1)):
        nrm, dd = plane_of(a[0])
        for v in cs0:
            if abs(sum(nrm[i] * v[i] for i in range(3)) - dd) > 1e-6:
                continue
            w = rot(v)
            for ax in (1, 2):
                worst = max(worst, abs(uv(a[ax], v) - uv(b[ax], w)))
            n += 1
    check(n == 24 and worst < 0.05, f'texture glued to the faces: texture coordinates at {n} face corners differ by at most {worst:.4f} texel')
    ed.key('Escape', frames=4)
    ed.inp({'move': px((28, 12, g + 64))}, {'wait': 4}, {'click': 'left'}, frames=8)
    if ed.rect('brush:off_turn') is None and ed.rect('seg:Свойства'):
        ed.click('seg:Свойства', frames=6)
    check(wait(lambda: ed.rect('brush:off_turn'), 8) is not None and info().get('off_turn') == 1, f'the card says the block is off the right angle ({info().get("off_turn")})')
    print(ed.shot('5_card_15'))

    # 6. save, reopen, vbsp
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    check(text(A) == T15, 'reopened: the turned block is the same text')
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(__file__), 'h_vbsp.py'), path], capture_output=True, text=True, errors='replace')
    print(r.stdout[-1500:])
    check(r.returncode == 0, 'vbsp++ on the saved map: no bad brush, no warning')
    bsp = os.path.join(SB, 'sbhouse', 'vbsp', os.path.splitext(os.path.basename(path))[0] + '.bsp')
    if os.path.exists(bsp):
        b = open(bsp, 'rb').read()
        ofs, ln = struct.unpack('<ii', b[8 + 16:8 + 16 + 8])
        planes = [struct.unpack('<3ff', b[o:o + 16]) for o in range(ofs, ofs + ln, 20)]
        want = [(math.cos(math.radians(a)), math.sin(math.radians(a))) for a in (15, 105, 195, 285)]
        hits = {k for k, (c, s) in enumerate(want) for p in planes if abs(p[0] - c) < 1e-4 and abs(p[1] - s) < 1e-4 and abs(p[2]) < 1e-6}
        check(len(hits) == 4, f'the BSP has the turned block\'s four upright planes at 15°: {sorted(hits)}')
    else:
        check(False, f'no BSP at {bsp}')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
