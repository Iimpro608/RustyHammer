"""Frame time of each light view and shadow setting, standing and flying, with a frame of each.

usage: world_light_cost.py [scale] [--map wf|lesson] [--built] [--out <json>] [--limits]
  wf      the Widows Field working copy (sandbox sbworld, 224 lamps, the generator's build as the baked light)
  lesson  a copy of the owner's «Мини-замок» lesson map (sandbox sbworldlc); without --built it has no build,
          with --built a draft build is made first through «Собрать»
  --limits  assert the frame time limits of LIMITS instead of only reporting

The window is shown: a hidden one is paced by the system. Frame limit, vsync and the background limit are off
so the times are the editor's own."""
import json, os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
# frames all the time, not only on change, and the GPU time of each render pass
os.environ['WF_CONTINUOUS'] = '1'
os.environ['WF_GPU_TIMES'] = '1'

args = sys.argv[1:]
scale = float(args[0]) if args and not args[0].startswith('--') else 1.0
which = args[args.index('--map') + 1] if '--map' in args else 'wf'
BUILT = '--built' in args
LIMITS_ON = '--limits' in args
OUT = args[args.index('--out') + 1] if '--out' in args else None
FLY_S = 3.0
STAND_S = 3.0
PERF = {'fps_limit': 0, 'vsync': False, 'background_fps': 0}
OWNER = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbworld_water/orig'
# median frame, ms, a beginner's map view must stay under; standing and flying
LIMITS = {'Ровный': 25.0, 'Быстрый': 33.0, 'Запечённый': 33.0}
STATES = [('Ровный', 0, None), ('Быстрый', 1, 0), ('Быстрый', 1, 1), ('Быстрый', 1, 2), ('Быстрый', 1, 3), ('Запечённый', 2, None)]
FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


class _Shown:
    def __getattr__(self, k):
        return getattr(subprocess, k)

    @staticmethod
    def Popen(a, *x, **kw):
        return subprocess.Popen([v for v in a if v != '--hidden'], *x, **kw)


if which == 'wf':
    import worldlib as lib
    lib.install_copy()
    if not os.path.exists(lib.EDIT):
        lib.fresh_sandbox()
    e = lib.Ed(f'cost{which}{int(scale * 100)}', lib.EDIT, scale=scale, shown=True, extra=PERF)
    SHOTS, LOG = lib.SHOTS, e.log
    CAMS = {'street': None}
    places = {s['name']: s for s in json.load(open('C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/shots.json', encoding='utf-8'))}
    s = places['hamlet_street']
    CAMS = {'street': dict(pos=s['position'], ang=s['angles'][:2])}
else:
    import nmlib as lib
    lib.subprocess = _Shown()
    sys.argv = [sys.argv[0], str(scale)]
    nmlib_tag = f'cost{which}{int(scale * 100)}'
    lib.W = lib.SB + '/sbworldlc'
    lib.SHOTS, lib.MAPS, lib.EXE = lib.W + '/shots', lib.W + '/maps', lib.W + '/bin/wfworldlc.exe'
    lib.PORTS = range(27930, 27940)
    shutil.rmtree(lib.W + '/maps', ignore_errors=True)
    shutil.rmtree(lib.W + '/out', ignore_errors=True)
    os.makedirs(lib.W + '/lad/RustyHammer', exist_ok=True)
    open(lib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
    lib.install_copy(os.environ.get('WF_EXE', lib.SB + '/worldtarget/release/rusty-hammer.exe'))
    dst = lib.MAPS + '/urok_cost'
    shutil.rmtree(dst, ignore_errors=True)
    os.makedirs(dst)
    for f in os.listdir(OWNER):
        if f.endswith(('.vmf', '.rhproj')):
            shutil.copy2(os.path.join(OWNER, f), dst)
    path = dst + '/' + next(f for f in os.listdir(dst) if f.endswith('.vmf'))
    sp = lib.W + '/settings.json'
    st = json.load(open(sp, encoding='utf-8')) if os.path.exists(sp) else {}
    st.update(PERF)
    st.update({'tour_done': True, 'simple': False})
    json.dump(st, open(sp, 'w', encoding='utf-8'))
    e = lib.Ed(nmlib_tag, {'WF_SOUND_VOLUME': '0'}, args=(path,), scale=scale)
    SHOTS, LOG = lib.SHOTS, f'{lib.W}/{nmlib_tag}.log'
    CAMS = {'castle': dict(pos=[0, -1700, 800], ang=[43, 90])}


def ui():
    return e.call(cmd='ui') or {}


def rect(n):
    return (ui().get('rects') or {}).get(n)


def settle(frames=6):
    e.call(cmd='input', steps=[{'wait': frames}])
    while e.call(cmd='status').get('input_pending'):
        time.sleep(0.02)


def click_at(x, y, frames=8):
    e.call(cmd='input', steps=[{'move': [x, y]}, {'wait': 2}, {'click': 'left'}])
    settle(frames)


def click(n, frames=8, timeout=20):
    t0 = time.time()
    r = rect(n)
    while r is None and time.time() - t0 < timeout:
        time.sleep(0.3)
        r = rect(n)
    if r is None:
        raise RuntimeError(f'no rect {n}')
    click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def shot(name):
    os.makedirs(SHOTS, exist_ok=True)
    p = f'{SHOTS}/{e.tag if hasattr(e, "tag") else "cost"}_{name}.png'
    e.call(cmd='window_shot', path=p)
    return p


def light():
    return e.call(cmd='status').get('light') or {}


def wait_light(timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        l = light()
        if not l.get('busy'):
            break
        time.sleep(0.5)
    settle(10)
    time.sleep(1.0)


MODES = ('Ровный свет', 'Как в игре (быстро)', 'Как в игре (запечённый)')


def mode(k):
    for _ in range(3):
        q = rect('light:mode')
        if q is None:
            # in the flat view, the way a map opens, the bar lives only in the open «Свет» row; in the game
            # light it stays alone; flying over the view closes that row
            click('group:light', frames=10)
            t0 = time.time()
            while rect('light:mode') is None and time.time() - t0 < 5:
                time.sleep(0.2)
            q = rect('light:mode')
        if q is not None:
            w = (q[2] - q[0]) / 3
            click_at(q[0] + w * (k + 0.5), (q[1] + q[3]) / 2)
        t0 = time.time()
        while light().get('mode') != MODES[k] and time.time() - t0 < 5:
            time.sleep(0.2)
        if light().get('mode') == MODES[k]:
            return
    raise RuntimeError(f'the light bar did not switch to «{MODES[k]}»: {light().get("mode")}')


def quality(k):
    click('light:quality')
    click(f'light:q{k}')


def slab_errors():
    try:
        return open(LOG, encoding='utf-8', errors='replace').read().count('Use-after-free')
    except OSError:
        return -1


def measure(label, cam):
    e.call(cmd='camera', **cam)
    settle(10)
    v = ui()['view_rect']
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    e.call(cmd='input', steps=[{'move': [v[0] + 6, v[1] + 6]}, {'wait': 2}])
    time.sleep(1.0)
    e.call(cmd='perf', reset=True)
    time.sleep(STAND_S)
    stand = e.call(cmd='perf', reset=True)
    p_still = shot(f'{label}_still')
    e.call(cmd='input', steps=[{'move': mid}, {'press': 'right'}, {'key_down': 'w'}, {'wait': 2}])
    time.sleep(FLY_S)
    fly = e.call(cmd='perf', reset=True)
    e.call(cmd='input', steps=[{'key_up': 'w'}, {'release': 'right'}, {'wait': 3}])
    l = light()

    def cpu(p):
        return round((p.get('cpu_core_pct') or 0) / 100.0 * (p.get('seconds') or 0) * 1000.0 / max(p.get('frames') or 1, 1), 1)

    def gpu(p):
        return {n.replace('render/', '').replace('/elapsed_gpu', ''): v for n, v in p.get('gpu_ms') or [] if 'gpu' in n and v >= 0.2}
    r = {
        'label': label, 'stand_p50': stand.get('ms_p50'), 'stand_p99': stand.get('ms_p99'), 'fly_p50': fly.get('ms_p50'), 'fly_p99': fly.get('ms_p99'),
        'occluded': (stand.get('window') or {}).get('occluded'), 'shadow_lights': l.get('shadow_lights'), 'shadow_cap': l.get('shadow_cap'),
        'status': l.get('status'), 'error': l.get('error'), 'mode': l.get('mode'), 'quality': l.get('quality'),
        'mem_mb': stand.get('private_mb') or stand.get('working_set_mb'), 'gpu': stand.get('gpu'), 'slab_errors': slab_errors(), 'shot': p_still,
        'stand_cpu': cpu(stand), 'fly_cpu': cpu(fly), 'stand_gpu': gpu(stand), 'fly_gpu': gpu(fly), 'fps_stand': stand.get('fps'), 'fps_fly': fly.get('fps'), 'raw_gpu': fly.get('gpu_ms'), 'worst': stand.get('worst'),
    }
    print(json.dumps(r, ensure_ascii=False), flush=True)
    return r


out = []
try:
    e.wait_loaded() if hasattr(e, 'wait_loaded') else None
    t0 = time.time()
    while not e.call(cmd='status').get('loaded'):
        if time.time() - t0 > 600:
            raise RuntimeError('not loaded')
        time.sleep(0.5)
    settle(30)
    e.call(cmd='ui', help=False)
    if which == 'lesson' and BUILT:
        r = e.call(cmd='compile', op='start', mode='draft')
        t0 = time.time()
        while time.time() - t0 < 600:
            j = e.call(cmd='compile', op='status').get('job') or {}
            if j and not j.get('running', True):
                break
            time.sleep(1)
        check(j.get('exit') == 0, f'draft build for the baked light: exit {j.get("exit")}')
        e.call(cmd='input', steps=[{'key': 'Escape'}, {'wait': 4}])
    if not rect('light:mode'):
        click('group:light', frames=10)
    t0 = time.time()
    while not rect('light:mode') and time.time() - t0 < 30:
        time.sleep(0.3)
    cam_name, cam = next(iter(CAMS.items()))
    for name, m, q in STATES:
        mode(m)
        # the build's light has no shadow setting: its shadows are baked
        if q is not None:
            quality(q)
        wait_light()
        r = measure(f'{name}_q{q}', cam)
        r['state'] = f'{name} q{q}'
        out.append(r)
        if LIMITS_ON:
            lim = LIMITS[name]
            check(r['stand_p50'] is not None and r['stand_p50'] <= lim and r['fly_p50'] is not None and r['fly_p50'] <= lim,
                  f'{which} {name} q{q}: median frame standing {r["stand_p50"]} ms, flying {r["fly_p50"]} ms (limit {lim})')
    if which == 'lesson' and not BUILT:
        # no build yet: the baked view says so and offers the build
        mode(2)
        wait_light()
        e.call(cmd='camera', **cam)
        settle(10)
        st = light().get('status') or ''
        check('нет собранной карты' in st, f'without a build the baked view says so: «{st}»')
        b = rect('light:build')
        check(b is not None, 'without a build the light bar offers «Собрать карту…»')
        shot('no_build_offer')
        if b:
            click('light:build', frames=10)
            t0 = time.time()
            while not rect('build:go') and time.time() - t0 < 10:
                time.sleep(0.3)
            check(rect('build:go') is not None, '«Собрать карту…» opens the build window')
            e.call(cmd='input', steps=[{'key': 'Escape'}, {'wait': 4}])
    mode(0)
    settle(10)
finally:
    try:
        e.stop()
    except Exception:
        pass
    if OUT:
        json.dump(out, open(OUT, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)

print('FAILED' if FAILS else 'all ok', len(FAILS))
sys.exit(1 if FAILS else 0)
