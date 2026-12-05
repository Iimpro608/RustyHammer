"""A map that uses things of an addon only this computer has comes out of «Собрать» with those things inside it.

A sandbox addons folder (mounted in the project the way garrysmod/addons is) holds an unpacked addon with a wall
material — a patch that includes a material with a bump map, a detail texture and a mask — and a .gma package with
a model and its own materials. A new map gets a block of that wall, a block of a material of the game itself and
the model. «Собрать» → «Черновик» with «Положить в игру» (into a sandbox maps folder), then «Полная» the same
way; both by clicks. For each build the BSP's pak lump is read here: every addon file is there byte for byte, the
game's material is not, and the count the build reports is the count of addon files. The window says the draft is
a draft, and after the second install that players with the old copy must delete it. Then the addon is switched
off in the project — a friend's computer — and «Упаковать карту для отправки» reads the built map: nothing of the
addon is missing or left to put in. Texts of the build windows are checked not to be cut at the given UI scale.

Usage: newmap_addonpack.py [scale]   env: WF_TOOLSPP=none builds with the game's own compilers, else tools++.
Exits nonzero on any failure."""
import glob, io, os, re, shutil, struct, sys, time, zipfile, zlib

SB_OWN = os.environ.setdefault('WF_NM_SB', os.path.join(os.environ.get('TEMP', 'C:/Temp'), 'rh_addonpack'))
TOOLSPP = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows'
os.environ.setdefault('WF_TOOLSPP', TOOLSPP)
sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish, install_copy  # noqa: E402
import vpkread  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
game_tools = os.environ['WF_TOOLSPP'] == 'none'
tag = f'nap{int(scale * 100)}{"g" if game_tools else "p"}'
W = nmlib.W
ADDONS = W + '/rh_addons'
LOOSE = ADDONS + '/rh_addon'
GMA = ADDONS + '/rh_models.gma'
GMA_TITLE = 'RH test models'
INSTALL = W + '/game_maps'
for d in (nmlib.MAPS, W + '/lad', W + '/out', W + '/autosave', ADDONS, INSTALL):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
os.makedirs(INSTALL)
install_copy(os.environ.get('WF_EXE', nmlib.BUILT))

GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'
VPKS = glob.glob(GAME + '/garrysmod/*_dir.vpk') + glob.glob(GAME + '/sourceengine/*_dir.vpk')
_idx = {}


def from_game(rel):
    for v in VPKS:
        if v not in _idx:
            _idx[v] = vpkread.index(v)
        if rel.lower() in _idx[v]:
            return vpkread.read(v, _idx[v], rel)
    return None


def put(rel, data):
    p = f'{LOOSE}/{rel}'
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, 'wb').write(data if isinstance(data, bytes) else data.encode())
    return rel


def gma(path, title, files):
    """A .gma as gmad writes it: header, the entry list, the files back to back, a CRC."""
    b = bytearray(b'GMAD') + bytes([3]) + struct.pack('<QQ', 0, 0) + b'\0'
    b += title.encode() + b'\0' + b'test\0' + b'rh\0' + struct.pack('<i', 1)
    for i, (rel, data) in enumerate(files, 1):
        b += struct.pack('<I', i) + rel.encode() + b'\0' + struct.pack('<qI', len(data), zlib.crc32(data))
    b += struct.pack('<I', 0)
    for _, data in files:
        b += data
    b += struct.pack('<I', zlib.crc32(bytes(b)))
    open(path, 'wb').write(bytes(b))


def cstr(b, at):
    return b[at:b.index(b'\0', at)].decode('latin-1')


def make_addon():
    """{rel: bytes} of every file the map takes from the addons."""
    tile = from_game('materials/tile/tilefloor021a.vtf')
    other = from_game('materials/concrete/concretefloor001a.vtf') or tile
    out = {}
    out[put('materials/rh_pack/wall.vmt', '"LightmappedGeneric"\n{\n\t"$basetexture" "rh_pack/wall"\n\t"$bumpmap" "rh_pack/wall_normal"\n'
            '\t"$detail" "rh_pack/wall_detail"\n\t"$detailscale" "4"\n}\n')] = None
    out[put('materials/rh_pack/patch.vmt', '"Patch"\n{\n\t"include" "materials/rh_pack/wall.vmt"\n\t"insert"\n\t{\n'
            '\t\t"$envmap" "env_cubemap"\n\t\t"$envmapmask" "rh_pack/wall_mask"\n\t}\n}\n')] = None
    out[put('materials/rh_pack/wall.vtf', tile)] = None
    out[put('materials/rh_pack/wall_normal.vtf', other)] = None
    out[put('materials/rh_pack/wall_detail.vtf', other)] = None
    out[put('materials/rh_pack/wall_mask.vtf', tile)] = None
    for rel in list(out):
        out[rel] = open(f'{LOOSE}/{rel}', 'rb').read()
    # the package: the game's crate with its material folder renamed, so its materials are the package's alone
    mdl = bytearray(from_game('models/props_junk/wood_crate001a.mdl'))
    nt, ti, nc, ci = struct.unpack_from('<iiii', mdl, 204)
    texes = [cstr(mdl, ti + k * 64 + struct.unpack_from('<i', mdl, ti + k * 64)[0]) for k in range(nt)]
    pkg = []
    for k in range(nc):
        at = struct.unpack_from('<i', mdl, ci + k * 4)[0]
        old = cstr(mdl, at)
        sep = '\\' if '\\' in old else '/'
        new = ('models' + sep + ('rhpk' + 'z' * 64)[:len(old) - 8] + sep)
        assert len(new) == len(old), (old, new)
        mdl[at:at + len(old)] = new.encode()
        for t in texes:
            vmt = from_game(f'materials/{old.replace(chr(92), "/")}{t}.vmt')
            if vmt is None:
                continue
            base = re.search(rb'(?i)"?\$basetexture"?\s+"?([^"\s]+)', vmt)
            vtf = from_game(f'materials/{base.group(1).decode().replace(chr(92), "/")}.vtf') if base else None
            d = new.replace('\\', '/')
            pkg.append((f'materials/{d}{t}.vmt', f'"VertexLitGeneric"\n{{\n\t"$basetexture" "{d}{t}"\n}}\n'.encode()))
            if vtf:
                pkg.append((f'materials/{d}{t}.vtf', vtf))
    pkg.append(('models/rh_pack/crate.mdl', bytes(mdl)))
    for ext in ['vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy']:
        b = from_game(f'models/props_junk/wood_crate001a.{ext}')
        if b:
            pkg.append((f'models/rh_pack/crate.{ext}', b))
    gma(GMA, GMA_TITLE, pkg)
    for rel, data in pkg:
        out[rel] = data
    # the game and the pak look names up without case
    return {r.lower(): d for r, d in out.items()}


def pak(bsp):
    b = open(bsp, 'rb').read()
    o, n = struct.unpack_from('<ii', b, 8 + 40 * 16)
    z = zipfile.ZipFile(io.BytesIO(b[o:o + n]))
    return {i.filename.lower().replace('\\', '/'): z.read(i) for i in z.infolist()}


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


def fit(e, where, marks):
    """Texts cut or lying over each other inside the windows the marks belong to."""
    e.settle(4)
    u = e.ui()
    rs = u.get('rects') or {}
    boxes = [r for k, r in rs.items() if any(k.startswith(m) for m in marks)]
    if not boxes:
        return ['no window found']
    lo = [min(b[0] for b in boxes) - 40, min(b[1] for b in boxes) - 60, max(b[2] for b in boxes) + 40, max(b[3] for b in boxes) + 40]
    inside = lambda r: r and r[0] < lo[2] and lo[0] < r[2] and r[1] < lo[3] and lo[1] < r[3]
    t = u.get('texts') or {}
    bad = [f"cut: {c['text']!r}" for c in t.get('cut') or [] if inside(c.get('rect'))]
    bad += [f"overlap: {o['a']!r} / {o['b']!r}" for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    print(e.shot(f'fit_{where}'))
    return bad


def dialog_click(e, name):
    """At a large UI scale the build window's middle scrolls: the wheel brings the row up above the fixed bottom
    (the workshop row and «Собрать»), the way a person would, then it is clicked."""
    for _ in range(30):
        r, rs = e.wait_rect(name), e.rects()
        bottom = min(x[1] for x in [rs.get('build:ws_line'), rs.get('build:go')] if x)
        # the scrolled part ends a spacing and a rule above the fixed rows
        if r[3] <= bottom - 40 * scale and r[1] >= 0:
            break
        print(f'  scroll to {name}: {r} above {bottom}', flush=True)
        e.inp({'move': [(r[0] + r[2]) / 2, bottom - 40]}, {'wait': 2}, {'wheel': -2}, frames=6)
    print(f'  click {name}: {e.rect(name)}', flush=True)
    e.click(name)


def build(e, mode):
    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go', 30)
    dialog_click(e, f'build:mode:{mode}')
    check(e.call(cmd='compile', op='status').get('mode') == mode, f'{mode}: the mode is chosen')
    # the window keeps the tick from the last build
    if not e.call(cmd='compile', op='status').get('install'):
        dialog_click(e, 'build:install')
    check(e.call(cmd='compile', op='status').get('install') is True, f'{mode}: «Положить в игру» is ticked')
    bad = fit(e, f'dialog_{mode}', ['build:'])
    check(not bad, f'{mode}: the build window\'s texts fit at {scale}: {bad}')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 1500:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    e.settle(8)
    return job


want = make_addon()
print('addon files', len(want), sorted(want))
e = Ed(tag, scale=scale, size=os.environ.get('WF_WINDOW', '1280x800'), extra_env={'WF_INSTALL_DIR': INSTALL})
try:
    e.settle(10)
    e.call(cmd='new_map', name='addonpack', size='small', ground='grass', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='project', op='mount_add', kind='addons', path=ADDONS)
    e.call(cmd='project', op='apply')
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='brush', op='box', lo=[-128, 128, 0], hi=[128, 160, 128], material='RH_PACK/PATCH')
    e.call(cmd='brush', op='box', lo=[-128, -160, 0], hi=[128, -128, 128], material='TILE/TILEFLOOR021A')
    e.call(cmd='brush', op='clear')
    e.call(cmd='place', model='models/rh_pack/crate.mdl', pos=[0, 0, 0])
    e.call(cmd='select', clear=True)
    save(e)

    out_bsp = None
    for k, mode in enumerate(['draft', 'full']):
        job = build(e, mode)
        check(job and job['exit'] == 0, f'{mode}: builds: {job and job.get("exit")} {job and job.get("error")}')
        fin = (job or {}).get('finished') or {}
        out_bsp = fin.get('out') or out_bsp
        check(bool(fin.get('installed')), f'{mode}: put into the (sandbox) game: {fin.get("installed")}')
        a = ((job or {}).get('pak') or {}).get('addons') or {}
        print(mode, 'addons', {k2: a.get(k2) for k2 in ('files', 'bytes')}, [(f['title'], len(f['files'])) for f in a.get('from', [])])
        print(mode, 'left', a.get('left'))
        got = pak(out_bsp) if out_bsp and os.path.isfile(out_bsp) else {}
        lost = [r for r in want if got.get(r) != want[r]]
        check(not lost, f'{mode}: every addon file is in the map byte for byte: missing or different {lost}')
        check('materials/tile/tilefloor021a.vmt' not in got and 'materials/tile/tilefloor021a.vtf' not in got, f'{mode}: the game\'s own material is not packed')
        check(a.get('files') == len(want), f'{mode}: the build reports {a.get("files")} addon files, {len(want)} expected')
        titles = sorted(f['title'] for f in a.get('from', []))
        check(titles == sorted(['rh_addon', GMA_TITLE]), f'{mode}: by addon: {titles}')
        check(not [l for l in a.get('left') or [] if 'rh_pack' in l['rel'] or 'rhpk' in l['rel']], f'{mode}: nothing of the addon is left out')
        inst = os.path.join(INSTALL, 'addonpack.bsp')
        check(os.path.isfile(inst) and pak(inst).keys() >= want.keys(), f'{mode}: the copy in the game has them too')
        check(e.rect('job:addons') is not None, f'{mode}: the result says what came from addons')
        check((e.rect('job:draft') is not None) == (mode == 'draft'), f'{mode}: the draft line only for the draft')
        check((e.rect('job:stale') is not None) == (k == 1), f'{mode}: «delete the old copy» only when one was replaced: {fin.get("replaced")}')
        bad = fit(e, f'job_{mode}', ['job:'])
        check(not bad, f'{mode}: the result window\'s texts fit at {scale}: {bad}')
        if k == 0:
            e.click('job:addons:list', frames=8)
            bad = fit(e, 'job_list', ['job:'])
            check(not bad, f'the list by addon fits at {scale}: {bad}')
        e.click('job:close', frames=6)

    # a friend's computer: the addon is not there
    def mounts(v):
        if isinstance(v, dict):
            if isinstance(v.get('mounts'), list):
                return v['mounts']
            for x in v.values():
                if (m := mounts(x)) is not None:
                    return m
        return None
    ms = mounts(e.call(cmd='project', op='get')) or []
    idx = next(i for i, m in enumerate(ms) if 'rh_addons' in str(m).replace('\\\\', '/').replace('\\', '/'))
    e.call(cmd='project', op='mount_toggle', index=idx, on=False)
    e.call(cmd='project', op='apply')
    e.wait_loaded()
    no_tour(e)
    st = e.call(cmd='send_pack', op='open')
    e.settle(6)
    plan = st.get('plan') or {}
    ours = lambda r: 'rh_pack' in r or 'rhpk' in r
    check(not [i for i in plan.get('items', []) if ours(i['rel'])], f'without the addon nothing of it is left to put in: {[i["rel"] for i in plan.get("items", [])]}')
    check(not [m for m in plan.get('missing', []) if ours(m['rel'])], f'without the addon nothing of it is missing: {plan.get("missing")}')
    check(plan.get('packed', 0) >= len(want), f'the map holds them itself: packed {plan.get("packed")}')
    check(st.get('draft') is False, 'the full build is not called a draft')
    print(e.shot('friend'))
    e.call(cmd='send_pack', op='close')
finally:
    e.stop()
nmlib.other_disk_checks()
print('tools:', 'game' if game_tools else 'tools++', 'scale', scale)
finish()
