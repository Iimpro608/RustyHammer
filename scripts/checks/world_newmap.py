"""«Мир» on a map made by «Новая карта», driven by real input in its own sandbox (scratchpad/sbworldnm).

Weather in two clicks from the open map (the tab, then a tile); every tile has its sky picture and gives a
stock sky, moon disc and fog that are drawn at once; Esc leaves the tab. «Звуки места» offers the game's
own soundscapes by plain names, each of them plays, and a new zone gets one of them. The map saves and
opens again with the last weather and the zone. usage: world_newmap.py [scale]"""
import os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib
from nmlib import Ed, check, finish
import worldlib

# the «Мир» tab scrolls: widgets are brought into view before a click
Ed.reveal = worldlib.Ed.reveal
Ed.click = worldlib.Ed.click
Ed.center = worldlib.Ed.center

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'wn{int(scale * 10)}'
nmlib.W = nmlib.SB + '/sbworldnm'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfworldnm.exe'
nmlib.PORTS = range(27930, 27940)
shutil.rmtree(nmlib.W, ignore_errors=True)
nmlib.install_copy(os.environ.get('WF_EXE', nmlib.SB + '/worldtarget/release/rusty-hammer.exe'))
# the first-run tour would take the first Esc
open(nmlib.W + '/settings.json', 'w').write('{"tour_done": true}')
os.makedirs(nmlib.W + '/lad/RustyHammer', exist_ok=True)
open(nmlib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
QUIET = {'WF_SOUND_VOLUME': '0'}

TILES = {'day': 'sky_day01_01', 'dusk': 'sky_day02_09', 'moon_night': 'sky_borealis01', 'misty_morning': 'sky_day01_05', 'storm': 'sky_day02_05'}


def world(ed, **kw):
    return ed.call(cmd='world', **kw)


def keyvals(text, cls):
    for m in re.finditer(r'entity\s*\{(.*?)\n\}', text, re.S):
        body = m.group(1)
        if f'"classname" "{cls}"' in body:
            return dict(re.findall(r'^\s*"([^"]+)" "([^"]*)"', body, re.M))
    return None


def sky_of(text):
    m = re.search(r'"skyname" "([^"]*)"', text)
    return m and m.group(1)


ed = Ed(tag, QUIET, scale=scale)
path = None
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    path = ed.app().get('map')
    # the spawn stands in the middle of the ground
    sx, sy, sz = (float(v) for v in keyvals(open(path, encoding='utf-8').read(), 'info_player_start')['origin'].split())
    check(ed.app().get('mode') == 'plain', 'a plain map made by «Новая карта»')
    time.sleep(1)

    # the weather in two clicks: the tab, then a tile
    ed.click('tab:world', frames=10)
    for _ in range(80):
        info = world(ed, op='info')
        if all(t['picture'] for t in info['tiles']):
            break
        ed.settle(4)
    tiles = info['tiles']
    check([t['code'] for t in tiles] == list(TILES), f'tiles day, dusk, night, fog, storm: {[t["title"] for t in tiles]}')
    check(all(t['picture'] for t in tiles), f'every tile has its sky picture: {[(t["code"], t["picture"]) for t in tiles]}')
    check(ed.rect('world:preset:from_file') is not None, '«Как в файле» beside them')
    ed.shot('tiles')
    ed.click('world:preset:storm', frames=12)
    fogkeys = lambda i: next((p.get('keys') or {} for p in i['parts'] if p['class'] == 'env_fog_controller'), {})
    info = world(ed, op='info')
    check(info['sky'] == TILES['storm'] and fogkeys(info).get('fogcolor') == '58 64 72', f'second click: storm sky and fog: {info["sky"]}, {fogkeys(info).get("fogcolor")}')

    for code, sky in TILES.items():
        ed.click(f'world:preset:{code}', frames=12)
        ed.settle(10)
        info = world(ed, op='info')
        sh = info['shown']
        d = sh.get('disc') or {}
        check(info['sky'] == sky, f'{code}: stock sky {sky}: {info["sky"]}')
        check(d.get('core', {}).get('texture') and d.get('glow', {}).get('texture'), f'{code}: the moon disc and its glow are drawn: {d.get("core", {}).get("material")}')
        h, b = info['moon']['height'], info['moon']['bearing']
        ed.call(cmd='camera', pos=[sx, sy, sz + 200], ang=[-min(h, 60), b])
        ed.settle(10)
        ed.shot(f'sky_{code}')
        ed.call(cmd='camera', pos=[sx, sy, sz + 120], ang=[-3, b + 70])
        ed.settle(10)
        ed.shot(f'ground_{code}')

    # Esc leaves the tab
    ed.key('Escape', frames=8)
    u = ed.ui()
    check(u['tab'] != 'world' and not world(ed, op='info')['open'], f'Esc closes «Мир»: tab {u["tab"]}, tool {u["tool"]}, popup {u["popup_open"]}, over_ui {u["over_ui"]}')
    ed.click('tab:world', frames=10)

    # «Звуки места»: the game's own soundscapes by plain names
    ed.click('world:zones', frames=8)
    st = world(ed, op='zones')
    kinds = st.get('kinds') or []
    check(len(kinds) >= 8, f'plain-named stock soundscapes offered: {[k["title"] for k in kinds]}')
    check(all(not k['name'].lower().startswith('widowsfield') for k in kinds), 'none of them is the generator map\'s own')
    silent = []
    for k in kinds:
        world(ed, op='listen', scape=k['name'])
        time.sleep(1.2)
        ls = ed.call(cmd='status')['listen']
        if ls.get('error') or not (ls.get('players') or ls.get('random_parts')):
            silent.append((k['name'], ls.get('error'), ls.get('players'), ls.get('random_parts')))
    world(ed, op='listen')
    check(not silent, f'each plays: silent {silent}')
    rs = ed.rects()
    side, strip = rs['world:window'], rs['strip']
    ed.call(cmd='camera', pos=[sx, sy, sz + 900], ang=[89, 90])
    ed.settle(10)
    ed.click('world:zone_add', frames=8)
    x, y = (strip[2] + side[0]) / 2, (strip[1] + strip[3]) / 2 + 40
    ed.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=10)
    st = world(ed, op='zones')
    new = next((z for z in st['zones'] if z['id'] == st['selected']), None)
    check(new is not None and new['name'] == kinds[0]['name'], f'a new zone gets the first plain kind: {new and new["name"]}')
    ed.shot('zone')

    ed.click('world:preset:storm', frames=12)
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
    for _ in range(60):
        if not ed.call(cmd='status').get('unsaved'):
            break
        time.sleep(0.5)
finally:
    ed.stop()

text = open(path, encoding='utf-8').read()
check(sky_of(text) == TILES['storm'], f'saved with the storm sky: {sky_of(text)}')
fog = keyvals(text, 'env_fog_controller') or {}
check(fog.get('fogcolor') == '58 64 72', f'saved with the storm fog: {fog.get("fogcolor")}')
check(keyvals(text, 'env_sun') is not None, 'saved with the moon disc entity')
check(text.count('"classname" "env_soundscape"') == 1, 'saved with the zone')

ed = Ed(tag + 'b', QUIET, args=(path,), scale=scale)
try:
    ed.wait_loaded()
    ed.click('tab:world', frames=10)
    info = world(ed, op='info')
    check(info['sky'] == TILES['storm'], 'reopened with the storm sky')
    check(len(world(ed, op='zones')['zones']) == 1, 'reopened with the zone')

    # vbsp cuts the map in the sandbox («Собрать» → «Черновик»): the weather reaches the BSP
    import newmap_bsp as B
    ed.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not ed.rect('build:go') and time.time() - t0 < 20:
        ed.settle(3)
    ed.click('build:mode:draft')
    ed.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = ed.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    ed.shot('built')
    check(job and job['exit'] == 0 and not job['error'], f'draft build finished: exit {job and job["exit"]}, error {job and job["error"]}')
    out = ((job or {}).get('finished') or {}).get('out') or ''
    check(out.replace('\\', '/').startswith(nmlib.W + '/out/'), f'built inside the sandbox: {out}')
    vlog = os.path.join(os.path.dirname(out), 'vbsp.log')
    check(os.path.exists(vlog) and 'leaked' not in open(vlog, encoding='latin1').read().lower(), 'vbsp: no leak')
    if os.path.exists(out):
        b = B.read(out)
        check(b['skyname'] == TILES['storm'], f'BSP sky: {b["skyname"]}')
        for c in ('light_environment', 'env_fog_controller', 'env_sun', 'shadow_control', 'env_soundscape'):
            check(c in b['classes'], f'{c} in the BSP')
finally:
    ed.stop()


def left_over():
    """Editors still running from this sandbox's own binary."""
    import subprocess
    exe = nmlib.EXE.replace('/', '\\').lower()
    out = subprocess.run(['powershell', '-NoProfile', '-Command',
                          "Get-CimInstance Win32_Process -Filter \"Name='wfworldnm.exe'\" | ForEach-Object { \"$($_.ProcessId) $($_.ExecutablePath)\" }"],
                         capture_output=True, text=True).stdout.split('\n')
    return [int(l.split()[0]) for l in out if l.strip() and l.split(' ', 1)[1].strip().lower() == exe]


time.sleep(3)
rest = left_over()
check(not rest, f'no editor left running after the check: {rest}')
for pid in rest:
    os.kill(pid, 9)
if not nmlib.FAILS:
    # a pass keeps only the shots and logs
    worldlib.tidy(nmlib.W)
finish()
