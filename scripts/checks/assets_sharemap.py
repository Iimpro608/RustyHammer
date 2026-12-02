"""«Отдать карту товарищу» end to end, two people with their own libraries:
- A: an addon folder dropped becomes a pack, its model placed by clicks; two own textures made from pictures and laid
  on walls; a window picture laid on a wall; saved: <map>.packs.json names both packs with the paths the map uses;
- A: «Мои текстуры» handed over once by itself (an older copy: one texture), later «Файл → Отдать карту товарищу…»
  writes one zip: the map as saved, its note of packs, the addon pack whole, of «Мои текстуры» only what the map uses;
- B (separate empty library) has a map and «Мои текстуры» of his own, and A's older «Мои текстуры»; a zip made by
  a newer editor is refused with words and changes nothing; A's zip dropped on the window adds the addon pack, gives
  A's «Мои текстуры» the textures it lacked (one pack, not two), leaves B's own textures as they were, and opens the
  map from B's maps folder with nothing missing;
- B builds it in draft: the model is a static prop, every model file and texture is in the BSP byte for byte as A
  had them; B saves, reopens, and the map still lacks nothing. Usage: assets_sharemap.py"""
import glob, hashlib, json, os, shutil, sys, time, zipfile

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'sharemap'
install_copy()
SA, SBD = W + '/share_a', W + '/share_b'
for d in (SA, SBD, W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
os.makedirs(SA, exist_ok=True)
os.makedirs(SBD, exist_ok=True)
vmf = make_map('rhshare')
mate_vmf = make_map('rhmate')
A_ENV = {'WF_LIBRARY': SA + '/packs'}
B_ENV = {'WF_LIBRARY': SBD + '/packs'}

SRC = 'models/props_borealis/mooring_cleat01'
ADDON = FILES + '/share_addon'
shutil.rmtree(ADDON, ignore_errors=True)
model_copy(SRC, ADDON + '/models/rhshare', 'cleat', 'rhshare/cleat.mdl', 'models\\rhshare/')
os.makedirs(ADDON + '/materials/models/rhshare', exist_ok=True)
vmt_text = hl2_file('materials/models/props_borealis/mooring_cleat001.vmt').decode('latin1').replace('props_borealis', 'rhshare')
open(ADDON + '/materials/models/rhshare/mooring_cleat001.vmt', 'w', encoding='latin1').write(vmt_text)
open(ADDON + '/materials/models/rhshare/mooring_cleat001.vtf', 'wb').write(hl2_file('materials/models/props_borealis/mooring_cleat001.vtf'))
# a file the map never uses: a whole pack still carries it
open(ADDON + '/materials/models/rhshare/spare.vmt', 'w').write('"VertexLitGeneric" { "$basetexture" "models/rhshare/mooring_cleat001" }\n')
json.dump({'title': 'Причал', 'type': 'model'}, open(ADDON + '/addon.json', 'w', encoding='utf-8'), ensure_ascii=False)
CLEAT = 'models/rhshare/cleat.mdl'
PACK = 'Причал'

brick_png = png(f'{FILES}/Кирпич товарища.png', 128, 128, brick)
gate_png = png(f'{FILES}/Доски.png', 128, 64, lambda x, y: (40, 120 + (x // 16) % 2 * 30, 50))
own_b_png = png(f'{FILES}/Песок у Б.png', 64, 64, lambda x, y: (200, 180 + (x + y) % 20, 120))
OLD_ZIP = SA + '/my_textures_old.zip'
SHARE_ZIP = SA + '/rhshare.zip'
NEWER_ZIP = SA + '/from_newer.zip'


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


def by_name(ed, name):
    return next((p for p in packs(ed)['packs'] if p['name'] == name), None)


def idle(ed, timeout=180):
    return wait(lambda: (lambda s: s if not s['busy'] else None)(packs(ed)), 'pack work done', timeout)


def face_mat(ed):
    return (ed.call(cmd='face', op='info').get('material') or '').lower()


def pick_face(ed, pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(6)
    v = ed.view()
    c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    ed.inp({'move': c}, frames=3)
    ed.inp({'click_at': c}, frames=4)
    return ed.call(cmd='face', op='info')


def own_texture(ed, picture, pos, ang):
    """A wall face picked by a click, the picture dropped, «Создать» on its card: the face takes the new material."""
    ed.key('g', frames=6)
    fi = pick_face(ed, pos, ang)
    check(fi.get('selected') == 1, f'a wall face is picked for {os.path.basename(picture)}')
    before = face_mat(ed)
    ed.drop(picture)
    ed.wait_rect('card:create')
    ed.click('card:create', frames=6)
    m = wait(lambda: (lambda f: f if f.startswith('mytex_') and f != before else None)(face_mat(ed)), f'{picture} on the face')
    ed.key('Escape', frames=4)
    return m


def mine(ed):
    return next((p for p in packs(ed)['packs'] if p['id'] == 'my_textures'), None)


def sha(path):
    return hashlib.sha1(open(path, 'rb').read()).hexdigest()


def wait_catalogue(ed, timeout=240):
    t0 = time.time()
    while time.time() - t0 < timeout and not (ed.call(cmd='status').get('catalog') or {}).get('ready'):
        time.sleep(0.5)


def cat_rows(ed):
    return [r.get('model') for r in (ed.call(cmd='ui').get('cat_rows') or [])]


def px(ed, *pts):
    return ed.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def drag(ed, a, b, frames=14):
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=10)
    ed.settle(6)


# ------------------------------------------------------------------------------------------ A makes the map
ed = Ed(tag + 'a', args=[vmf], extra_env=A_ENV)
try:
    ed.wait_loaded()
    wait_catalogue(ed)
    st = packs(ed)
    check(st['root'].replace('\\', '/').lower() == (SA + '/packs').lower() and st['packs'] == [], f'A starts with an empty library of his own: {st["root"]}')

    ed.drop(ADDON)
    idle(ed)
    p = by_name(ed, PACK)
    check(p and p['models'] == 1, f'the addon folder is a pack: {p}')
    ed.assets(op='packs_window', open=False)

    # the model by clicks: catalogue, the pack's filter, a click on the floor
    ed.call(cmd='camera', pos=[60, 256, 200], ang=[35, 0])
    ed.settle(6)
    ed.click('seg:Вещи', frames=6)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:pack', frames=6)
    ed.click(f'cat:pack:Набор «{PACK}»', frames=10)
    rows = wait(lambda: cat_rows(ed) or None, 'catalogue rows', 20)
    check(rows == [CLEAT], f'the pack filter shows its model: {rows}')
    r = ed.wait_rect('model:0')
    ed.click_at((r[0] + r[2]) / 2, r[1] + 20, frames=8)
    v = ed.view()
    ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 6}, frames=4)
    ed.inp({'click': 'left'}, frames=10)
    ed.key('Escape', frames=4)
    check(len(wait(lambda: ed.call(cmd='list', model=CLEAT)['entities'], 'the model placed', 10)) == 1, 'the pack model stands on the map')

    brick_mat = own_texture(ed, brick_png, [120, 256, 128], [0, 0])
    a_mine = mine(ed)
    # the older copy a teammate already got: «Мои текстуры» with the first texture only
    ed.assets(op='pack_export', pack='my_textures', path=OLD_ZIP)
    st = idle(ed)
    check((st['last'] or {}).get('ok') and os.path.isfile(OLD_ZIP), f'«Мои текстуры» handed over once by itself: {st["last"]}')
    gate_mat = own_texture(ed, gate_png, [400, 256, 128], [0, 180])
    check(gate_mat != brick_mat and gate_mat.split('/')[0] == brick_mat.split('/')[0], f'two own textures in one folder: {brick_mat}, {gate_mat}')

    # a window picture laid on the +y wall from the face card
    ed.key('g', frames=6)
    pick_face(ed, [256, 120, 128], [0, 90])
    ed.click('face:window', frames=8)
    dark = wait(lambda: (lambda d: d.get('material') if (d.get('material') or '').startswith('overlays/mytex_') else None)(ed.call(cmd='ui').get('decal') or {}), 'the window in the hand')
    a, b = px(ed, (180, 511.5, 128), (210, 511.5, 128))
    drag(ed, a, b)
    ov = ed.call(cmd='decal', op='info')['overlays']
    check([o['material'].lower() for o in ov] == [dark], f'the window is on the wall: {[o["material"] for o in ov]}')
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    sc = json.load(open(vmf[:-4] + '.packs.json', encoding='utf-8'))
    by = {x['name']: x for x in sc['packs']}
    check(set(by) == {PACK, 'Мои текстуры'}, f'the note beside the map names both packs: {list(by)}')
    check(CLEAT in by.get(PACK, {}).get('paths', []) and {f'materials/{brick_mat}.vmt', f'materials/{gate_mat}.vmt', f'materials/{dark}.vmt'} <= set(by.get('Мои текстуры', {}).get('paths', [])),
          f'and the paths the map uses from each: {[(k, v.get("paths")) for k, v in by.items()]}')

    # «Файл → Отдать карту товарищу…»: the hidden test window answers the save dialog by the control port
    ed.click('menu:Файл', frames=6)
    ed.wait_rect('file:share')
    ed.settle(4)
    ed.shot('1_file_menu')
    ed.click('file:share', frames=6)
    ed.assets(op='share_result', path=SHARE_ZIP)
    st = idle(ed)
    last = (st['last'] or {}).get('ok') or ''
    check('товарищу' in last and os.path.isfile(SHARE_ZIP), f'one file written, the words say what to do with it: {last or st["last"]}')
    ed.settle(8)
    ed.shot('2_shared')
    a_files = {}
    for pk in packs(ed)['packs']:
        for f in glob.glob(pk['dir'] + '/**/*', recursive=True):
            if os.path.isfile(f) and not f.endswith('pack.json'):
                a_files[os.path.relpath(f, pk['dir']).replace('\\', '/').lower()] = open(f, 'rb').read()
    a_mine = mine(ed)
finally:
    ed.stop()

z = zipfile.ZipFile(SHARE_ZIP)
names = set(z.namelist())
about = json.loads(z.read('rhmap.json'))
check(z.testzip() is None, 'the zip reads back without a CRC error')
check(z.read('map/rhshare.vmf') == open(vmf, 'rb').read(), 'the map in the zip is the saved map, byte for byte')
check('map/rhshare.packs.json' in names, 'the note of packs goes with it')
dirs = {x['name']: x for x in about['packs']}
check(set(dirs) == {PACK, 'Мои текстуры'} and about['format'] == 1, f'rhmap.json: {about}')
pk = dirs.get(PACK, {})
in_pack = {n[len(pk.get('dir', '')) + 1:] for n in names if n.startswith(pk.get('dir', '?') + '/')}
check({CLEAT, 'materials/models/rhshare/spare.vmt', 'pack.json'} <= in_pack and not pk.get('partial'), f'the addon pack goes whole: {sorted(in_pack)}')
mk = dirs.get('Мои текстуры', {})
in_mine = {n[len(mk.get('dir', '')) + 1:] for n in names if n.startswith(mk.get('dir', '?') + '/')} - {'pack.json'}
want_mine = {f'materials/{m}.{e}' for m in (brick_mat, gate_mat, dark) for e in ('vmt', 'vtf')}
check(mk.get('partial') and in_mine == want_mine, f'of «Мои текстуры» only what the map uses: {sorted(in_mine)}')
m_manifest = json.loads(z.read(mk['dir'] + '/pack.json')) if mk else {}
check(set(m_manifest.get('textures', {})) == {brick_mat, gate_mat, dark}, f'with their names: {list(m_manifest.get("textures", {}))}')
z.close()

# a zip from a newer editor: the same map, a format this editor does not know
with zipfile.ZipFile(SHARE_ZIP) as src, zipfile.ZipFile(NEWER_ZIP, 'w') as dst:
    for n in src.namelist():
        b = src.read(n)
        if n == 'rhmap.json':
            j = json.loads(b)
            j['format'], j['editor'] = 2, '9.9.0'
            b = json.dumps(j).encode()
        dst.writestr(n, b)

# ------------------------------------------------------------------------------------------ B takes it
B_MAP = SBD + '/maps/rhshare/rhshare.vmf'
ed = Ed(tag + 'b', args=[mate_vmf], extra_env=B_ENV)
try:
    ed.wait_loaded()
    check(packs(ed)['packs'] == [], 'B starts with an empty library of his own')
    b_own = own_texture(ed, own_b_png, [120, 256, 128], [0, 0])
    b_mine = mine(ed)
    b_own_vtf = f'{b_mine["dir"]}/materials/{b_own}.vtf'
    b_own_sha = sha(b_own_vtf)
    ed.drop(OLD_ZIP)
    idle(ed)
    old = [p for p in packs(ed)['packs'] if p['uid'] == a_mine['uid']]
    check(len(old) == 1 and old[0]['materials'] == 1, f'B has the older «Мои текстуры» of A: {old}')
    check(b_mine['uid'] != a_mine['uid'] and b_own.split('/')[0] != brick_mat.split('/')[0], f'own texture folders differ: B {b_own.split("/")[0]}, A {brick_mat.split("/")[0]}')
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'B saved his map')
    before = sorted((p['uid'], p['materials']) for p in packs(ed)['packs'])

    ed.drop(NEWER_ZIP)
    st = idle(ed)
    err = (st['last'] or {}).get('error') or ''
    check('более новой версией' in err and '9.9.0' in err, f'a newer editor\'s zip is refused in words: {err}')
    check(sorted((p['uid'], p['materials']) for p in packs(ed)['packs']) == before and not os.path.exists(SBD + '/maps'), 'and nothing was taken from it')
    ed.settle(8)
    ed.shot('3_newer_refused')

    ed.drop(SHARE_ZIP)
    idle(ed)
    wait(lambda: (ed.call(cmd='status').get('file') or '').replace('\\', '/').lower() == B_MAP.lower(), 'the map opened at B', 120)
    ed.wait_loaded()
    st = idle(ed)
    last = (st['last'] or {}).get('ok') or ''
    check('Карта «rhshare» получена' in last and 'дополнен' in last, f'B is told what came: {last}')
    lib = packs(ed)['packs']
    check(len([p for p in lib if p['uid'] == a_mine['uid']]) == 1, 'A\'s «Мои текстуры» stays one pack at B')
    am = next(p for p in lib if p['uid'] == a_mine['uid'])
    check(am['materials'] == 3 and am['name'] == 'Текстуры товарища', f'it gained the two textures it lacked: {am["name"]}, {am["materials"]}')
    check(sha(b_own_vtf) == b_own_sha and mine(ed)['uid'] == b_mine['uid'], 'B\'s own textures are as they were')
    check(any(p['name'] == PACK for p in lib), 'the addon pack is in B\'s library')
    check(packs(ed)['needs'] == [] and not packs(ed)['off'], 'the map lacks no pack')
    s = ed.assets(op='state')
    check(s['missing'] == [], f'nothing of the map is missing: {s["missing"]}')
    ed.settle(6)
    check(ed.rect('nogame:view') is None, 'no «Перечитать» line over the view: the map was read with everything')
    ed.assets(op='packs_window', open=False)
    ed.call(cmd='camera', pos=[256, 120, 128], ang=[0, 90])
    ed.settle(12)
    ed.shot('4_b_opened')
    ed.call(cmd='camera', pos=[60, 256, 200], ang=[35, 0])
    ed.settle(12)
    ed.shot('5_b_model')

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
    check(job.get('exit') == 0, f'B\'s draft build: exit {job.get("exit")} {job.get("error")}')
    ed.settle(6)
    ed.shot('6_b_built')
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhshare/rhshare.bsp'
    if os.path.isfile(bsp):
        check(bsp_static_props(bsp) == [CLEAT], f'the model is a static prop: {bsp_static_props(bsp)}')
        pak = bsp_pak_names(bsp)
        want = {CLEAT, 'models/rhshare/cleat.vvd', 'models/rhshare/cleat.dx90.vtx', 'models/rhshare/cleat.phy',
                'materials/models/rhshare/mooring_cleat001.vmt', 'materials/models/rhshare/mooring_cleat001.vtf'} | want_mine
        for rel in sorted(want):
            check(rel in pak and pak[rel] == a_files.get(rel), f'the BSP carries {rel} as A had it')
        td = bsp_texdata_names(bsp)
        check(brick_mat in td and gate_mat in td, f'compiled faces use A\'s textures: {sorted(x for x in td if "mytex" in x)}')
        check(not [n for n in pak if b_own.split('/')[0] in n], 'B\'s own textures the map does not use stay out')
    else:
        check(False, f'no BSP at {bsp}')

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'B saved the received map')
    sc = json.load(open(B_MAP[:-4] + '.packs.json', encoding='utf-8'))
    check({x['uid'] for x in sc['packs']} == {a_mine['uid'], next(p['uid'] for p in lib if p['name'] == PACK)}, f'B\'s note names the same packs: {[x["name"] for x in sc["packs"]]}')
finally:
    ed.stop()

ed = Ed(tag + 'r', args=[B_MAP], extra_env=B_ENV)
try:
    ed.wait_loaded()
    time.sleep(1)
    st = packs(ed)
    s = ed.assets(op='state')
    check(st['needs'] == [] and s['missing'] == [] and len(ed.call(cmd='list', model=CLEAT)['entities']) == 1, f'reopened at B: nothing lacking, the model there: {st["needs"]} {s["missing"]}')
    ed.call(cmd='camera', pos=[256, 120, 128], ang=[0, 90])
    ed.settle(12)
    ed.shot('7_b_reopened')
finally:
    ed.stop()
finish()
