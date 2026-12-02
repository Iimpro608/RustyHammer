"""The game-light view between maps and on maps without their own light, by real input at UI scale 1.0.

usage: world_night_cases.py [--out <json>]

Sandbox scratchpad/sbnightc with the maps of nightmap.py: 'bare' (no lamp, no moon, no fog), 'night', 'clip'
(a plain fog controller and a master one with its fog off and a far clip). One editor, the maps opened in turn:
  - the bare map in «Как в игре (быстро)» is drawn fullbright, as the engine does with a level without world
    lights, and says why; «Добавить туман» there keeps it lit and fogs the far block;
  - N in the game view says where day and night are set;
  - «Добавить туман» after «Туман» was switched off and the fog undone shows the new fog;
  - «Время суток → Ночь» on a map without a moon adds the moon and its disc, saved with Ctrl+S;
  - the next map opens with its own view: «Светлее» off, the fog on, the flat view (its night for a map with
    weather, even light without), and the bar offers «Добавить туман» on a fogless map opened after a fogged one (both unedited);
  - the master controller wins: its fog off, its far clip on and switched off by «Край мира»."""
import json, math, os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ['WF_CONTINUOUS'] = '1'
import nmlib as lib
import nightmap
from PIL import Image

args = sys.argv[1:]
OUT = args[args.index('--out') + 1] if '--out' in args else None
PERF = {'fps_limit': 0, 'vsync': False, 'background_fps': 0}
FAST = 'Как в игре (быстро)'
FLAT = 'Ровный свет'


class _Shown:
    def __getattr__(self, k):
        return getattr(subprocess, k)

    @staticmethod
    def Popen(a, *x, **kw):
        return subprocess.Popen([v for v in a if v != '--hidden'], *x, **kw)


lib.subprocess = _Shown()
lib.W = lib.SB + '/sbnightc'
lib.SHOTS, lib.MAPS, lib.EXE = lib.W + '/shots', lib.W + '/maps', lib.W + '/bin/wfnightc.exe'
lib.PORTS = range(27935, 27945)
shutil.rmtree(lib.W + '/maps', ignore_errors=True)
shutil.rmtree(lib.W + '/out', ignore_errors=True)
shutil.rmtree(lib.W + '/shots', ignore_errors=True)
os.makedirs(lib.W + '/lad/RustyHammer', exist_ok=True)
open(lib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
lib.install_copy(os.environ.get('WF_EXE', lib.SB + '/worldtarget/release/rusty-hammer.exe'))
MAPS = {k: f'{lib.MAPS}/night/{k}.vmf' for k in ('bare', 'bare2', 'night', 'clip')}
for k, p in MAPS.items():
    nightmap.write(p, 'bare' if k.startswith('bare') else k)
json.dump({'ui_scale': 1.0, 'tour_done': True, 'simple': False, **PERF}, open(lib.W + '/settings.json', 'w', encoding='utf-8'))
TAG = 'nightc'
e = lib.Ed(TAG, {'WF_SOUND_VOLUME': '0'}, args=(MAPS['bare'],), scale=1.0)
check = lib.check
out = {}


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
    r = e.wait_rect(n, timeout)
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
    bar_open()
    q = rect('light:mode')
    w = (q[2] - q[0]) / 3
    click_at(q[0] + w * (k + 0.5), (q[1] + q[3]) / 2)
    wait_light()


def shot(name):
    p = f'{lib.SHOTS}/{TAG}_{name}.png'
    e.call(cmd='window_shot', path=p)
    return p


def patch(path, half=3):
    im = Image.open(path).convert('RGB')
    cx, cy = im.size[0] // 2 - 9, im.size[1] // 2
    px = [im.getpixel((x, y)) for x in range(cx - half, cx + half + 1) for y in range(cy - half, cy + half + 1)]
    return [round(sum(p[i] for p in px) / len(px), 1) for i in range(3)]


def look(name, eye, p):
    e.call(cmd='camera', pos=list(eye), ang=nightmap.aim(eye, p))
    settle(8)
    time.sleep(0.4)
    # the game light adapts its exposure about a stop a second, and only while frames are drawn: draw until
    # it holds still, so pictures are compared at the same exposure
    t0, last = time.time(), None
    while time.time() - t0 < 15:
        settle(30)
        x = light().get('exposure')
        if last is not None and x is not None and abs(x - last) < 0.002:
            break
        last = x
    settle(4)
    return patch(shot(name))


def lum(c):
    return round(0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2], 1)


def close(a, b, tol):
    return all(abs(x - y) <= tol for x, y in zip(a, b))


def ctrl(k):
    e.call(cmd='input', steps=[{'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}])
    settle(8)


def wall(name):
    return look(name, nightmap.EYE_WALL, nightmap.POINTS['wall_dark'])


def block(name, k):
    """A fog block by its index in FOG_BLOCKS, seen from the fog eye."""
    return look(name, nightmap.EYE_FOG, nightmap.fog_points()[k][1])


def sky_by_far(name):
    d, b = nightmap.FOG_BLOCKS[-1]
    a = math.radians(b + 8)
    return look(name, nightmap.EYE_FOG, (nightmap.EYE_FOG[0] + d * math.cos(a), nightmap.EYE_FOG[1] + d * math.sin(a), 128.0))


def open_map(k):
    e.call(cmd='open', path=MAPS[k], force=True)
    t0 = time.time()
    time.sleep(1.0)
    while not e.call(cmd='status').get('loaded'):
        if time.time() - t0 > 300:
            raise RuntimeError('not loaded')
        time.sleep(0.5)
    settle(30)
    wait_light()


def parts():
    return {p['code']: p for p in e.call(cmd='world', op='info').get('parts', [])}


def bar_open():
    """The «Свет» row with the light bar, once the bar stands still: it is placed after its first frame."""
    if not rect('light:mode'):
        click('group:light', frames=10)
    e.wait_rect('light:mode')


try:
    t0 = time.time()
    while not e.call(cmd='status').get('loaded'):
        if time.time() - t0 > 300:
            raise RuntimeError('not loaded')
        time.sleep(0.5)
    settle(30)
    e.call(cmd='ui', help=False)
    wait_light()

    # 1. no lamp, no moon: the game draws the level fullbright, the view does not go black
    check(light().get('mode') == FLAT, f'the bare map opens in the flat view: {light().get("mode")}')
    bar_open()
    flat = wall('bare_flat_wall')
    mode(1)
    fast = wall('bare_fast_wall')
    st = light().get('status') or ''
    out['bare'] = {'flat': flat, 'fast': fast, 'status': st}
    check(lum(fast) > 30 and lum(fast) > 0.6 * lum(flat), f'bare map in «Как в игре»: the wall is lit as the game draws an unlit level, {fast} (flat view {flat})')
    check('нет ни ламп' in st, f'the bar says why it is evenly lit: «{st}»')
    clear = block('bare_fast_1800', 1)

    # 2. N in the game view: a note where day and night are set, not silence
    v = e.call(cmd='ui')['view_rect']
    e.call(cmd='input', steps=[{'move': [(v[0] + v[2]) / 2, v[3] - 40]}, {'wait': 2}])
    e.call(cmd='input', steps=[{'key': 'n'}, {'wait': 4}])
    settle(4)
    toast = (e.call(cmd='ui') or {}).get('toast') or ''
    shot('n_key')
    check('Время суток' in toast and light().get('mode') == FAST, f'N in the game view says where the time of day is: «{toast}»')

    # 3. «Добавить туман» on the bare map: still lit, the far block in the fog
    click('light:add_fog')
    click('light:add_fog:moon_night', frames=10)
    wait_light()
    fogged = block('bare_fog_1800', 1)
    near = wall('bare_fog_wall')
    shot('bare_fog_view')
    out['add_fog'] = {'clear': clear, 'fogged': fogged, 'wall': near}
    check(lum(near) > 30 and not close(fogged, clear, 6), f'fog added to the bare map: wall still lit {near}, block at 1800 {fogged} against {clear} without fog')
    check(rect('daylight:hint_ok') is None, f'no «Карта открыта тёмной» note on a map the game draws fullbright: {rect("daylight:hint_ok")}')

    # 4. «Туман» off, the fog undone, «Добавить туман» again: the new fog is seen
    click('light:fog')
    wait_light()
    off = block('fog_off_1800', 1)
    check(close(off, clear, 6), f'«Туман» off: block at 1800 {off} as without fog {clear}')
    ctrl('z')
    wait_light()
    check(rect('light:add_fog') is not None, f'fog undone: the bar offers «Добавить туман» again ({rect("light:add_fog")})')
    click('light:add_fog')
    click('light:add_fog:moon_night', frames=10)
    wait_light()
    again = block('fog_again_1800', 1)
    out['fog_again'] = {'off': off, 'again': again}
    check(close(again, fogged, 4) and rect('light:fog') is not None, f'«Добавить туман» after «Туман» off shows the fog: {again}, first time {fogged}')

    # 5. «Время суток → Ночь» on a map without a moon: moon and its disc, in the file after Ctrl+S
    click('light:time')
    click('light:time:dead_night', frames=10)
    wait_light()
    p = parts()
    check(p.get('moon', {}).get('present') and p.get('disc', {}).get('present'), f'«Ночь» adds the moon and its disc: moon {p.get("moon", {}).get("present")}, disc {p.get("disc", {}).get("present")}')
    ctrl('s')
    t0 = time.time()
    txt = ''
    while time.time() - t0 < 20 and 'env_sun' not in txt:
        txt = open(MAPS['bare'], encoding='utf-8', errors='replace').read()
        time.sleep(0.5)
    check('"light_environment"' in txt and '"env_sun"' in txt, 'the moon and the disc are in the saved file')
    st = light().get('status') or ''
    check('нет ни ламп' not in st, f'with a moon the map is no longer drawn fullbright: «{st}»')
    shot('bare_night')

    # 6. switches of one map do not follow into the next: «Светлее» on and «Туман» off here
    click('light:brighter')
    click('light:fog')
    wait_light()
    pre = light()
    check(pre.get('brighter') and pre.get('farz') is None, f'before the next map: «Светлее» {pre.get("brighter")}, far clip {pre.get("farz")}')
    open_map('night')
    bar_open()
    lt = light()
    out['night_after'] = {k: lt.get(k) for k in ('mode', 'brighter', 'farz', 'lift')}
    night = (e.call(cmd='status').get('env') or {}).get('night')
    check(lt.get('mode') == FLAT and night, f'the night map opens in the flat view\'s night, not the last map\'s game view: {lt.get("mode")}, night {night}')
    check(not lt.get('brighter') and lt.get('lift') == 1.0, f'«Светлее» does not follow into the next map: {lt.get("brighter")}, lift {lt.get("lift")}')
    # the fog switch lives in the game light
    mode(1)
    wait_light()
    lt = light()
    check(lt.get('farz') == nightmap.FOG['farz'] and rect('light:fog') is not None, f'the night map\'s fog and far edge are on: farz {lt.get("farz")}')
    shot('night_after')
    # an unedited fogless map after an unedited fogged one: both at revision 0
    open_map('bare2')
    lt = light()
    check(lt.get('mode') == FLAT, f'a map without weather opens in the flat view, not the last map\'s game view: {lt.get("mode")}')
    mode(1)
    check(rect('light:add_fog') is not None and rect('light:fog') is None, f'the fogless map offers «Добавить туман»: add {rect("light:add_fog")}, fog switch {rect("light:fog")}')
    shot('bare2_fast')

    # 7. the master controller: fog off, far clip on; «Край мира» switches the clip off
    open_map('clip')
    bar_open()
    opened = light().get('mode')
    check(opened == FLAT, f'the clip map opens in the flat view: {opened}')
    # the far clip is the game's: seen in the game light
    mode(1)
    lt = light()
    near = block('clip_500', 0)
    mid = block('clip_1800', 1)
    far = block('clip_5200', 4)
    sky = sky_by_far('clip_sky')
    out['clip'] = {'light': {k: lt.get(k) for k in ('mode', 'farz')}, 'near': near, 'mid': mid, 'far': far, 'sky': sky}
    check(lt.get('mode') == FAST and lt.get('farz') == nightmap.FOG['farz'], f'clip map: game view with the master\'s far clip {lt.get("farz")}')
    check(mid[0] - mid[1] < 25, f'the plain controller\'s red fog is not drawn: block at 1800 {mid}')
    check(close(far, sky, 10), f'the block past the far clip is not drawn: {far}, sky beside {sky}')
    check(rect('light:fog') is not None and rect('light:add_fog') is not None, f'the bar has «Край мира» and «Добавить туман»: {rect("light:fog")}, {rect("light:add_fog")}')
    shot('clip_bar')
    click('light:fog')
    wait_light()
    far2 = block('clip_5200_off', 4)
    out['clip']['far_off'] = far2
    check(light().get('farz') is None and not close(far2, sky, 10), f'«Край мира» off: the far block is drawn {far2}, sky {sky}')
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
    print(json.dumps(out, ensure_ascii=False))

lib.finish()
