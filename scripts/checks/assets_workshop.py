"""A workshop model on a new map is reported in the build window and in «Проблемы» with its addon; nothing is packed
until «Вложить в карту» → «Да, вложить» is clicked; Ctrl+Z takes the choice back; «Показать на карте» selects the
thing; the choice survives save → reopen, and the draft build carries the model and its materials inside the BSP.
Everything is done by clicks and keys. Usage: assets_workshop.py [scale]"""
import glob, io, os, shutil, sys, time, zipfile

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'aws{int(scale * 10)}'
SB = nmlib.SB
nmlib.W = W = SB + '/sbassets/nmw'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfaws.exe'
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
for d in (MAPS, W + '/lad', W + '/out', W + '/autosave'):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
os.makedirs(nmlib.SHOTS, exist_ok=True)
nmlib.install_copy(SB + '/assetstarget/release/rusty-hammer.exe')

GOOD = ('rock', 'tree', 'stump', 'plant', 'furn', 'ware', 'build', 'light')


def wait_catalogue(ed, timeout=240):
    t0 = time.time()
    while time.time() - t0 < timeout:
        c = ed.call(cmd='status').get('catalog') or {}
        if c.get('ready'):
            return c
        time.sleep(0.5)
    return {}


def props(ed):
    return [e for e in ed.call(cmd='list').get('entities', []) if (e.get('model') or '').endswith('.mdl')]


def ws(ed):
    return (ed.call(cmd='assets', op='state') or {}).get('workshop') or {}


def wait_ws(ed, pred, timeout=10):
    t0 = time.time()
    w = ws(ed)
    while time.time() - t0 < timeout and not pred(w):
        ed.settle(6)
        w = ws(ed)
    return w


def tile_point(ed):
    r = ed.rect('model:0')
    u = ed.ui()
    z = u.get('zoom') or 1
    bottom = u['view_rect'][3]
    for _ in range(12):
        if r[1] + 30 * z < bottom:
            break
        ed.inp({'move': [r[0] + 10, bottom - 60]}, {'wait': 2}, {'wheel': -3}, {'wait': 4}, frames=6)
        r = ed.rect('model:0')
    return [(r[0] + r[2]) / 2, min((r[1] + r[3]) / 2, r[1] + 20 * z)]


def search(ed, text):
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=20)
    ed.settle(10)


def ctrl(ed, k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def save(ed):
    ctrl(ed, 's')
    t0 = time.time()
    while ed.call(cmd='status').get('unsaved') is not False and time.time() - t0 < 30:
        time.sleep(0.2)
    return ed.call(cmd='status').get('unsaved') is False


def go_on_screen(ed):
    """«Собрать» and the window title are inside the window, the way a hand can reach them."""
    import struct
    with open(ed.shot('go_check'), 'rb') as f:
        bottom = struct.unpack('>I', f.read(24)[20:24])[0]
    go, title_top = ed.rect('build:go'), ed.rect('build:mode:draft')
    return bool(go) and go[3] <= bottom and go[1] > 0 and title_top and title_top[1] > 0, (go, bottom)


def open_problems(ed):
    if not (ed.ui().get('windows') or {}).get('problems'):
        ed.inp({'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=10)
    return ed.wait_rect('problems:ws_line', 15)


ed = Ed(tag, scale=scale)
vmf = model = None
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    vmf = ed.app().get('map')
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    c = wait_catalogue(ed)
    check((c.get('addons_shown') or 0) > 0, f'addon models are offered: {c.get("addons_shown")}')
    r = ed.call(cmd='catalog', pack='addons', limit=5000) or {}
    items = [i for i in r.get('items', []) if not i.get('hidden_by_default')]
    items.sort(key=lambda i: (i['cat'] not in GOOD, 'content_races' in i['pack'], len(i['model'])))
    ed.call(cmd='camera', pos=[0, -1400, 900], ang=[35, 90])
    ed.settle(20)
    ed.key('Escape', frames=3)
    ed.click('group:things', frames=6)
    ed.click('tool:Поставить', frames=6)
    for it in items[:8]:
        search(ed, it['model'].rsplit('/', 1)[-1][:-4])
        t0 = time.time()
        while time.time() - t0 < 10 and not ed.rect('model:0'):
            ed.settle(6)
        if ed.rect('model:0'):
            model = it['model']
            break
    check(model is not None, f'an addon model is found by name: {model}')
    if model:
        ed.click_at(*tile_point(ed), frames=8)
        t0 = time.time()
        while time.time() - t0 < 5 and model not in str(ed.ui().get('tool')).lower():
            ed.settle(6)
        check(model in str(ed.ui().get('tool')).lower(), f'the model is in hand: {ed.ui().get("tool")}')
        u = ed.ui()
        v, z = u['view_rect'], u.get('zoom') or 1
        ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 6}, frames=4)
        ed.inp({'click': 'left'}, frames=10)
        t0 = time.time()
        while time.time() - t0 < 5 and not [p for p in props(ed) if p['model'] == model]:
            ed.settle(6)
        got = [p for p in props(ed) if p['model'] == model]
        if len(got) != 1:
            ed.shot('0_not_placed')
        check(len(got) == 1, f'placed: {model} {[p["model"] for p in props(ed)][:5]}')
        ed.key('Escape', frames=4)
        pid = got[0]['id'] if got else None

        # the build window: the warning only, nothing chosen
        ed.click('tool:Собрать', frames=10)
        line = ed.wait_rect('build:ws_line', 15)
        w = wait_ws(ed, lambda w: w.get('things'))
        check(line is not None, 'the build window warns about workshop models')
        check(w.get('things') == 1 and len(w.get('addons') or []) == 1, f'one model of one addon: {w.get("line")} {w.get("addons")}')
        check('мастерской' in (w.get('line') or '') and 'ошибка' in (w.get('line') or ''), f'plain words: {w.get("line")}')
        check(w.get('packed') is False and (w.get('files') or 0) >= 2 and (w.get('bytes') or 0) > 0, f'not packed by default, {w.get("files")} files {w.get("bytes")} bytes to offer')
        check(ed.rect('build:ws_pack') is not None and ed.rect('build:ws_show') is not None, 'the two buttons are there')
        ok, how = go_on_screen(ed)
        check(ok, f'«Собрать» is still inside the window with the warning: {how}')
        # no scrolling: the warning and both buttons sit just above «Собрать», outside the scrolled part of the window
        z = ed.ui().get('zoom') or 1
        go, ln = ed.rect('build:go'), ed.rect('build:ws_line')
        btns = [ed.rect('build:ws_pack'), ed.rect('build:ws_show')]
        near = go and ln and all(b and b[3] <= go[1] and b[1] >= go[1] - 70 * z for b in btns)
        one_row = ln and all(b and ln[1] <= (b[1] + b[3]) / 2 <= ln[3] and b[0] >= ln[2] for b in btns) and ln[3] - ln[1] < 24 * z
        check(near and one_row, f'one row: the words and both buttons beside them, right above «Собрать», no scroll needed: line {ln}, buttons {btns}, go {go}')
        ed.shot('1_build_warning')
        ed.key('Escape', frames=8)

        # «Проблемы»: show on the map, then pack with the size asked first
        check(open_problems(ed) is not None, '«Проблемы» shows the same warning')
        ed.click('problems:ws_show', frames=10)
        sel = ed.call(cmd='status').get('selection') or []
        check(pid in sel and len(sel) == 1, f'«Показать на карте» selects the thing: {sel}')
        ed.click('problems:ws_pack', frames=8)
        check(ed.wait_rect('problems:ws_yes', 5) is not None, 'the added size is asked before packing')
        check(ws(ed).get('packed') is False, 'nothing is chosen before «Да, вложить»')
        ed.shot('2_problems_ask')
        ed.click('problems:ws_yes', frames=10)
        w = wait_ws(ed, lambda w: w.get('packed'))
        check(w.get('packed') is True, 'packed after «Да, вложить»')
        check(ed.wait_rect('problems:ws_unpack', 5) is not None, '«Не вкладывать» offered after the choice')
        ed.shot('3_problems_packed')
        ctrl(ed, 'z')
        check(wait_ws(ed, lambda w: not w.get('packed')).get('packed') is False, 'Ctrl+Z takes the choice back')
        ctrl(ed, 'y')
        check(wait_ws(ed, lambda w: w.get('packed')).get('packed') is True, 'Ctrl+Y brings it again')
    check(save(ed), 'saved')
finally:
    ed.stop()

if vmf and model:
    ed = Ed(tag + 'r', args=(vmf,), scale=scale)
    try:
        ed.wait_loaded()
        check(len([p for p in props(ed) if p['model'] == model]) == 1, 'reopened, the model is there')
        ed.click('tool:Собрать', frames=10)
        ed.wait_rect('build:ws_line', 15)
        w = wait_ws(ed, lambda w: w.get('things'))
        check(w.get('packed') is True, f'reopened, the choice is kept: {w.get("packed")}')
        files_planned = w.get('files') or 0
        ok, how = go_on_screen(ed)
        check(ok, f'«Собрать» is inside the window after reopening: {how}')
        ed.click('build:mode:draft', frames=4)
        ed.click('build:go', frames=10)
        job = {}
        t0 = time.time()
        while time.time() - t0 < 900:
            job = ed.call(cmd='compile', op='status').get('job') or {}
            if job and not job.get('running', True):
                break
            time.sleep(1)
        check(job.get('exit') == 0, f'the map builds: {({k: job.get(k) for k in ("mode", "exit", "why")})}')
        ed.settle(20)
        if ed.rect('job:workshop'):
            ed.shot('4_built')
        check(ed.rect('job:workshop') is not None, 'the build result says the workshop models went in')
        bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
        if bsps:
            from assetslib import bsp_lump
            data = open(max(bsps, key=os.path.getmtime), 'rb').read()
            names = [n.lower().replace('\\', '/') for n in zipfile.ZipFile(io.BytesIO(bsp_lump(data, 40))).namelist()]
            base = model[:-4]
            check(model in names, f'{model} is inside the BSP')
            check(f'{base}.vvd' in names and any(n.startswith(base) and n.endswith('.vtx') for n in names), 'its .vvd and .vtx are inside')
            mats = [n for n in names if n.startswith('materials/') and not n.startswith('materials/maps/') and n.endswith(('.vmt', '.vtf'))]
            print(f'  pak: {len(names)} files, materials {len(mats)}, planned {files_planned}', flush=True)
            check(bool(mats), f'its materials are inside: {mats[:4]}')
        else:
            check(False, f'a BSP in {W}/out')
    finally:
        ed.stop()
finish()
