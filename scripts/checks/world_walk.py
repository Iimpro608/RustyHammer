"""A beginner's walk through «Мир» and «Звуки места» on a map made by «Новая карта», by real input, with a
shot at every step to look at: every weather tile, every zone action with Ctrl+Z / Ctrl+Y, save, a restart
into the start screen and the map from «Последние проекты», a draft build. Its own sandbox (sbworldwk).
usage: world_walk.py [scale]"""
import json, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib
from nmlib import Ed, check, finish
import worldlib

Ed.reveal = worldlib.Ed.reveal
Ed.click = worldlib.Ed.click
Ed.center = worldlib.Ed.center
Ed.key = worldlib.Ed.key
Ed.drag = worldlib.Ed.drag

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'wk{int(scale * 10)}'
nmlib.W = nmlib.SB + '/sbworldwk'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfworldwk.exe'
nmlib.PORTS = range(27930, 27940)
shutil.rmtree(nmlib.W, ignore_errors=True)
nmlib.install_copy(os.environ.get('WF_EXE', nmlib.SB + '/worldtarget/release/rusty-hammer.exe'))
open(nmlib.W + '/settings.json', 'w').write('{"tour_done": true}')
os.makedirs(nmlib.W + '/lad/RustyHammer', exist_ok=True)
open(nmlib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
QUIET = {'WF_SOUND_VOLUME': '0'}
STEP = [0]


def shot(ed, name):
    STEP[0] += 1
    ed.settle(6)
    ed.shot(f'{STEP[0]:02d}_{name}')


def undo_n(ed):
    return ed.call(cmd='status').get('undo', 0)


def last_label(ed):
    h = ed.call(cmd='history').get('undo') or []
    return h[-1].get('label') if h else None


def until(pred, timeout=8):
    t0 = time.time()
    while not pred() and time.time() - t0 < timeout:
        time.sleep(0.15)
    return pred()


def undo_redo(ed, what, value):
    """Ctrl+Z takes the last step back and Ctrl+Y brings it again; `value` reads what the step changed."""
    n, after, label = undo_n(ed), value(), last_label(ed)
    ed.key('z', ctrl=True)
    back = until(lambda: undo_n(ed) == n - 1) and value()
    ed.key('y', ctrl=True)
    again = until(lambda: undo_n(ed) == n) and value()
    check(back != after and again == after, f'{what}: Ctrl+Z and Ctrl+Y ({label}): {after} -> {back} -> {again}')


def zones(ed):
    return ed.call(cmd='world', op='zones')


ed = Ed(tag, QUIET, scale=scale)
path = None
try:
    ed.settle(10)
    shot(ed, 'start')
    ed.click('start:new', frames=6)
    shot(ed, 'newmap_card')
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    path = ed.app().get('map')
    time.sleep(1)
    shot(ed, 'new_map')
    sw, top = ed.rect('daylight:switch'), ed.rect('starter:close')
    check(sw and top and sw[3] <= top[1], f'the light switch stands above the «С чего начать» tiles, not on them: {sw} / {top}')
    check(ed.rect('daylight:hint_ok') is not None, 'a new night map shows the note about even light')

    ed.click('tab:world', frames=10)
    until(lambda: all(t['picture'] for t in ed.call(cmd='world', op='info')['tiles']), 30)
    shot(ed, 'world_tab')
    for code in ('day', 'dusk', 'moon_night', 'misty_morning', 'storm'):
        sky0 = ed.call(cmd='world', op='info')['sky']
        ed.click(f'world:preset:{code}', frames=12)
        ed.settle(10)
        shot(ed, f'tile_{code}')
        if code in ('day', 'misty_morning'):
            check(ed.rect('daylight:hint_ok') is None, f'no «opened dark» note on a light map ({code})')
        undo_redo(ed, f'tile {code}', lambda: (ed.call(cmd='world', op='info')['sky'], ed.call(cmd='status')['env'].get('fog')))
    ed.click('world:preset:from_file', frames=12)
    shot(ed, 'tile_from_file')

    # the panel further down, a section at a time
    for name in ('world:dome', 'world:fog_on', 'world:sky_fog', 'world:sky_pick', 'world:lut_pick', 'world:zones'):
        if ed.reveal(name):
            shot(ed, 'panel_' + name.split(':')[1])

    # the sky by its plain name; the HDR twins are not listed twice
    info = ed.call(cmd='world', op='info')
    check(info.get('sky_title') == 'Северное сияние', f'the night sky has a plain name: {info.get("sky_title")} ({info.get("sky")})')
    ed.click('world:sky_pick', frames=10)
    ed.settle(20)
    tiles = [n[10:] for n in ed.rects() if n.startswith('world:sky:')]
    skies = ed.call(cmd='world', op='skies')
    check(tiles and 'sky_day01_01' in skies and 'sky_day01_01_hdr' not in skies and 'militia_hdr' in skies, f'HDR twins are listed once, an HDR-only sky stays: {len(skies)} skies')
    shot(ed, 'sky_list')
    ed.click('world:sky_pick', frames=8)
    # «Звуки места»
    ed.click('world:zones', frames=8)
    shot(ed, 'zones_on')
    rs = ed.rects()
    side, strip = rs['world:window'], rs['strip']
    sx, sy = (strip[2] + side[0]) / 2, (strip[1] + strip[3]) / 2 + 40
    info = ed.call(cmd='world', op='info')
    ed.call(cmd='camera', pos=[0, 0, 1400], ang=[89, 90])
    ed.settle(10)
    n0 = len(zones(ed)['zones'])
    ed.click('world:zone_add', frames=8)
    shot(ed, 'zone_add_armed')
    ed.inp({'move': [sx, sy]}, {'wait': 2}, {'click': 'left'}, frames=10)
    st = zones(ed)
    check(len(st['zones']) == n0 + 1 and st['selected'], f'a click on the ground adds a zone: {len(st["zones"])}')
    shot(ed, 'zone_added')
    zid = st['selected']
    undo_redo(ed, 'add a zone', lambda: len(zones(ed)['zones']))
    after = zones(ed)
    check(any(z['id'] == zid for z in after['zones']), 'Ctrl+Y brings the same zone back')
    if after['selected'] != zid:
        # editor-wide: redo of an addition does not pick it again (editor::undo), not a «Мир» matter
        print('NOTE after Ctrl+Y the new zone is not picked, its card hides until a click on it')
    shot(ed, 'zone_redo')
    if after['selected'] != zid:
        # a beginner picks it again by a click on it
        ed.inp({'move': [sx, sy]}, {'wait': 2}, {'click': 'left'}, frames=10)
        check(zones(ed)['selected'] == zid, 'a click on the zone picks it')

    def zone():
        return next((z for z in zones(ed)['zones'] if z['id'] == zid), None)

    if ed.rect('world:zone_play') or ed.reveal('world:zone_play'):
        ed.click('world:zone_play', frames=8)
        time.sleep(1.5)
        ls = ed.call(cmd='status')['listen']
        check(not ls.get('error') and (ls.get('players') or ls.get('random_parts')), f'▶ plays the zone: {ls.get("error")}, {ls.get("players")}')
        shot(ed, 'zone_play')
        ed.click('world:zone_play', frames=8)
    kinds = zones(ed).get('kinds') or []
    other = next((k['name'] for k in kinds if k['name'] != zone()['name']), None)
    if other and ed.reveal(f'world:kind:{other}'):
        ed.click(f'world:kind:{other}', frames=10)
        check(zone()['name'] == other, f'the kind changes: {zone()["name"]}')
        shot(ed, 'zone_kind')
        undo_redo(ed, 'zone kind', lambda: zone()['name'])
    r = ed.reveal('world:zone_radius')
    if r:
        y = (r[1] + r[3]) / 2
        n = undo_n(ed)
        ed.drag((r[0] + (r[2] - r[0]) * 0.3, y), (r[0] + (r[2] - r[0]) * 0.8, y), steps=8)
        until(lambda: undo_n(ed) > n)
        check(undo_n(ed) == n + 1, f'the reach drag is one step: {undo_n(ed) - n}')
        shot(ed, 'zone_radius')
        undo_redo(ed, 'zone reach', lambda: zone()['radius'])
    if ed.reveal('world:zone_all'):
        ed.click('world:zone_all', frames=8)
        shot(ed, 'zone_all')
        undo_redo(ed, 'heard everywhere', lambda: zone()['radius'])
    ed.click('world:holes', frames=8)
    until(lambda: (zones(ed).get('holes') or {}) and not zones(ed).get('holes_busy'), 60)
    shot(ed, 'holes')
    ed.click('world:holes', frames=8)
    if ed.reveal('world:zone_remove'):
        ed.click('world:zone_remove', frames=8)
        check(zone() is None, 'the zone is taken away')
        shot(ed, 'zone_removed')
        undo_redo(ed, 'remove the zone', lambda: zone() is None)

    ed.click('world:preset:storm', frames=12)
    ed.key('s', ctrl=True, frames=20)
    check(until(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    shot(ed, 'saved')
finally:
    ed.stop()

ed = Ed(tag + 'b', QUIET, args=('--start',), scale=scale)
try:
    until(lambda: any(k.startswith('recent:') for k in ed.rects()), 120)
    shot(ed, 'restart')
    rec = ed.call(cmd='recent')
    k = next((i for i, r in enumerate(rec) if os.path.exists(r['path']) and os.path.samefile(r['path'], path)), None)
    check(k is not None, 'the new map is among the recent ones')
    ed.click(f'recent:{k}', frames=10)
    ed.wait_loaded()
    ed.settle(20)
    env = ed.call(cmd='status')['env']
    check(env.get('fog') and env['fog'].get('color') == [58.0, 64.0, 72.0], f'the storm is there after the restart: {env.get("fog")}')
    # the walk ends with the zone taken away
    check(len(zones(ed)['zones']) == n0, 'the zones are as saved after the restart')
    shot(ed, 'reopened')
    ed.click('tool:Собрать', frames=10)
    until(lambda: ed.rect('build:go'), 20)
    shot(ed, 'build_window')
    ed.click('build:mode:draft')
    # the window must stand still before the click; a click that starts nothing is told from a refusal by
    # what is left: the window still open with no job, or a message in the status line
    until(lambda: (lambda a: (time.sleep(0.3), a == ed.rect('build:go'))[1])(ed.rect('build:go')), 10)
    ed.click('build:go', frames=8)
    for attempt in range(2):
        if until(lambda: ed.call(cmd='compile', op='status').get('job') is not None, 10):
            break
        st = ed.call(cmd='compile', op='status')
        s = ed.call(cmd='status')
        print(f'  no job {10 * (attempt + 1)} s after «Собрать»: window open {st.get("dialog")}, go button {ed.rect("build:go")}, '
              f'status line {ed.call(cmd="ui").get("status_msg")!r}'
              f', editor busy {s.get("busy")} ({s.get("job")})')
        shot(ed, f'build_no_job_{attempt}')
        if st.get('dialog') and ed.rect('build:go'):
            ed.click('build:go', frames=8)
    # a job that never starts (refused, or the click missed) shows no job at all: give up on it in 20 s,
    # not after the whole build time
    job, st = None, {}
    t0 = time.time()
    while time.time() - t0 < 600:
        st = ed.call(cmd='compile', op='status')
        job = st.get('job')
        if job and not job['running']:
            break
        if not job and time.time() - t0 > 20:
            break
        time.sleep(1)
    shot(ed, 'built')
    if not job:
        print('  compile status without a job:', json.dumps(st, ensure_ascii=False)[:1500])
        print('  status line:', ed.call(cmd='ui').get('status_msg'))
    check(job is not None, 'the draft build started')
    check(job and job['exit'] == 0 and not job['error'], f'draft build: exit {job and job["exit"]}, error {job and job["error"]}')
finally:
    ed.stop()
if not nmlib.FAILS:
    # a pass keeps only the shots and logs
    worldlib.tidy(nmlib.W)
finish()
