"""«Наборы» through real input:
- an addon folder and a .gma dropped on the window become two packs of the library, each in its own folder with
  pack.json; the «Наборы» window lists them with counts;
- the catalogue's pack filter shows only the pack's model; it is placed by clicks, saved, the map's
  <map>.packs.json names the pack; a draft build has it as a static prop and carries the model and its material
  in the BSP, byte for byte as in the library;
- «Выгрузить набор» writes one zip with pack.json; switched off, the pack is reported with «Включить набор»;
  removed, the open map lacks it and says so; the zip dropped back brings it again;
- a teammate's editor with an empty library opening the map is told which pack it lacks; the zip dropped there
  makes the model whole. Usage: assets_libpacks.py"""
import io, json, os, shutil, struct, sys, time, zipfile, zlib

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'libpacks'
install_copy()
for d in (W + '/packs', W + '/packs_mate', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map('rhpacks')
SRC = 'models/props_borealis/mooring_cleat01'

# pack A: an unpacked addon folder
A = FILES + '/kneht_addon'
shutil.rmtree(A, ignore_errors=True)
model_copy(SRC, A + '/models/rhpack', 'cleat', 'rhpack/cleat.mdl', 'models\\rhpack/')
os.makedirs(A + '/materials/models/rhpack', exist_ok=True)
vmt_text = hl2_file('materials/models/props_borealis/mooring_cleat001.vmt').decode('latin1').replace('props_borealis', 'rhpack')
open(A + '/materials/models/rhpack/mooring_cleat001.vmt', 'w', encoding='latin1').write(vmt_text)
open(A + '/materials/models/rhpack/mooring_cleat001.vtf', 'wb').write(hl2_file('materials/models/props_borealis/mooring_cleat001.vtf'))
json.dump({'title': 'Портовые кнехты', 'type': 'model', 'tags': ['build']}, open(A + '/addon.json', 'w', encoding='utf-8'), ensure_ascii=False)
CLEAT = 'models/rhpack/cleat.mdl'
A_NAME = 'Портовые кнехты'

# pack B: a .gma with another copy
B_DIR = FILES + '/gma_src'
shutil.rmtree(B_DIR, ignore_errors=True)
bparts = model_copy(SRC, B_DIR + '/models/rhgma', 'post', 'rhgma/post.mdl', 'models\\rhgma/')
bfiles = {f'models/rhgma/post.{e}': open(p, 'rb').read() for e, p in bparts.items()}
bfiles['materials/models/rhgma/mooring_cleat001.vmt'] = vmt_text.replace('rhpack', 'rhgma').encode('latin1')
bfiles['materials/models/rhgma/mooring_cleat001.vtf'] = hl2_file('materials/models/props_borealis/mooring_cleat001.vtf')


def gma(path, title, files):
    """A GMA (version 3) written from the format: header, file table, the files, a CRC of all before it."""
    c = lambda s: s.encode('utf-8') + b'\0'
    out = bytearray(b'GMAD' + bytes([3]) + struct.pack('<QQ', 0, int(time.time())) + b'\0')
    out += c(title) + c(json.dumps({'description': 'проверка', 'type': 'model', 'tags': []})) + c('rh') + struct.pack('<i', 1)
    for k, (n, b) in enumerate(files.items(), 1):
        out += struct.pack('<I', k) + c(n) + struct.pack('<qI', len(b), zlib.crc32(b) & 0xffffffff)
    out += struct.pack('<I', 0)
    for b in files.values():
        out += b
    out += struct.pack('<I', zlib.crc32(bytes(out)) & 0xffffffff)
    open(path, 'wb').write(out)
    return path


gma_path = gma(FILES + '/kolonny.gma', 'Столбики', bfiles)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def packs(ed):
    return ed.assets(op='packs')


def pack(ed, name):
    return next((p for p in packs(ed)['packs'] if p['name'] == name), None)


def idle(ed):
    return wait(lambda: (lambda s: s if not s['busy'] else None)(packs(ed)), 'pack work done', 120)


def wait_catalogue(ed, timeout=240):
    t0 = time.time()
    while time.time() - t0 < timeout and not (ed.call(cmd='status').get('catalog') or {}).get('ready'):
        time.sleep(0.5)


def cat_rows(ed):
    return [r.get('model') for r in (ed.call(cmd='ui').get('cat_rows') or [])]


def props_of(ed, model):
    return ed.call(cmd='list', model=model)['entities']


ed = Ed(tag, args=[vmf])
try:
    ed.wait_loaded()
    wait_catalogue(ed)
    check(packs(ed)['packs'] == [], 'the library is empty to start with')

    # an addon folder and a .gma dropped together
    ed.drop(A, gma_path)
    st = idle(ed)
    a, b = pack(ed, A_NAME), pack(ed, 'Столбики')
    check(a and a['models'] == 1 and a['materials'] == 1 and a['on'], f'the addon folder is a pack named from addon.json: {a}')
    check(b and b['models'] == 1 and b['materials'] == 1, f'the .gma is a pack: {b}')
    norm = lambda s: os.path.normcase(os.path.normpath(s))
    check(a and b and norm(os.path.dirname(a['dir'])) == norm(os.path.dirname(b['dir'])) == norm(st['root']) and a['dir'] != b['dir'], 'each pack in its own folder of the library')
    for p in (a, b):
        m = json.load(open(p['dir'] + '/pack.json', encoding='utf-8'))
        check(m.get('uid') and m.get('name') == p['name'], f'{p["name"]}: pack.json {m}')
    check(os.path.isfile(a['dir'] + '/' + CLEAT) and os.path.isfile(b['dir'] + '/models/rhgma/post.mdl'), 'the files lie by their game paths')
    check(st['open'] and ed.rect(f'packs:name:{a["id"]}') is not None, 'the «Наборы» window opened and lists the pack')
    ed.settle(8)
    ed.shot('1_packs_window')

    # the catalogue: «Поставить», the pack filter, the one model, placed by a click on the floor
    ed.click('packs:window', frames=2)
    ed.call(cmd='camera', pos=[60, 256, 200], ang=[35, 0])
    ed.settle(6)
    ed.key('Escape', frames=4)
    ed.click('seg:Вещи', frames=6)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:pack', frames=6)
    label = f'Набор «{A_NAME}»'
    ed.click(f'cat:pack:{label}', frames=10)
    rows = wait(lambda: cat_rows(ed) or None, 'catalogue rows', 20)
    check(rows == [CLEAT], f'the pack filter shows only its model: {rows}')
    ed.settle(10)
    ed.shot('2_catalogue_pack')
    # done with the window: it stands over the 3D view
    ed.assets(op='packs_window', open=False)
    r = ed.wait_rect('model:0')
    ed.click_at((r[0] + r[2]) / 2, r[1] + 20, frames=8)
    v = ed.view()
    ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 6}, frames=4)
    ed.inp({'click': 'left'}, frames=10)
    ed.key('Escape', frames=4)
    items = wait(lambda: props_of(ed, CLEAT), 'the model placed', 10)
    check(len(items) == 1, f'one model from the pack stands on the map: {items}')
    ed.call(cmd='select', ids=[items[0]['id']])
    ed.settle(10)
    check(ed.rect('card:pack') is not None, 'the selected model\'s card says which pack it is from')
    ed.shot('3_placed')
    st = ed.assets(op='state')
    want = {CLEAT, 'models/rhpack/cleat.vvd', 'models/rhpack/cleat.dx90.vtx', 'models/rhpack/cleat.phy',
            'materials/models/rhpack/mooring_cleat001.vmt', 'materials/models/rhpack/mooring_cleat001.vtf'}
    check(want <= set(st['pack']), f'the build will carry the model and its material: {sorted(st["pack"])}')

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    side = vmf[:-4] + '.packs.json'
    sc = json.load(open(side, encoding='utf-8')) if os.path.isfile(side) else {}
    check([(x['name'], x['things']) for x in sc.get('packs', [])] == [(A_NAME, 1)], f'{os.path.basename(side)} names the pack: {sc}')

    # the draft build
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running'):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'draft build: exit {job.get("exit")} {job.get("error")}')
    ed.settle(6)
    ed.shot('4_built')
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhpacks/rhpacks.bsp'
    if os.path.isfile(bsp):
        check(bsp_static_props(bsp) == [CLEAT], f'static prop lump holds the pack model: {bsp_static_props(bsp)}')
        pak = bsp_pak_names(bsp)
        for rel in sorted(want):
            check(pak.get(rel) == open(f'{a["dir"]}/{rel}', 'rb').read(), f'the BSP carries {rel} from the library')
        check(not [n for n in pak if 'rhgma' in n], 'the unused pack is not packed')
    else:
        check(False, f'no BSP at {bsp}')

    # «Выгрузить набор»: one zip
    zpath = FILES + '/kneht_share.zip'
    if os.path.exists(zpath):
        os.remove(zpath)
    ed.assets(op='packs_window', open=True)
    ed.assets(op='pack_export', pack=a['id'], path=zpath)
    st = idle(ed)
    check((st['last'] or {}).get('ok') and os.path.isfile(zpath), f'exported: {st["last"]}')
    z = zipfile.ZipFile(zpath)
    names = set(z.namelist())
    pj = json.loads(z.read('pack.json').decode('utf-8')) if 'pack.json' in names else {}
    check(want <= names and pj.get('uid') == json.load(open(a['dir'] + '/pack.json', encoding='utf-8'))['uid'] and pj.get('name') == A_NAME, f'the zip has the files and pack.json: {sorted(names)[:8]} {pj}')
    check(z.testzip() is None, 'the zip reads back without a CRC error')
    z.close()

    # switched off by its box: the map reports it with «Включить набор»
    ed.click(f'packs:on:{a["id"]}', frames=10)
    st = wait(lambda: (lambda s: s if s['off'] else None)(packs(ed)), 'the off pack reported', 20)
    check(not pack(ed, A_NAME)['on'] and [o['name'] for o in st['off']] == [A_NAME], f'off: {st["off"]}')
    ed.settle(8)
    ed.shot('5_off')
    on_btn = f'packs:off_on:{a["id"]}' if ed.rect(f'packs:off_on:{a["id"]}') else f'packs:need_on:{a["id"]}'
    ed.click(on_btn, frames=10)
    wait(lambda: pack(ed, A_NAME)['on'] and not packs(ed)['off'], 'on again', 20)
    check(True, 'the button in the report switches it back on')

    # removed: a warning first, then the map lacks it
    ed.click(f'packs:remove:{a["id"]}', frames=6)
    check(ed.rect(f'packs:remove_yes:{a["id"]}') is not None, 'removing asks first')
    ed.settle(6)
    ed.shot('6_remove_asks')
    ed.click(f'packs:remove_yes:{a["id"]}', frames=10)
    st = wait(lambda: (lambda s: s if s['needs'] else None)(packs(ed)), 'the map lacks the pack', 20)
    check(pack(ed, A_NAME) is None and not os.path.exists(a['dir']), 'the pack and its folder are gone')
    check([(n['name'], n['off']) for n in st['needs']] == [(A_NAME, None)], f'the open map says it lacks it: {st["needs"]}')
    ed.settle(8)
    ed.shot('7_lacks')

    # the zip dropped back
    ed.drop(zpath)
    st = idle(ed)
    back = pack(ed, A_NAME)
    check(back and back['models'] == 1, f'the zip brings the pack back: {back}')
    wait(lambda: not packs(ed)['needs'], 'nothing lacking', 20)
    check(True, 'and the map lacks nothing')
finally:
    ed.stop()

# a teammate: own library, the map and the zip handed over
mate = {'WF_LIBRARY': W + '/packs_mate'}
ed = Ed(tag + 'm', args=[vmf], extra_env=mate)
try:
    ed.wait_loaded()
    st = wait(lambda: (lambda s: s if s['needs'] else None)(packs(ed)), 'the lack seen', 30)
    check(st['root'].replace('\\', '/').lower() == (W + '/packs_mate').lower() and st['packs'] == [], f'the teammate\'s library is his own and empty: {st["root"]}')
    check([(n['name'], n['off']) for n in st['needs']] == [(A_NAME, None)], f'opening the map names the lacking pack: {st["needs"]}')
    last = ed.call(cmd='status').get('last_ui') or ''
    ed.assets(op='packs_window', open=True)
    ed.settle(8)
    check(ed.rect(next((k for k in ed.rects() if k.startswith('packs:need:')), 'x')) is not None, 'the «Наборы» window shows the lacking pack')
    ed.shot('8_mate_lacks')
    ed.drop(zpath)
    idle(ed)
    wait(lambda: not packs(ed)['needs'], 'nothing lacking at the teammate', 30)
    check(pack(ed, A_NAME) is not None, 'the zip made the map whole at the teammate')
    st = ed.assets(op='state')
    check(not [m for m in st['missing'] if m['name'] == CLEAT], f'the model is no longer missing: {st["missing"]}')
    ed.settle(8)
    ed.shot('9_mate_whole')
    print('status line on open:', last)
finally:
    ed.stop()
finish()
