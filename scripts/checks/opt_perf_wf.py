"""How long each «Оптимизация» search takes on the Widows Field map and the longest frame while it runs.

A sandbox copy of the map (given as the argument) is opened; the frame times are measured with the mode open and
idle, then around each search: the summary count, hidden faces, small blocks, doors, small models. The searches that
run on a worker must not hold a frame; the ones on the main thread are timed.

usage: python opt_perf_wf.py <copy of rp_widowsfield_a1.vmf>"""
import json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

SRC = sys.argv[1]
A.W = A.SB + '/sbperfwf'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfperf.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
d = f'{A.MAPS}/wfcopy'
os.makedirs(d)
vmf = f'{d}/wfcopy.vmf'
shutil.copyfile(SRC, vmf)
json.dump({'format': 1, 'name': 'wfcopy', 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/wfcopy.rhproj', 'w'), indent=1)


def perf(e, reset=False):
    return e.call(cmd='perf', reset=reset)


def worst(p):
    """Longest frame, 99th percentile and frames over 50 ms of the measurement."""
    return f"{p.get('ms_max')} (p99 {p.get('ms_p99')}, avg {p.get('ms_avg')}, over 50 ms: {p.get('hitches_50ms')})"


def measure(e, what, start, done, limit=600):
    e.settle(4)
    perf(e, reset=True)
    t0 = time.time()
    start()
    while time.time() - t0 < limit:
        r = done()
        if r is not None:
            break
        time.sleep(0.2)
    sec = time.time() - t0
    p = perf(e)
    print(f'  {what}: {sec:.1f} s, longest frame {worst(p)} ms, result {json.dumps(r, ensure_ascii=False)[:160]}')
    check(r is not None, f'{what}: finished in {sec:.1f} s')
    return sec, p, r


def longest(p):
    return p.get('ms_max') or 0


# a worker search must not show as a pause; the doors and models searches run on the main thread once per press
WORKER_MS, MAIN_MS = 50, 150


e = A.Ed('perf', args=[vmf])
try:
    e.wait_loaded(timeout=1800)
    e.key('Escape', frames=6)
    e.settle(60)
    perf(e, reset=True)
    time.sleep(8)
    p0 = perf(e)
    print('  idle, another mode:', worst(p0))

    def summary_done():
        s = e.call(cmd='opt', op='summary')
        return s if s['counts'] and not s['busy'] and s['rev'] == s['now'] else None
    _, p1, s = measure(e, 'mode opened + summary count', lambda: e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=2), summary_done)
    perf(e, reset=True)
    time.sleep(8)
    p2 = perf(e)
    print('  idle, «Оптимизация» open:', worst(p2))
    check(longest(p1) <= MAIN_MS, f'opening the mode and counting: longest frame {longest(p1)} ms (limit {MAIN_MS})')
    check(longest(p2) <= WORKER_MS, f'the mode open and idle does not stutter: longest frame {longest(p2)} ms')

    def hidden_done():
        h = e.call(cmd='opt', op='hidden')
        return {'count': h['count'], 'ms': h['ms']} if h['scanned'] and not h['busy'] else None
    _, ph, _ = measure(e, 'hidden faces', lambda: e.call(cmd='opt', op='hidden_scan'), hidden_done)
    check(longest(ph) <= WORKER_MS, f'hidden faces search holds no frame: {longest(ph)} ms')

    def detail_done():
        x = e.call(cmd='opt', op='detail')
        return {'count': x['count'], 'ms': x['ms']} if x['scanned'] and not x['busy'] else None
    _, pd, _ = measure(e, 'small blocks', lambda: e.call(cmd='opt', op='detail_scan'), detail_done)
    check(longest(pd) <= WORKER_MS, f'small blocks search holds no frame: {longest(pd)} ms')

    def portal_done():
        x = e.call(cmd='opt', op='portal')
        return {'count': x['count'], 'covered': x.get('covered')} if x['scanned'] else None
    _, pp, _ = measure(e, 'doors (main thread)', lambda: e.call(cmd='opt', op='portal_scan'), portal_done)
    check(longest(pp) <= MAIN_MS, f'doors search: longest frame {longest(pp)} ms (limit {MAIN_MS})')

    def fade_done():
        x = e.call(cmd='opt', op='fade')
        return {'count': x['count'], 'tris': x.get('tris'), 'note': x.get('note')}
    _, pf, _ = measure(e, 'small models (main thread)', lambda: e.try_call(cmd='opt', op='fade_small'), fade_done)
    check(longest(pf) <= MAIN_MS, f'small models: longest frame {longest(pf)} ms (limit {MAIN_MS})')
    s = e.call(cmd='opt', op='summary')
    print('  summary timing: main', s.get('main_ms'), 'ms, worker', s.get('worker_ms'), 'ms; counts', s.get('counts'))
    check(s.get('counts') is not None and (s.get('main_ms') or 0) <= MAIN_MS, f'summary counted, {s.get("main_ms")} ms on the main thread')
    check(True, 'shot ' + e.shot('1_opt'))
finally:
    e.stop()
A.finish()
