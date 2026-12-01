"""What a click on «Туман» and «Светлее, чтобы работать» costs on the Widows Field working copy (sandbox sbworld).

usage: world_toggle_cost.py [--limit <ms>]

The map is switched to «Как в игре (быстро)» on the bar; each switch is clicked several times. Read off the editor's log: how long
each rebuild of the light buffer took; off the frame counter: the slowest frame around the clicks. --limit asserts
the slowest frame around a click under that many ms and that no click rebuilds the buffer."""
import json, os, re, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ['WF_CONTINUOUS'] = '1'
import worldlib as lib

args = sys.argv[1:]
LIMIT = float(args[args.index('--limit') + 1]) if '--limit' in args else None
lib.install_copy()
if not os.path.exists(lib.EDIT):
    lib.fresh_sandbox()
e = lib.Ed('togglecost', lib.EDIT, scale=1.0, shown=True, extra={'fps_limit': 0, 'vsync': False, 'background_fps': 0})
ERR = f'{lib.W}/togglecost.err'


def rect(n):
    return ((e.call(cmd='ui') or {}).get('rects') or {}).get(n)


def settle(frames=6):
    e.call(cmd='input', steps=[{'wait': frames}])
    while e.call(cmd='status').get('input_pending'):
        time.sleep(0.02)


def click(n):
    r = rect(n)
    if r is None:
        raise RuntimeError(f'no rect {n}')
    e.call(cmd='input', steps=[{'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}])
    settle(4)


def busy():
    return (e.call(cmd='status').get('light') or {}).get('busy')


def rebuilds():
    t = open(ERR, encoding='utf-8', errors='replace').read()
    return [float(m) for m in re.findall(r'свет: буфер \d+ КБ за (\d+) мс', t)]


out = {}
try:
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 300 and busy():
        time.sleep(0.5)
    if not rect('light:mode'):
        click('group:light')
    s = e.call(cmd='status').get('light') or {}
    if s.get('mode') != 'Как в игре (быстро)':
        # the map opens in the flat view: the middle of the three modes on the bar
        q = rect('light:mode')
        e.call(cmd='input', steps=[{'move': [q[0] + (q[2] - q[0]) * 0.5, (q[1] + q[3]) / 2]}, {'wait': 2}, {'click': 'left'}])
        settle(4)
        t0 = time.time()
        while time.time() - t0 < 300 and (busy() or (e.call(cmd='status').get('light') or {}).get('mode') != 'Как в игре (быстро)'):
            time.sleep(0.5)
        s = e.call(cmd='status').get('light') or {}
    places = {p['name']: p for p in json.load(open('C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/shots.json', encoding='utf-8'))}
    p = places['hamlet_street']
    e.call(cmd='camera', pos=p['position'], ang=p['angles'][:2])
    settle(20)
    time.sleep(3)
    out['mode'] = s.get('mode')
    for name in ('light:fog', 'light:brighter'):
        before = len(rebuilds())
        worst = []
        for k in range(6):
            e.call(cmd='perf', reset=True)
            click(name)
            time.sleep(1.5)
            worst.append(e.call(cmd='perf', reset=True).get('ms_max'))
        after = rebuilds()[before:]
        out[name] = {'rebuild_ms': after, 'worst_frame_ms': worst}
        print(name, out[name], flush=True)
        if LIMIT is not None:
            lib.check(not after, f'{name}: the light buffer is not rebuilt for a view switch: {after}')
            lib.check(max(w or 0 for w in worst) <= LIMIT, f'{name}: slowest frame around a click {max(w or 0 for w in worst)} ms (limit {LIMIT})')
    e.call(cmd='perf', reset=True)
    time.sleep(3)
    out['idle'] = e.call(cmd='perf', reset=True)
    print('idle', {k: out['idle'].get(k) for k in ('ms_p50', 'ms_p99', 'ms_max')}, flush=True)
finally:
    try:
        e.call(cmd='quit')
    except Exception:
        pass
    try:
        e.proc.wait(30)
    except Exception:
        e.proc.kill()
print(json.dumps(out, ensure_ascii=False))
lib.done()
