"""Reflections through real input. A new map gets a block of shiny tile (its VMT reflects env_cubemap): «Проверить
карту» says «Блестящее без точки отражений» and names the tile; the row takes the thing tool with the reflection
point, a click in the view puts it; the row goes. «Собрать» → «Черновик»: the built map holds vbsp's placeholder
for the point (read back from the BSP pak: c<x>_<y>_<z>.vtf, every byte the same) and the list says «Отражения не
собраны». Its button opens «Собрать отражения», which says what will happen; «Отмена» does nothing; «Запустить игру и
снять» runs the dry path (WF_LAUNCH_DRY): the map is copied into the sandbox's maps folder and the line that would
start the game (-buildcubemaps +map <name>) is shown. The game itself is never started here.
Usage: newmap_cubemaps.py [scale]. Exits nonzero on any failure."""
import io, os, shutil, struct, sys, time, zipfile

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmc{int(scale * 10)}'
GAME = W + '/game_maps'
for d in (MAPS, W + '/lad', W + '/out', GAME):
    shutil.rmtree(d, ignore_errors=True)
os.makedirs(GAME)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()
SHINY = 'TILE/TILEFLOOR021A'


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def ready_rows(e):
    e.call(cmd='ready', op='scan')
    return {r['key']: r for r in e.call(cmd='ready')['rows']}


def build(e, shot):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(0.5)
    e.settle(6)
    print(e.shot(shot))
    return job


def pak_points(bsp):
    b = open(bsp, 'rb').read()
    o, n = struct.unpack_from('<ii', b, 8 + 40 * 16)
    z = zipfile.ZipFile(io.BytesIO(b[o:o + n]))
    out = {}
    for name in z.namelist():
        base = name.rsplit('/', 1)[-1]
        if base.startswith('c') and base.endswith('.vtf') and not base.endswith('.hdr.vtf') and base[1:-4].count('_') == 2:
            v = z.read(name)
            hs = struct.unpack_from('<I', v, 12)[0]
            out[name] = len(set(v[hs:]))
    return out


e = Ed(tag, scale=scale, extra_env={'WF_INSTALL_DIR': GAME, 'WF_LAUNCH_DRY': '1'})
try:
    e.settle(10)
    e.call(cmd='new_map', name='блеск', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    rows = ready_rows(e)
    check('no_cubemap' not in rows and 'cubemaps' not in rows, f'a new map: no reflection rows {list(rows)}')

    e.call(cmd='brush', op='box', lo=[-128, 128, 0], hi=[128, 384, 16], material=SHINY)
    e.call(cmd='brush', op='clear')
    save(e)
    e.click('menu:Файл', frames=6)
    e.click('file:ready', frames=8)
    e.settle(10)
    rows = {r['key']: r for r in e.call(cmd='ready')['rows']}
    row = rows.get('no_cubemap')
    print('row', row and row['text'])
    check(row is not None and 'tilefloor021a' in row['text'].lower(), f'«Блестящее без точки отражений» names the tile: {row and row["text"]}')
    print(e.shot('no_point'))

    e.click('ready:row:no_cubemap', frames=8)
    check(e.ui().get('tool') == 'Thing', f'the row takes the thing tool: {e.ui().get("tool")}')
    e.call(cmd='ready', op='close')
    e.call(cmd='camera', pos=[0, -300, 260], ang=[35, 90])
    e.settle(6)
    u = e.ui()
    v = [c * u['zoom'] for c in u['view_rect']]
    e.click_at((v[0] + v[2]) / 2, (v[1] + v[3]) / 2, frames=10)
    e.key('Escape', frames=4)
    pts = e.call(cmd='list', expr='class=env_cubemap', limit=10)['entities']
    check(len(pts) == 1, f'a click in the view puts one reflection point: {pts}')
    rows = ready_rows(e)
    check('no_cubemap' not in rows, f'with the point the row is gone: {list(rows)}')
    save(e)

    job = build(e, 'built')
    check(job and job['exit'] == 0, f'the draft builds: {job and job.get("exit")} {job and job.get("error")}')
    fin = (job or {}).get('finished') or {}
    out_bsp = fin.get('out') or ''
    name = fin.get('map') or ''
    placeholders = pak_points(out_bsp) if os.path.isfile(out_bsp) else {}
    print('placeholders', placeholders)
    check(len(placeholders) == 1 and all(n == 1 for n in placeholders.values()), f'the built map holds one placeholder, every byte the same: {placeholders}')
    e.click('job:close', frames=6)

    rows = ready_rows(e)
    row = rows.get('cubemaps')
    check(row is not None and row['button'] == 'Собрать отражения…', f'«Отражения не собраны»: {row and row["text"]}')
    e.call(cmd='ready', op='open')
    e.settle(8)
    e.click('ready:row:cubemaps', frames=10)
    check(e.rect('cube:go') is not None and e.rect('cube:cancel') is not None, 'the window says what will happen and waits')
    print(e.shot('ask'))
    e.click('cube:cancel', frames=8)
    st = e.call(cmd='cubemaps')
    check(not st['ask'] and st['run'] is None and e.rect('cube:go') is None, f'«Отмена»: nothing ran: {st}')
    check(not os.listdir(GAME), f'«Отмена»: nothing put in the game folder: {os.listdir(GAME)}')

    e.click('ready:row:cubemaps', frames=10)
    e.click('cube:go', frames=10)
    st = e.call(cmd='cubemaps')
    run = st.get('run') or {}
    print('run', run)
    line = run.get('line', '')
    check(run.get('state') == 'dry' and '-buildcubemaps' in line and f'+map {name}' in line and '-windowed' in line, f'the game line, not started: {line}')
    copied = f'{GAME}/{name}.bsp'
    check(os.path.isfile(copied) and os.path.getsize(copied) == os.path.getsize(out_bsp), f'the map went into the (sandbox) maps folder: {copied}')
    print(e.shot('dry'))
    e.click('cube:close', frames=6)
    check(e.call(cmd='cubemaps')['run'] is None and e.rect('cube:status') is None, 'closed')
finally:
    e.stop()
finish()
