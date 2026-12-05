"""What the editor shows, the build puts into the map: models from places the game's own compilers cannot read.

A sandbox addons folder (mounted the way garrysmod/addons is) holds a .gma «RH Руины» with a real static model under
an author's mixed-case path, and a model of which only the .mdl is there. A VPK of «another game» mounted in the
project holds one more. The models are put in hand and placed by clicks in the view (the first one found by the
catalogue's search, as a person would). Before any build «Проблемы» names the incomplete one — which file is
missing and which addon it is from — and none of the others. «Собрать» → «Черновик» by clicks; then the result
is read here: no «Нет модели» for the whole models, the BSP's static prop list names them, the pak lump holds the
.mdl and its parts byte for byte, vbsp's log has no «error loading studio model» for them, and the incomplete one is
said with its missing file.

Usage: newmap_modelfind.py [scale]   env: WF_TOOLSPP=none builds with the game's own compilers, else tools++.
Exits nonzero on any failure."""
import glob, io, os, shutil, struct, sys, time, zipfile, zlib

SB_OWN = os.environ.setdefault('WF_NM_SB', os.path.join(os.environ.get('TEMP', 'C:/Temp'), 'rh_modelfind'))
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
os.environ.setdefault('WF_TOOLSPP', TOOLSPP)
sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish, install_copy  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
game_tools = os.environ['WF_TOOLSPP'] == 'none'
tag = f'nmf{int(scale * 100)}{"g" if game_tools else "p"}'
W = nmlib.W
ADDONS = W + '/rh_addons'
GMA = ADDONS + '/rh_ruins.gma'
GMA_TITLE = 'RH Руины'
OTHER = W + '/other_game'
VPK = OTHER + '/rh_other_dir.vpk'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'
WORKSHOP = 'C:/Program Files (x86)/Steam/steamapps/workshop/content/4000'
for d in (nmlib.MAPS, W + '/lad', W + '/out', W + '/autosave', ADDONS, OTHER):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
os.makedirs(ADDONS)
install_copy(os.environ.get('WF_EXE', nmlib.BUILT))

PARTS = ['mdl', 'vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy']


def gma_files(path):
    """{name: bytes} of a .gma, read only."""
    f = open(path, 'rb')
    assert f.read(4) == b'GMAD'
    v = f.read(1)[0]
    f.read(16)

    def cs():
        b = bytearray()
        while (c := f.read(1)) != b'\0':
            b += c
        return b.decode('utf-8', 'replace')
    if v > 1:
        while cs():
            pass
    cs(), cs(), cs(), f.read(4)
    names = []
    while struct.unpack('<I', f.read(4))[0]:
        n = cs()
        size = struct.unpack('<q', f.read(8))[0]
        f.read(4)
        names.append((n, size))
    return names, f


def statue():
    """A real static model of a workshop package on this machine: {part: bytes}."""
    want = 'models/aoc_architecture/statue_crusader01.'
    for g in sorted(glob.glob(GAME + '/garrysmod/cache/workshop/*.gma') + glob.glob(WORKSHOP + '/*/*.gma')):
        names, f = gma_files(g)
        if not any(n.lower() == want + 'mdl' for n, _ in names):
            continue
        out = {}
        for n, size in names:
            b = f.read(size)
            if n.lower().startswith(want) and n.lower()[len(want):] in PARTS:
                out[n.lower()[len(want):]] = b
        return out
    return None


def gma(path, title, files):
    b = bytearray(b'GMAD') + bytes([3]) + struct.pack('<QQ', 0, 0) + b'\0'
    b += title.encode() + b'\0' + b'test\0' + b'rh\0' + struct.pack('<i', 1)
    for i, (rel, data) in enumerate(files, 1):
        b += struct.pack('<I', i) + rel.encode() + b'\0' + struct.pack('<qI', len(data), zlib.crc32(data))
    b += struct.pack('<I', 0)
    for _, data in files:
        b += data
    b += struct.pack('<I', zlib.crc32(bytes(b)))
    open(path, 'wb').write(bytes(b))


def vpk(path, files):
    """A VPK v1: the tree in the _dir file, the bytes in archive _000 beside it."""
    by = {}
    for rel, data in files:
        d, name = rel.rsplit('/', 1)
        stem, ext = name.rsplit('.', 1)
        by.setdefault(ext, {}).setdefault(d, []).append((stem, data))
    t, arc = bytearray(), bytearray()
    for ext, dirs in sorted(by.items()):
        t += ext.encode() + b'\0'
        for d, stems in sorted(dirs.items()):
            t += d.encode() + b'\0'
            for stem, data in stems:
                t += stem.encode() + b'\0' + struct.pack('<IHHIIH', zlib.crc32(data), 0, 0, len(arc), len(data), 0xffff)
                arc += data
            t += b'\0'
        t += b'\0'
    t += b'\0'
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, 'wb').write(struct.pack('<III', 0x55aa1234, 1, len(t)) + bytes(t))
    open(path.replace('_dir.vpk', '_000.vpk'), 'wb').write(bytes(arc))


def sprp(bsp):
    """The static prop dictionary of a BSP (game lump 35, 'sprp')."""
    b = open(bsp, 'rb').read()
    ofs, _ = struct.unpack_from('<ii', b, 8 + 35 * 16)
    for k in range(struct.unpack_from('<i', b, ofs)[0]):
        gid, _, _, go, _ = struct.unpack_from('<iHHii', b, ofs + 4 + k * 16)
        if gid == 0x73707270:
            n = struct.unpack_from('<i', b, go)[0]
            return [b[go + 4 + j * 128:go + 4 + (j + 1) * 128].split(b'\0')[0].decode().lower().replace('\\', '/') for j in range(n)]
    return []


def pak(bsp):
    b = open(bsp, 'rb').read()
    o, n = struct.unpack_from('<ii', b, 8 + 40 * 16)
    z = zipfile.ZipFile(io.BytesIO(b[o:o + n]))
    return {i.filename.lower().replace('\\', '/'): z.read(i) for i in z.infolist()}


src = statue()
if not src:
    print('not run: the workshop model models/aoc_architecture/statue_crusader01.mdl is not on this machine')
    sys.exit(2)
# the author's mixed case, as in «models/OptinvFallout/...»
IN_GMA = 'Models/RH_Find/Cordon_OldBuilding_03'
IN_VPK = 'models/rh_find/other/barrel_static'
BROKEN = 'models/rh_find/broken_door'
files = [(f'{IN_GMA}.{p}', d) for p, d in src.items()] + [(f'{BROKEN}.mdl', src['mdl'])]
gma(GMA, GMA_TITLE, files)
vpk(VPK, [(f'{IN_VPK}.{p}', d) for p, d in src.items()])
want = {f'{IN_GMA.lower()}.{p}': d for p, d in src.items()}
want.update({f'{IN_VPK}.{p}': d for p, d in src.items()})
GOOD = [IN_GMA.lower() + '.mdl', IN_VPK + '.mdl']
print('parts', sorted(src), 'tools', 'game' if game_tools else 'tools++')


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


def props(e):
    return [x for x in e.call(cmd='list').get('entities', []) if (x.get('model') or '').endswith('.mdl')]


def view_point(e, dx):
    u = e.ui()
    v = u['view_rect']
    p = [(v[0] + v[2]) / 2 + dx, (v[1] + v[3]) / 2 + 40]
    # at 1.5 the light switch floats over the middle of the small view: the ground above it is clicked instead
    s = (u.get('rects') or {}).get('daylight:switch')
    if s and s[0] - 8 <= p[0] <= s[2] + 8 and s[1] - 8 <= p[1] <= s[3] + 8:
        p[1] = s[1] - 40
    return p


def click_place(e, model, dx):
    """The model in hand, then a click on the ground; the new thing is waited for by the map's state."""
    before = len(props(e))
    e.inp({'move': view_point(e, dx)}, {'wait': 6}, {'click': 'left'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 8 and len(props(e)) == before:
        e.settle(4)
    e.key('Escape', frames=4)
    got = [p for p in props(e) if p['model'] == model]
    check(len(got) == 1, f'{model} is placed by a click: {[(p["class"], p["model"]) for p in got]}')
    return got


def by_search(e, model):
    """The catalogue's search finds the model by its name and a click takes it in hand."""
    t0 = time.time()
    while time.time() - t0 < 300 and not (e.call(cmd='status').get('catalog') or {}).get('ready'):
        time.sleep(1)
    e.key('Escape', frames=3)
    e.click('group:things', frames=6)
    e.click('tool:Поставить', frames=6)
    try:
        e.wait_rect('browser:sources', 60)
    except RuntimeError:
        return False
    stem = model.rsplit('/', 1)[-1][:-4]
    e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': stem}, frames=20)
    t0 = time.time()
    while time.time() - t0 < 15 and not e.rect('model:0'):
        e.settle(6)
    if not e.rect('model:0'):
        return False
    r = e.rect('model:0')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=8)
    t = e.ui().get('tool')
    return isinstance(t, str) and model in t.lower()


e = Ed(tag, scale=scale, size=os.environ.get('WF_WINDOW', '1280x800'))
try:
    e.settle(10)
    e.call(cmd='new_map', name='modelfind', size='small', ground='grass', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='project', op='mount_add', kind='addons', path=ADDONS)
    e.call(cmd='project', op='mount_add', kind='vpk', path=VPK)
    e.call(cmd='project', op='apply')
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='camera', pos=[0, -900, 500], ang=[30, 90])
    e.settle(20)

    found = by_search(e, GOOD[0])
    check(found, f'the catalogue\'s search finds {GOOD[0]} and a click takes it in hand')
    if not found:
        e.call(cmd='tool', name='place', model=GOOD[0])
        e.settle(6)
    click_place(e, GOOD[0], -160)
    e.call(cmd='tool', name='place', model=GOOD[1])
    e.settle(6)
    click_place(e, GOOD[1], 0)
    # a model the view cannot draw is not offered in hand; it comes with a map made elsewhere
    save(e)
    vmf = e.app()['map'].replace('\\', '/')
    e.call(cmd='app', op='close', force=True)
    e.settle(4)
    t = open(vmf, encoding='utf-8', newline='').read()
    nl = '\r\n' if '\r\n' in t else '\n'
    ent = nl.join(['entity', '{', '\t"id" "990001"', '\t"classname" "prop_static"', f'\t"model" "{BROKEN}.mdl"', '\t"origin" "160 0 0"', '\t"angles" "0 0 0"', '}', ''])
    i = t.index('cameras' + nl)
    open(vmf, 'w', encoding='utf-8', newline='').write(t[:i] + ent + t[i:])
    e.call(cmd='app', op='open', path=vmf, force=True)
    e.wait_loaded()
    no_tour(e)
    classes = {p['model']: p['class'] for p in props(e)}
    check(all(classes.get(m) == 'prop_static' for m in GOOD), f'the whole models stand as prop_static: {classes}')
    e.settle(30)
    print(e.shot('placed'))

    # before any build: «Проблемы» names the incomplete model and only it
    v = e.ui()['view_rect']
    e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 10 and not (e.ui().get('windows') or {}).get('problems'):
        e.settle(4)
    e.settle(20)
    r = e.call(cmd='problems')
    no_model = [(p.get('kind'), p.get('detail')) for p in r.get('items') or [] if p.get('kind') == 'no_model']
    check(no_model == [('no_model', f'нет файла broken_door.vvd, модель из дополнения «{GMA_TITLE}»')], f'«Проблемы» names only the incomplete model, its file and its addon: {no_model}')
    print(e.shot('problems'))
    e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=6)
    save(e)

    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go', 30)
    e.click('build:mode:draft', frames=4)
    check(e.call(cmd='compile', op='status').get('mode') == 'draft', 'the draft is chosen')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 1500:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    e.settle(8)
    print(e.shot('built'))
    check(job and job['exit'] == 0, f'builds: {job and job.get("exit")} {job and job.get("error")}')
    notes = (job or {}).get('notes') or []
    print('notes', notes)
    fin = (job or {}).get('finished') or {}
    bsp = fin.get('out')
    lost = [n for n in notes if 'Нет модели' in n]
    check(not lost, f'no «Нет модели» in the result: {lost}')
    # vbsp++ drops such a model without a word; the game's vbsp names it
    if game_tools:
        check(any('broken_door' in n and 'нет файла broken_door.vvd' in n and GMA_TITLE in n for n in notes), 'the incomplete model is said with its missing file and its addon')
    if bsp and os.path.isfile(bsp):
        sp = sprp(bsp)
        print('static props', sp)
        check(all(m in sp for m in GOOD), f'the BSP\'s static props name every whole model: {sp}')
        got = pak(bsp)
        diff = [r for r in want if got.get(r) != want[r]]
        check(not diff, f'the pak holds each .mdl and its parts byte for byte: missing or different {diff}')
        log = os.path.join(os.path.dirname(bsp), 'modelfind.vbsp.log')
        text = open(log, encoding='utf-8', errors='replace').read().lower() if os.path.isfile(log) else ''
        check(bool(text), f'vbsp\'s log is beside the map: {log}')
        dropped = lambda l: 'studio model' in l or 'bad geometry' in l or 'model not found' in l
        bad = [l for l in text.splitlines() if dropped(l) and any(m in l for m in GOOD)]
        check(not bad, f'vbsp loaded every whole model: {bad}')
        check(not [m for m in sp if 'broken_door' in m], 'the incomplete model is not in the BSP')
        if game_tools:
            check(any('broken_door' in l for l in text.splitlines() if dropped(l)), 'the game\'s vbsp names the incomplete one')
    else:
        check(False, f'a BSP: {bsp}')
finally:
    e.stop()
nmlib.other_disk_checks()
print('tools:', 'game' if game_tools else 'tools++', 'scale', scale)
finish()
