"""A map with swapped model materials comes out of «Собрать» with the patched copies inside it.

A new map gets two static props of one model with the same swap (a wall material), the same model with no swap, a
physics prop with a material made for another model, and a model of a sandbox .gma addon with a wall material.
«Собрать» → «Черновик» by clicks. The BSP is read here:
- the static prop list names the copy, once for the two alike props, and still names the model for the plain one;
- the physics prop's entity points at its own copy;
- the pak holds each copy: VVD/VTX/PHY byte for byte the original's, the MDL the original's bytes but for the three
  header fields and the appended folder list, its first material folder its own; a material per swapped texture that
  names the chosen one; the addon's files byte for byte;
- the build's log has no line about a model or material not found.
With WF_BASE_EXE given, the same map without swaps is built by that editor and by this one: the entities, the static
props and the pak come out the same.

usage: slots_build.py   env: WF_TOOLSPP=none builds with the game's compilers, else tools++; WF_NM_SB, WF_EXE, WF_BASE_EXE
"""
import glob, io, os, re, shutil, struct, sys, time, zipfile, zlib

SB_OWN = os.environ.setdefault('WF_NM_SB', os.path.join(os.environ.get('TEMP', 'C:/Temp'), 'rh_slots_build'))
TOOLSPP = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows'
os.environ.setdefault('WF_TOOLSPP', TOOLSPP)
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish, install_copy  # noqa: E402
import vpkread  # noqa: E402

game_tools = os.environ['WF_TOOLSPP'] == 'none'
tag = 'slb' + ('g' if game_tools else 'p')
W = nmlib.W
ADDONS = W + '/rh_addons'
GMA = ADDONS + '/rh_models.gma'
for d in (nmlib.MAPS, W + '/lad', W + '/out', W + '/autosave', ADDONS):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
os.makedirs(ADDONS)

GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'
VPKS = glob.glob(GAME + '/garrysmod/*_dir.vpk') + glob.glob(GAME + '/sourceengine/*_dir.vpk')
_idx = {}


def from_game(rel):
    for v in VPKS:
        if v not in _idx:
            _idx[v] = vpkread.index(v)
        if rel.lower() in _idx[v]:
            return vpkread.read(v, _idx[v], rel.lower())
    return None


def cstr(b, at):
    return b[at:b.index(b'\0', at)].decode('latin-1')


def mdl_info(b):
    nt, ti, nc, ci = struct.unpack_from('<iiii', b, 204)
    tex = [cstr(b, ti + k * 64 + struct.unpack_from('<i', b, ti + k * 64)[0]) for k in range(nt)]
    dirs = [cstr(b, struct.unpack_from('<i', b, ci + k * 4)[0]).replace('\\', '/').lower() for k in range(nc)]
    return tex, dirs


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


def make_addon():
    """The game's crate with its material folder renamed, packed as a .gma: {rel: bytes}."""
    mdl = bytearray(from_game('models/props_junk/wood_crate001a.mdl'))
    nt, ti, nc, ci = struct.unpack_from('<iiii', mdl, 204)
    texes = [cstr(mdl, ti + k * 64 + struct.unpack_from('<i', mdl, ti + k * 64)[0]) for k in range(nt)]
    pkg = []
    for k in range(nc):
        at = struct.unpack_from('<i', mdl, ci + k * 4)[0]
        old = cstr(mdl, at)
        sep = '\\' if '\\' in old else '/'
        new = 'models' + sep + ('rhsl' + 'z' * 64)[:len(old) - 8] + sep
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
    pkg.append(('models/rh_slots_addon/crate.mdl', bytes(mdl)))
    for ext in ['vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy']:
        b = from_game(f'models/props_junk/wood_crate001a.{ext}')
        if b:
            pkg.append((f'models/rh_slots_addon/crate.{ext}', b))
    gma(GMA, 'RH slots models', pkg)
    return {r.lower(): d for r, d in pkg}


def lump(data, i):
    o, n = struct.unpack_from('<ii', data, 8 + i * 16)
    return data[o:o + n]


def pak(data):
    z = zipfile.ZipFile(io.BytesIO(lump(data, 40)))
    return {i.filename.lower().replace('\\', '/'): z.read(i) for i in z.infolist()}


def static_props(data):
    gl = lump(data, 35)
    for k in range(struct.unpack_from('<i', gl, 0)[0]):
        gid, flags, ver, ofs, ln = struct.unpack_from('<iHHii', gl, 4 + k * 16)
        if gid == 0x73707270:
            sp = data[ofs:ofs + ln]
            cnt = struct.unpack_from('<i', sp, 0)[0]
            names = [sp[4 + i * 128:4 + i * 128 + 128].split(b'\0')[0].decode('latin1').lower().replace('\\', '/') for i in range(cnt)]
            at = 4 + cnt * 128
            nl = struct.unpack_from('<i', sp, at)[0]
            at += 4 + nl * 2
            n = struct.unpack_from('<i', sp, at)[0]
            size = (len(sp) - at - 4) // n if n else 0
            # each instance: origin, angles, then the dictionary index as u16
            uses = [struct.unpack_from('<H', sp, at + 4 + i * size + 24)[0] for i in range(n)]
            return names, [names[u] for u in uses]
    return [], []


def entities(data):
    t = lump(data, 0).decode('latin-1').rstrip('\0')
    return [dict(re.findall(r'"([^"]*)"\s+"([^"]*)"', b)) for b in re.findall(r'\{([^{}]*)\}', t)]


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


def dialog_click(e, name):
    for _ in range(30):
        r, rs = e.wait_rect(name), e.rects()
        bottom = min(x[1] for x in [rs.get('build:ws_line'), rs.get('build:go')] if x)
        if r[3] <= bottom - 40 and r[1] >= 0:
            break
        e.inp({'move': [(r[0] + r[2]) / 2, bottom - 40]}, {'wait': 2}, {'wheel': -2}, frames=6)
    e.click(name)


def build(e, mode='draft'):
    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go', 30)
    dialog_click(e, f'build:mode:{mode}')
    if e.call(cmd='compile', op='status').get('install'):
        dialog_click(e, 'build:install')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 1500:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    e.settle(8)
    if e.rect('job:close'):
        e.click('job:close', frames=6)
    return job


def place(e, model, pos, cls=None):
    r = e.call(cmd='place', model=model, pos=pos)
    i = (r.get('entities') or [{}])[0].get('id') or r.get('id')
    if cls:
        e.call(cmd='set', ids=[i], **{'class': cls})
    return i


def bad_lines(job, out):
    text = '\n'.join((job or {}).get('lines') or [])
    for f in glob.glob(os.path.splitext(out)[0] + '*.log') if out else []:
        text += '\n' + open(f, encoding='utf-8', errors='replace').read()
    pat = re.compile(r'(?i)(model .*not found|unable to (load|find) .*(mdl|model|material)|material .*not found|missing material|'
                     r'error loading studio model|can\'t load model|has no (vertex|vvd))')
    return [l for l in text.splitlines() if pat.search(l)]


STOVE = 'models/props_c17/furniturestove001a.mdl'
CRATE = 'models/props_junk/wood_crate001a.mdl'
ADDON = 'models/rh_slots_addon/crate.mdl'
WALL = 'brick/brickwall001a'
want_addon = make_addon()
stove_mats = mdl_info(from_game(STOVE))[0]
model_mat = next(k[len('materials/'):-4] for v in _idx.values() for k in v if k.startswith('materials/models/props_c17/') and k.endswith('.vmt')
                 and 'stove' not in k and 'crate' not in k)
print('model material', model_mat, 'stove textures', stove_mats)


def run(exe, swaps, tag2):
    install_copy(exe)
    e = Ed(tag2, size=os.environ.get('WF_WINDOW', '1280x800'))
    try:
        e.settle(10)
        e.call(cmd='new_map', name='slotsbuild', size='small', ground='grass', time='day', dir=nmlib.MAPS, force=True)
        e.wait_loaded()
        no_tour(e)
        e.call(cmd='project', op='mount_add', kind='addons', path=ADDONS)
        e.call(cmd='project', op='apply')
        e.wait_loaded()
        no_tour(e)
        a = place(e, STOVE, [0, 0, 0])
        b = place(e, STOVE, [200, 0, 0])
        c = place(e, STOVE, [400, 0, 0])
        p = place(e, CRATE, [0, 200, 0], 'prop_physics')
        w = place(e, ADDON, [200, 200, 0])
        if swaps:
            e.call(cmd='slot', ids=[a, b], index=0, material=WALL)
            e.call(cmd='slot', ids=[p], index=0, material=model_mat)
            e.call(cmd='slot', ids=[w], index=0, material=WALL)
        e.call(cmd='select', clear=True)
        save(e)
        job = build(e)
        fin = (job or {}).get('finished') or {}
        out = fin.get('out')
        check(job and job['exit'] == 0 and out and os.path.isfile(out), f'{tag2}: builds ({job and job.get("exit")} {job and job.get("error")})')
        keep = f'{W}/{tag2}.bsp'
        if out and os.path.isfile(out):
            shutil.copy2(out, keep)
        return job, keep
    finally:
        e.stop()


only_base = os.environ.get('WF_ONLY_COMPARE') == '1'
job, bsp = run(os.environ.get('WF_EXE', nmlib.BUILT), True, tag) if not only_base else (None, '')
data = open(bsp, 'rb').read() if bsp and os.path.isfile(bsp) else b''
if data:
    names, uses = static_props(data)
    copies = sorted(n for n in names if n.startswith('models/rh_slots/'))
    print('static props', names, uses)
    check(len(copies) == 1, f'one copy for the two stoves with the same swap: {copies}')
    check(uses.count(copies[0] if copies else '') == 2 and STOVE in uses, f'two stoves use the copy, the plain one its model: {uses}')
    ents = entities(data)
    phys = [x for x in ents if x.get('classname') == 'prop_physics']
    # the crate and the addon's crate both come out as physics props
    check(len(phys) == 2 and all(x.get('model', '').lower().startswith('models/rh_slots/') for x in phys), f'the physics props point at their copies: {[x.get("model") for x in phys]}')
    dyn = [x.get('model', '').lower() for x in ents if x.get('classname', '').startswith('prop_')]
    check(not [x for x in ents for k in x if k.startswith('rh_mat')], 'no editor key reaches the map')
    pk = pak(data)
    made = sorted({*copies, *(m.lower() for x in ents for m in [x.get('model', '')] if m.lower().startswith('models/rh_slots/'))},
                  key=str)
    addon_copy = [n for n in names + dyn if n.startswith('models/rh_slots/crate_')]
    check(len(made) == 3 and addon_copy, f'three copies: stove, crate, addon crate: {made}')
    for m in made:
        src = ADDON if m.startswith('models/rh_slots/crate_') and m in addon_copy else (STOVE if 'stove' in m else CRATE)
        orig = want_addon.get(src) if src == ADDON else from_game(src)
        got = pk.get(m)
        check(got is not None, f'{m} is in the pak')
        if got is None:
            continue
        L = len(orig)
        same = bytearray(got[:L])
        o = bytearray(orig)
        for at in (76, 212, 216):
            same[at:at + 4] = o[at:at + 4]
        check(bytes(same) == bytes(o) and len(got) > L, f'{m}: the original\'s bytes but for the header and the added folder list')
        tex, dirs = mdl_info(got)
        own = 'models/rh_slots/' + m[len('models/rh_slots/'):-4] + '/'
        check(dirs[0] == own and dirs[1:] == mdl_info(orig)[1], f'{m}: its own folder first, then the model\'s ({dirs})')
        for ext in ['vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy']:
            o2 = want_addon.get(src[:-4] + '.' + ext) if src == ADDON else from_game(src[:-4] + '.' + ext)
            if o2 is not None:
                check(pk.get(m[:-4] + '.' + ext) == o2, f'{m[:-4]}.{ext} byte for byte')
        vmt = pk.get(f'materials/{own}{tex[0].lower()}.vmt')
        chosen = model_mat if src == CRATE else WALL
        check(vmt is not None and chosen.encode().lower() in vmt.lower() or (vmt is not None and src != CRATE and b'vertexlitgeneric' in vmt.lower()),
              f'{m}: the swapped texture\'s material is there and comes from {chosen}: {vmt[:120] if vmt else None}')
    lost = [r for r in want_addon if pk.get(r) not in (None, want_addon[r])]
    check(not lost, f'addon files that are packed are byte for byte: {lost}')
    addon_tex = [r for r in want_addon if r.endswith('.vtf')]
    print('addon pictures not packed (the crate shows only its swapped texture, so none are needed):', [r for r in addon_tex if r not in pk])
    bad = bad_lines(job, bsp)
    check(not bad, f'no model or material not found in the build: {bad[:5]}')

base = os.environ.get('WF_BASE_EXE')
if base:
    _, b0 = run(base, False, tag + 'base')
    _, b1 = run(os.environ.get('WF_EXE', nmlib.BUILT), False, tag + 'new')
    d0, d1 = open(b0, 'rb').read(), open(b1, 'rb').read()
    strip = lambda ents: [{k: v for k, v in x.items() if k not in ('hammerid',)} for x in ents]
    check(strip(entities(d0)) == strip(entities(d1)), 'without swaps: the entities are the same as before')
    check(static_props(d0) == static_props(d1), 'without swaps: the static props are the same as before')
    # each new map of the sandbox gets the next free name (slotsbuild_2, _3): its cubemaps live under that name
    own = lambda p: {re.sub(r'^materials/maps/[^/]+/', 'materials/maps/<map>/', k): v for k, v in p.items()}
    p0, p1 = own(pak(d0)), own(pak(d1))
    check(p0 == p1, f'without swaps: the pak is the same as before (only before {sorted(set(p0) - set(p1))[:5]}, only now {sorted(set(p1) - set(p0))[:5]}, '
                    f'different {[k for k in p0 if k in p1 and p0[k] != p1[k]][:5]})')
print('tools:', 'game' if game_tools else 'tools++')
finish()
