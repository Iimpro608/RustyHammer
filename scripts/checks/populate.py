"""«Заселить», driven through the window's input at display scale 1.0 and 1.5.

Per scale, in a fresh sandbox with its own control port: «Растения» → «Заселить область…», a rectangle
dragged on the ground, a recipe tile; the preview shows dots and the count line; «Другой вариант» gives a
different layout, the density slider more things; the same seed gives the same plan. The plan keeps off
existing things, water and painted paths, trees stand in groups and bushes at their edge. «Применить» is one
undo step and Ctrl+Z gives the map back byte for byte; saved with Ctrl+S it replays through owner_edits and
the piece compiles with vbsp++ with every new prop in the static prop lump. Over the limit the plan is
refused with the reason; a whole-map plan of 5 000 things is timed and the window keeps answering.

usage: python populate.py [--scale 1.0,1.5] [--no-cut] [--exe <built exe>]"""
import math, os, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

_src = open(HERE + '/foliage_brush.py', encoding='utf-8').read()
_argv = sys.argv
exec(compile(_src[:_src.index('\nfor sc in SCALES:')], HERE + '/foliage_brush.py', 'exec'))
sys.argv = _argv


def pop(s):
    return s.st()['populate']


def wait_plan(s, timeout=120):
    t0 = time.time()
    while time.time() - t0 < timeout:
        p = pop(s)
        if p['state'] != 'planning':
            return s.e.call(cmd='populate', op='items') if p['state'] == 'ready' else p
        time.sleep(0.1)
    raise RuntimeError('plan did not finish')


def wait_laid(s, timeout=300):
    """Waits out the portions of «Применить»; returns the frame times seen meanwhile."""
    t0 = time.time()
    frames = []
    while time.time() - t0 < timeout:
        st = s.st()
        frames.append(st.get('frame_ms') or 0)
        if st['populate']['state'] != 'laying':
            return frames
        time.sleep(0.05)
    raise RuntimeError('laying did not finish')


def nn(pts):
    """Mean distance to the nearest other point, xy."""
    if len(pts) < 2:
        return 0.0
    return sum(min(math.dist(p, q) for j, q in enumerate(pts) if j != i) for i, p in enumerate(pts)) / len(pts)


def open_tool(s):
    e = s.e
    if not e.rect('tool:Растения'):
        e.click('group:things', frames=6)
    e.click('tool:Растения', frames=6)
    e.click('foliage:populate', frames=6)


def run(scale):
    s = Sand(scale, '_pop')
    e = s.e
    try:
        t0 = s.snap('t0')
        text0 = t0.decode('utf-8')
        base = ents(text0)
        spot = find_spot(e, base)
        # high above the open ground, looking almost straight down, so a drag covers a few thousand units
        s.cam([spot[0], spot[1] - 600, spot[2] + 3600], [75, 90])
        open_tool(s)
        check(e.rect('populate:area:rect') and e.rect('populate:recipe:forest_edge'), f'[{scale}] «Заселить область…» opens the area choice and the recipe tiles')
        s.shot('pop_open')
        check(pop(s)['state'] == 'idle', f'[{scale}] nothing is planned before a rectangle is drawn')

        v = s.view()
        w, h = v[2] - v[0], v[3] - v[1]
        a = [v[0] + w * 0.22, v[1] + h * 0.25]
        b = [v[0] + w * 0.78, v[1] + h * 0.85]
        s.stroke(a, b, frames=16, shot='pop_drag')
        p = wait_plan(s)
        s.e.settle(6)
        s.shot('pop_preview')
        print(f'[{scale}] plan:', {k: p.get(k) for k in ('count', 'by_row', 'ms', 'static_after', 'rejected')})
        check(p['state'] == 'ready' and p['count'] > 40 and p['recipe'] == 'forest_edge', f'[{scale}] the dragged rectangle plans «Лес с опушкой»: {p["count"]} things {p["by_row"]}')
        check(e.rect('populate:summary') is not None, f'[{scale}] the count line «+N вещей, статичных моделей станет …» is on the card')
        check(p['static_after'] == p['static_props'] + p['count'], f'[{scale}] static after = {p["static_props"]} + {p["count"]} = {p["static_after"]} of {p["static_limit"]}')
        items = p['items']
        seed1 = p['seed']

        # keeps off things, water and paths; groups and fringes
        old = [x[2] for x in base.values() if x[1]]
        def min_old(pt):
            return min((math.dist(pt[:2], o[:2]) for o in old), default=1e9)
        worst = min((min_old(it[1:3]) for it in items), default=1e9)
        check(worst >= 80 - 1, f'[{scale}] planned things keep at least 80 units from what already stands: closest {worst:.0f}')
        wet = 0
        for it in items[:60]:
            r = e.call(cmd='raycast', **{'from': [it[1], it[2], it[3] + 200]}, dir=[0, 0, -1])
            if r.get('hit') and 'water' in (r.get('material') or '').lower():
                wet += 1
        check(wet == 0, f'[{scale}] none of 60 sampled stands on water')
        trees = [it[1:3] for it in items if it[0] == 0]
        bushes = [it[1:3] for it in items if it[0] == 1]
        if len(trees) >= 15:
            rc = p['rect']
            area = abs(rc[2] - rc[0]) * abs(rc[3] - rc[1])
            # neighbours within a stand's reach against what even noise of the same count would give
            # twice the tree spacing: at a wider reach a small rectangle saturates even for noise
            r_ = 340.0
            seen = sum(1 for i, t in enumerate(trees) for j, u in enumerate(trees) if i != j and math.dist(t, u) < r_) / len(trees)
            even = (len(trees) - 1) / area * math.pi * r_ * r_
            check(seen > 1.5 * even, f'[{scale}] trees stand in groups: {seen:.1f} neighbours within {r_:.0f} units, even noise gives {even:.1f}')
        else:
            check(False, f'[{scale}] too few trees to judge grouping: {len(trees)}')
        if trees and bushes:
            to_tree = sorted(min(math.dist(bb, t) for t in trees) for bb in bushes)
            med = to_tree[len(to_tree) // 2]
            check(med < 9 * 52.49 + 5 and to_tree[0] >= 80 - 1, f'[{scale}] bushes fringe the trees: median {med:.0f} units to a tree, closest {to_tree[0]:.0f}')

        # «Другой вариант»: a new seed, a different layout
        e.click('populate:reseed', frames=4)
        p2 = wait_plan(s)
        s.e.settle(4)
        check(p2['seed'] != seed1 and p2['items'] != items, f'[{scale}] «Другой вариант»: seed {seed1} -> {p2["seed"]}, a different layout ({p2["count"]} things)')
        s.shot('pop_reseed')

        # density slider: a click near its right end
        sr = e.rect('populate:density')
        e.click_at(sr[0] + (sr[2] - sr[0]) * 0.85, (sr[1] + sr[3]) / 2, frames=4)
        p3 = wait_plan(s)
        check(p3['density'] > 1.5 and p3['count'] > p2['count'], f'[{scale}] the density slider to {p3["density"]:.2f}× gives more: {p2["count"]} -> {p3["count"]}')
        sr = e.rect('populate:density')
        e.click_at(sr[0] + (sr[2] - sr[0]) * 0.27, (sr[1] + sr[3]) / 2, frames=4)
        p4 = wait_plan(s)
        s.e.settle(4)

        # apply
        u0 = s.st()['undo']
        n = p4['count']
        e.click('populate:apply', frames=8)
        wait_laid(s)
        e.settle(4)
        st = pop(s)
        t1 = s.snap('t1')
        e1 = ents(t1.decode('utf-8'))
        new = {k: x for k, x in e1.items() if k not in base}
        s.shot('pop_applied')
        check(st['applied'] == n and len(new) == n, f'[{scale}] «Применить» laid {st["applied"]} ({len(new)} new in the file, plan {n})')
        check(s.st()['undo'] == u0 + 1, f'[{scale}] one undo step ({u0} -> {s.st()["undo"]})')
        check(e.rect('populate:applied') is not None, f'[{scale}] the card says what was laid and that Ctrl+Z takes it back')
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
        tz = s.snap('tz')
        check(tz == t0, f'[{scale}] Ctrl+Z gives the map back byte for byte ({len(tz)} vs {len(t0)})')

        # after the undo the card plans again; apply and save through the window
        p5 = wait_plan(s)
        s.e.settle(4)
        check(p5['state'] == 'ready' and not p5.get('stale'), f'[{scale}] after Ctrl+Z the preview is planned again on the restored map ({p5["count"]})')
        e.click('populate:apply', frames=8)
        wait_laid(s)
        e.settle(4)
        placed = pop(s)['applied']
        oe = s.W + '/owner_edits.json'
        c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        e.inp({'move': c}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
        t_0 = time.time()
        while time.time() - t_0 < 180 and not os.path.exists(oe):
            time.sleep(0.5)
        time.sleep(2)
        check(os.path.exists(oe), f'[{scale}] Ctrl+S wrote owner_edits ({placed} laid)')
        return s, placed
    except Exception:
        s.stop()
        raise


def determinism(scale):
    """Same seed, same inputs, same plan; and a plan over the limit is refused with the reason."""
    have = sum(1 for x in ents(open(GEN_VMF, encoding='utf-8').read()).values() if x[0] == 'prop_static')
    s = Sand(scale, '_poplim', {'WF_STATIC_LIMIT': str(have + 384 + 50)})
    e = s.e
    try:
        base = ents(s.snap('t0').decode('utf-8'))
        spot = find_spot(e, base)
        rect = [spot[0] - 1800, spot[1] - 1800, spot[0] + 1800, spot[1] + 1800]
        plans = []
        for _ in range(2):
            e.call(cmd='populate', op='plan', area='rect', rect=rect, recipe='forest_edge', seed=4242)
            plans.append(wait_plan(s)['items'])
        check(plans[0] == plans[1] and plans[0], f'[{scale}] the same seed gives the same plan ({len(plans[0])} things)')
        # over the limit: the window shows it and «Применить» is off
        s.cam([spot[0], spot[1] - 600, spot[2] + 3600], [75, 90])
        open_tool(s)
        e.click('populate:area:map', frames=4)
        p = wait_plan(s, 300)
        s.e.settle(4)
        s.shot('pop_over_limit')
        u0 = s.st()['undo']
        e.click('populate:apply', frames=6)
        check(not p['fits'] and s.st()['undo'] == u0, f'[{scale}] a whole-map plan of {p["count"]} with room for {p["room"]} does not fit, «Применить» lays nothing')
        ok, why = e.try_call(cmd='populate', op='apply')
        check(not ok and 'не влезает' in why and 'запасе' in why, f'[{scale}] asked anyway, it refuses with the reason: {why[:160]}')
    finally:
        s.stop()


def perf(scale):
    """A whole-map plan of about 5 000 things: planning time, the window answering meanwhile, apply time."""
    s = Sand(scale, '_popperf')
    e = s.e
    try:
        t0_bytes = s.snap('t0')
        idle = []
        t0 = time.time()
        while time.time() - t0 < 3:
            idle.append(s.st().get('frame_ms') or 0)
            time.sleep(0.05)
        im = sorted(idle)[len(idle) // 2]
        print(f'[{scale}] idle frames: slowest {max(idle):.0f} ms, median {im:.0f} ms')
        best = None
        for d in (0.9, 1.0, 1.2, 1.5):
            e.call(cmd='populate', op='plan', area='map', recipe='forest_edge', seed=99, density=d)
            t0 = time.time()
            answers = []
            # frames while planning and while the dots are drawn
            while time.time() - t0 < 4 or pop(s)['state'] == 'planning':
                answers.append(s.st().get('frame_ms') or 0)
                time.sleep(0.05)
            p = e.call(cmd='populate', op='items')
            wall = time.time() - t0
            print(f'[{scale}] map density {d}: {p["count"]} things, planner {p["ms"]} ms, {len(answers)} frames sampled, slowest {max(answers, default=0):.0f} ms')
            if p['count'] >= 5000:
                best = (d, p, wall, answers)
                break
        check(best is not None, f'[{scale}] a whole-map plan reaches 5 000 things')
        if best:
            d, p, wall, answers = best
            med = sorted(answers)[len(answers) // 2]
            check(med < 2 * im + 10 and max(answers) < 500, f'[{scale}] the window keeps its pace while {p["count"]} are planned and shown: median frame {med:.0f} ms (idle {im:.0f}), slowest {max(answers):.0f} ms')
            u0 = s.st()['undo']
            t0 = time.time()
            r = e.call(cmd='populate', op='apply')
            ta = time.time() - t0
            lay = wait_laid(s)
            tl = time.time() - t0
            st = pop(s)
            lm = sorted(lay)[len(lay) // 2] if lay else 0
            print(f'[{scale}] apply call {ta * 1000:.0f} ms, laid {st["applied"]} in {tl:.1f} s, frames while laying: median {lm:.0f} ms, slowest {max(lay, default=0):.0f} ms')
            check(st['applied'] == p['count'] == r['laying'] and s.st()['undo'] == u0 + 1, f'[{scale}] {st["applied"]} of {p["count"]} laid as one undo step')
            # no frame long enough to read as a freeze; single slow frames happen idle too on a busy machine
            check(ta < 0.5 and max(lay, default=0) < 500 and lm < im * 1.6 + 10, f'[{scale}] laying {p["count"]} keeps the window going: apply call {ta * 1000:.0f} ms, median frame {lm:.0f} ms (idle {im:.0f}), slowest {max(lay, default=0):.0f} ms (idle {max(idle):.0f}), {tl:.1f} s in all')
            t1 = s.snap('t_laid')
            e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
            check(s.snap('t_undone') == t0_bytes, f'[{scale}] one Ctrl+Z takes all {st["applied"]} back byte for byte')
    finally:
        s.stop()


for sc in SCALES:
    s, placed = run(sc)
    s.stop()
    rp, new = replay(s, placed)
    if CUT:
        cut(s, rp, new)
determinism(SCALES[0])
perf(SCALES[0])
print('FAILED' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
