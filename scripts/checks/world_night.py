"""The game-light views on a dark night map with fog, by real input at UI scale 1.0.

usage: world_night.py [--built] [--out <json>] [--probe] [--states a,b,...]
  --built  make a draft build first through the control port's compile, so «запечённый» has the map's own light
  --probe  only measure and report, assert nothing

Sandbox scratchpad/sbnight with the map of nightmap.py. In every light view the camera is aimed at fixed points
and the middle of the view is read off the window's own frame: a wall beside a lamp and one far from it, the
same for two oil drums, and blocks at known distances in the fog. Frame time standing at the wall view."""
import json, math, os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ['WF_CONTINUOUS'] = '1'
import nmlib as lib
import nightmap
from PIL import Image

args = sys.argv[1:]
BUILT = '--built' in args
PROBE = '--probe' in args
OUT = args[args.index('--out') + 1] if '--out' in args else None
ONLY = args[args.index('--states') + 1].split(',') if '--states' in args else None
PERF = {'fps_limit': 0, 'vsync': False, 'background_fps': 0}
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


lib.subprocess = _Shown()
lib.W = lib.SB + '/sbnight'
lib.SHOTS, lib.MAPS, lib.EXE = lib.W + '/shots', lib.W + '/maps', lib.W + '/bin/wfnight.exe'
lib.PORTS = range(27925, 27935)
shutil.rmtree(lib.W + '/maps', ignore_errors=True)
shutil.rmtree(lib.W + '/out', ignore_errors=True)
os.makedirs(lib.W + '/lad/RustyHammer', exist_ok=True)
open(lib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
lib.install_copy(os.environ.get('WF_EXE', lib.SB + '/worldtarget/release/rusty-hammer.exe'))
MAP = lib.MAPS + '/night/night_test.vmf'
nightmap.write(MAP)
sp = lib.W + '/settings.json'
st = {'ui_scale': 1.0, 'tour_done': True, 'simple': False, **PERF}
json.dump(st, open(sp, 'w', encoding='utf-8'))
TAG = 'night'
e = lib.Ed(TAG, {'WF_SOUND_VOLUME': '0'}, args=(MAP,), scale=1.0)
SHOTS = lib.SHOTS
os.makedirs(SHOTS, exist_ok=True)


def rect(n):
    return (e.call(cmd='ui') or {}).get('rects', {}).get(n)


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


def light():
    return e.call(cmd='status').get('light') or {}


def wait_light(timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout and light().get('busy'):
        time.sleep(0.5)
    settle(10)
    time.sleep(1.0)


def mode(k):
    q = rect('light:mode')
    if q is None:
        # in the flat view the bar lives only in the open «Свет» row
        click('group:light', frames=10)
        q = rect('light:mode')
    w = (q[2] - q[0]) / 3
    click_at(q[0] + w * (k + 0.5), (q[1] + q[3]) / 2)


def quality(k):
    click('light:quality')
    click(f'light:q{k}')


def shot(name):
    p = f'{SHOTS}/{TAG}_{name}.png'
    e.call(cmd='window_shot', path=p)
    return p


def patch(path, half=3):
    """Mean sRGB of a small square just left of where the camera looks (the middle of the window: the view runs
    under the panels); a thin line of the view's own marks runs down the very middle."""
    im = Image.open(path).convert('RGB')
    cx, cy = im.size[0] // 2 - 9, im.size[1] // 2
    px = [im.getpixel((x, y)) for x in range(cx - half, cx + half + 1) for y in range(cy - half, cy + half + 1)]
    return [round(sum(p[i] for p in px) / len(px), 1) for i in range(3)]


COVERED = []


def look(name, eye, p):
    e.call(cmd='camera', pos=list(eye), ang=nightmap.aim(eye, p))
    settle(8)
    time.sleep(0.4)
    # the window is shown, so input from outside the port can reach it; a window over the middle would be
    # measured as the light
    u = e.call(cmd='ui') or {}
    if u.get('settings_open') or u.get('popup_open'):
        if not COVERED:
            check(False, f'{name}: the view is covered by a window this check did not open (settings {u.get("settings_open")}, popup {u.get("popup_open")}, pointer {u.get("pointer")}); closed, measuring on')
        COVERED.append(name)
        e.call(cmd='ui', settings=False)
        e.call(cmd='input', steps=[{'key': 'Escape'}, {'wait': 4}])
        settle(8)
    path = shot(name)
    # a minimised window shoots as 1×1: wait a little for it to come back rather than read past the edge
    t0 = time.time()
    while Image.open(path).size[0] < 64 and time.time() - t0 < 20:
        time.sleep(2.0)
        path = shot(name)
    if Image.open(path).size[0] < 64:
        check(False, f'{name}: the window was minimised from outside and stayed so (shot {Image.open(path).size})')
        return [0.0, 0.0, 0.0], path
    return patch(path), path


def frame_time(eye, ang):
    e.call(cmd='camera', pos=list(eye), ang=ang)
    settle(10)
    v = e.call(cmd='ui')['view_rect']
    e.call(cmd='input', steps=[{'move': [v[0] + 6, v[1] + 6]}, {'wait': 2}])
    time.sleep(1.0)
    e.call(cmd='perf', reset=True)
    time.sleep(3.0)
    stand = e.call(cmd='perf', reset=True)
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    e.call(cmd='input', steps=[{'move': mid}, {'press': 'right'}, {'key_down': 'a'}, {'wait': 2}])
    time.sleep(3.0)
    fly = e.call(cmd='perf', reset=True)
    e.call(cmd='input', steps=[{'key_up': 'a'}, {'release': 'right'}, {'wait': 3}])
    return stand.get('ms_p50'), fly.get('ms_p50'), stand.get('ms_p99')


def lum(c):
    return round(0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2], 1)


def lin(c):
    c = c / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def srgb(x):
    x = max(0.0, min(1.0, x))
    return 255.0 * (x * 12.92 if x <= 0.0031308 else 1.055 * x ** (1 / 2.4) - 0.055)


def fogged(near, f):
    """The near block's colour through the game's fog of factor f, mixed in linear light."""
    return [round(srgb(lin(near[i]) * (1 - f) + lin(nightmap.FOG['color'][i]) * f), 1) for i in range(3)]


def close(a, b, tol, rel=0.15):
    return all(abs(x - y) <= max(tol, rel * max(x, y)) for x, y in zip(a, b))


def corner(k):
    """The «Править при свете / Как в игре» switch in the corner of the view: 0 even light, 1 the game's."""
    r = rect('daylight:switch')
    if r:
        click_at(r[0] + (r[2] - r[0]) * (0.25 if k == 0 else 0.75), (r[1] + r[3]) / 2)
    return r is not None


def ctrl(k):
    e.call(cmd='input', steps=[{'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}])
    settle(8)


def fog_now():
    """The fog block at 1800 in the fast view, aimed at from the fog eye."""
    wait_light()
    d, p = nightmap.fog_points()[1]
    c, _ = look('edit_fog1800', nightmap.EYE_FOG, p)
    return c


def map_text():
    return open(MAP, encoding='utf-8', errors='replace').read()


def edit_steps():
    """The fog controller picked in the view, «Время суток», «Добавить туман», each one Ctrl+Z, Ctrl+S."""
    r = {}
    mode(1)
    wait_light()
    before = fog_now()
    # the fog controller's icon right in the middle of the view, picked with a click there
    fc = (64.0, -400.0, 400.0)
    eye = (fc[0], fc[1] - 300.0, fc[2])
    e.call(cmd='camera', pos=list(eye), ang=nightmap.aim(eye, fc))
    settle(10)
    im = Image.open(shot('edit_pick'))
    click_at(im.size[0] / 2, im.size[1] / 2, frames=10)
    st = e.call(cmd='status')
    check(st.get('selection_count') == 1 and rect('card:to_world') is not None, f'the fog controller picked by a click shows «Настроить туман»: selection {st.get("selection_count")}, button {rect("card:to_world")}')
    shot('edit_card')
    if rect('card:to_world'):
        click('card:to_world', frames=10)
        tab = (e.call(cmd='ui') or {}).get('tab')
        check(tab == 'world', f'«Настроить туман» opens the «Мир» tab with the fog sliders: tab {tab}')
        shot('edit_world_tab')
    e.call(cmd='input', steps=[{'key': 'Escape'}, {'wait': 4}])
    settle(6)
    # «Время суток» → «Ночь»: moon, ambient, fog and far edge in one step, seen at once
    click('light:time', frames=8)
    shot('edit_time_menu')
    click('light:time:dead_night', frames=10)
    night = fog_now()
    shot('edit_night')
    txt = None
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 20:
        txt = map_text()
        if '"fogcolor" "14 16 22"' in txt:
            break
        time.sleep(0.5)
    check('"fogcolor" "14 16 22"' in txt and '"_light" "90 100 130 70"' in txt and '"fogend" "3200"' in txt,
          '«Ночь» saved with Ctrl+S: fog 14 16 22 to 3200 and the moon 90 100 130 @70 in the file')
    # the new fog in the view: start 300, end 3200, max 0.97, colour 14 16 22
    f = max(0.0, min(0.97, (1800 - 300) / (3200 - 300)))
    near, _ = look('edit_near', nightmap.EYE_FOG, nightmap.fog_points()[0][1])
    want = [round(srgb(lin(near[i]) * (1 - f) + lin((14, 16, 22)[i]) * f), 1) for i in range(3)]
    check(close(night, want, 4, 0), f'«Ночь» is in the view at once: block at 1800 {night}, the new fog gives {want} (was {before})')
    ctrl('z')
    back = fog_now()
    check(close(back, before, 2, 0), f'one Ctrl+Z takes «Ночь» back: {back}, before {before}')
    r['night'] = {'before': before, 'night': night, 'want': want, 'undone': back}
    # without a fog: the bar offers «Добавить туман»
    fid = next((i for i, x in enumerate(map_text().split('entity')) if 'env_fog_controller' in x), None)
    e.call(cmd='camera', pos=list(eye), ang=nightmap.aim(eye, fc))
    settle(10)
    click_at(im.size[0] / 2, im.size[1] / 2, frames=10)
    e.call(cmd='input', steps=[{'key': 'Delete'}, {'wait': 6}])
    settle(10)
    wait_light()
    check(rect('light:add_fog') is not None and rect('light:fog') is None, f'no fog on the map: the bar offers «Добавить туман» ({rect("light:add_fog")})')
    shot('edit_no_fog')
    clear = fog_now()
    if rect('light:add_fog'):
        click('light:add_fog', frames=8)
        shot('edit_add_fog_menu')
        click('light:add_fog:moon_night', frames=10)
        added = fog_now()
        check(rect('light:fog') is not None and not close(added, clear, 3, 0), f'«Ночной туман» added and seen: block at 1800 {added}, without fog {clear}')
        r['add_fog'] = {'clear': clear, 'added': added}
        ctrl('z')
    ctrl('z')
    check(close(fog_now(), before, 2, 0), f'Ctrl+Z twice: the map\'s own fog is back ({fid is not None})')
    return r


# name, how to get there
STATES = [
    ('flat_even', ['corner:0', 'mode:0']),
    ('corner_game', ['mode:0', 'corner:1']),
    ('fast_q0', ['mode:1', 'quality:0']),
    ('fast_q1', ['mode:1', 'quality:1']),
    ('fast_q3', ['mode:1', 'quality:3']),
    ('fast_brighter', ['mode:1', 'quality:1', 'click:light:brighter']),
    ('fast_nofog', ['mode:1', 'click:light:brighter', 'click:light:fog']),
    ('baked', ['mode:2']),
]

out = {'fog': nightmap.FOG, 'states': {}}
try:
    t0 = time.time()
    while not e.call(cmd='status').get('loaded'):
        if time.time() - t0 > 300:
            raise RuntimeError('not loaded')
        time.sleep(0.5)
    settle(30)
    e.call(cmd='ui', help=False)
    # the map opens in the flat view's night preview, cheap to draw; the game light is offered once in the corner
    wait_light()
    out['opened'] = light().get('mode')
    out['opened_night'] = (e.call(cmd='status').get('env') or {}).get('night')
    out['offer'] = rect('daylight:offer_yes') is not None
    if out['offer']:
        click('daylight:offer_yes')
        wait_light()
        out['offer_to'] = light().get('mode')
        out['offer_after'] = rect('daylight:offer_yes') is not None
    if BUILT:
        e.call(cmd='compile', op='start', mode='draft')
        t0 = time.time()
        j = {}
        while time.time() - t0 < 900:
            j = e.call(cmd='compile', op='status').get('job') or {}
            if j and not j.get('running', True):
                break
            time.sleep(1)
        check(j.get('exit') == 0, f'draft build: exit {j.get("exit")}')
        e.call(cmd='input', steps=[{'key': 'Escape'}, {'wait': 4}])
    if not rect('light:mode'):
        click('group:light', frames=10)
    t0 = time.time()
    while not rect('light:mode') and time.time() - t0 < 30:
        time.sleep(0.3)
    for name, steps in STATES:
        if ONLY and name not in ONLY:
            continue
        done = True
        for s in steps:
            k, _, v = s.partition(':')
            if k == 'mode':
                mode(int(v))
            elif k == 'quality':
                quality(int(v))
            elif k == 'corner':
                done = corner(int(v)) and done
            elif k == 'click':
                if rect(v) is None:
                    done = False
                    continue
                click(v)
        if not done:
            print(f'-- {name}: a control is missing on this build, skipped')
            continue
        wait_light()
        lt = light()
        s = {'light': {k: lt.get(k) for k in ('mode', 'quality', 'exposure', 'brighter', 'lift', 'farz', 'status')}}
        if name == 'fast_brighter':
            # the work light lifts over a few seconds at most
            time.sleep(3.0)
            s['light']['lift'] = light().get('lift')
            s['tag'] = rect('light:brighter_tag')
        for k, p in nightmap.POINTS.items():
            s[k], _ = look(f'{name}_{k}', nightmap.EYE_WALL, p)
        s['fog'] = []
        for d, p in nightmap.fog_points():
            c, _ = look(f'{name}_fog{int(d)}', nightmap.EYE_FOG, p)
            s['fog'].append({'d': d, 'rgb': c})
        # beside the far block, where nothing stands: what shows where the map is not drawn
        d, b = nightmap.FOG_BLOCKS[-1]
        a = math.radians(b + 8)
        s['sky_over_far'], _ = look(f'{name}_sky', nightmap.EYE_FOG, (nightmap.EYE_FOG[0] + d * math.cos(a), nightmap.EYE_FOG[1] + d * math.sin(a), 128.0))
        e.call(cmd='camera', pos=list(nightmap.EYE_WALL), ang=[5, 90])
        settle(8)
        time.sleep(0.4)
        s['shot_wall'] = shot(f'{name}_view_wall')
        e.call(cmd='camera', pos=list(nightmap.EYE_FOG), ang=[2, 270])
        settle(8)
        time.sleep(0.4)
        s['shot_fog'] = shot(f'{name}_view_fog')
        s['frame_ms'] = frame_time(nightmap.EYE_WALL, [5, 90])
        out['states'][name] = s
        if name == 'fast_nofog':
            click('light:fog')
        print(name, json.dumps({k: v for k, v in s.items() if not k.startswith('shot')}, ensure_ascii=False), flush=True)
    if not PROBE and not ONLY:
        out['edit'] = edit_steps()
    print('lum: ' + ' | '.join(f'{n}: lit {lum(s["wall_lit"])} dark {lum(s["wall_dark"])} drum {lum(s["drum_lit"])}/{lum(s["drum_dark"])}' for n, s in out['states'].items()))
    if not PROBE:
        S = out['states']
        check(out.get('opened') == 'Ровный свет' and out.get('opened_night'), f'the night map opens in the flat view\'s night: {out.get("opened")} night {out.get("opened_night")}')
        check(out.get('offer') and out.get('offer_to') == 'Как в игре (быстро)' and not out.get('offer_after'),
              f'the corner offers the game light once, «Показать» turns it on: {out.get("offer")} -> {out.get("offer_to")}, offer after {out.get("offer_after")}')
        g = S.get('corner_game', {})
        check(g.get('light', {}).get('mode') == 'Как в игре (быстро)', f'«Как в игре» in the corner is the fast game light: {g.get("light", {}).get("mode")}')
        for n in ('corner_game', 'fast_q0', 'fast_q1', 'fast_q3', 'baked'):
            if n not in S:
                continue
            s = S[n]
            check(lum(s['wall_lit']) > 4 * lum(s['wall_dark']), f'{n}: the wall by the lamp is lit, the far one dark: {lum(s["wall_lit"])} against {lum(s["wall_dark"])}')
            check(lum(s['drum_lit']) > 2.0 * lum(s['drum_dark']), f'{n}: the drum by the lamp is lit, the far one dark: {lum(s["drum_lit"])} against {lum(s["drum_dark"])}')
            near = s['fog'][0]['rgb']
            for fb in s['fog'][1:-1]:
                f = nightmap.fog_factor(fb['d'])
                want = fogged(near, f)
                check(close(fb['rgb'], want, 3, 0), f'{n}: block at {fb["d"]:.0f} in the fog {fb["rgb"]}, the formula gives {want} (factor {f:.2f})')
            far = s['fog'][-1]
            want = fogged(near, nightmap.fog_factor(far['d']))
            check(close(far['rgb'], s['sky_over_far'], 10, 0) and not close(want, far['rgb'], 15, 0),
                  f'{n}: block at {far["d"]:.0f}, past the far edge {nightmap.FOG["farz"]:.0f}, is not drawn: {far["rgb"]}, sky beside it {s["sky_over_far"]}, a fogged block would be {want}')
        if 'baked' in S:
            b = S['baked']
            for n in ('fast_q0', 'fast_q3'):
                if n not in S:
                    continue
                s = S[n]
                for k in ('wall_lit', 'wall_dark', 'drum_lit', 'drum_dark'):
                    check(close(s[k], b[k], 8), f'{n} against the build: {k} {s[k]} / {b[k]}')
                check(close(s['fog'][0]['rgb'], b['fog'][0]['rgb'], 8), f'{n} against the build: block under the moon {s["fog"][0]["rgb"]} / {b["fog"][0]["rgb"]}')
        if 'fast_brighter' in S and 'fast_q1' in S:
            s, base = S['fast_brighter'], S['fast_q1']
            check((s['light'].get('lift') or 0) > 1.5 and lum(s['fog'][0]['rgb']) > 1.5 * lum(base['fog'][0]['rgb']) + 2,
                  f'«Светлее»: lifted {s["light"].get("lift")}, near block under the moon {lum(s["fog"][0]["rgb"])} against {lum(base["fog"][0]["rgb"])} in the game exposure')
            check(s.get('tag') is not None and 'СВЕТЛЕЕ' in (s['light'].get('status') or ''), f'«Светлее» is marked as not the game: tag {s.get("tag")}, status «{s["light"].get("status")}»')
            check('яркость как в игре' in (base['light'].get('status') or ''), f'without it the bar says the exposure is the game\'s: «{base["light"].get("status")}»')
        if 'fast_nofog' in S and 'fast_q1' in S:
            s = S['fast_nofog']
            near = s['fog'][0]['rgb']
            check(close(s['fog'][3]['rgb'], near, 6), f'fog off: the block at {s["fog"][3]["d"]:.0f} looks like the near one: {s["fog"][3]["rgb"]} / {near}')
            check(close(s['fog'][-1]['rgb'], near, 8) and not close(s['fog'][-1]['rgb'], s['sky_over_far'], 6, 0),
                  f'fog off: the block past the far edge is drawn, so the aim hits it: {s["fog"][-1]["rgb"]} / near {near}, sky beside {s["sky_over_far"]}')
            check(s['light'].get('lift') == 1.0, f'«Светлее» off again: lift {s["light"].get("lift")}')
finally:
    try:
        e.call(cmd='quit')
    except Exception:
        pass
    try:
        e.proc.wait(20)
    except Exception:
        e.proc.kill()
    if OUT:
        json.dump(out, open(OUT, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)

print('FAILED' if FAILS else 'all ok', len(FAILS))
sys.exit(1 if FAILS else 0)
