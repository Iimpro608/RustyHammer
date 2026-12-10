"""Controlled diagnostic & regression fixture for asset dimensions (models/crates and brush textures).

Measures and compares three distinct layers without launching Garry's Mod:
  1. SOURCE: VMF keys (origin/angles/modelscale/uniformscale/uaxis/vaxis), .mdl header bbox
     (hull_min/max, view_bbmin/max), .phy hull bounds, active VTF header (w, h).
  2. RENDER MESH: editor VVD render bounds (`list` box, `drop op:shape` drawn vs hull), face
     active texture size & mapping (`face op:info`), plus Patch / 4x4 transform / WVT resolution
     and live class-change scale-key transition via `kv`.
  3. POST-COMPILE (draft BSP): LUMP_ENTITIES (`modelscale`), LUMP_GAME `sprp` (version, stride,
     static prop uniformscale when v11 or v10 drop warning), and LUMP_TEXDATA/LUMP_TEXINFO
     (compiled width/height and textureVecs -> in-world repeat distances).

Usage:
  python scripts/checks/asset_dimensions.py 1.0
  python scripts/checks/asset_dimensions.py 1.25
"""
import math, os, re, struct, subprocess, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'dims_{str(scale).replace(".", "")}'
install_copy()

CRATE = 'models/props_junk/wood_crate001a.mdl'
MAT_STOCK_A = 'DEV/DEV_MEASUREWALL01A'
MAT_STOCK_B = 'BRICK/BRICKWALL001A'
MAT_PAT_256 = 'RHDIMS/PAT_256'
MAT_PAT_1024 = 'RHDIMS/PAT_1024'
MAT_PAT_PATCH = 'RHDIMS/PAT_PATCH'
MAT_PAT_MAT4 = 'RHDIMS/PAT_MAT4'
MAT_PAT_WVT = 'RHDIMS/PAT_WVT'


def write_vtf_bgr888(path, w, h, tile_px, c0, c1):
    """Writes a minimal valid VTF 7.2 BGR888 (1 mip, NO_MIP|NO_LOD) with a crisp tile pattern."""
    hdr = bytearray(80)
    hdr[0:4] = b'VTF\x00'
    struct.pack_into('<III', hdr, 4, 7, 2, 80)
    struct.pack_into('<HH', hdr, 16, w, h)
    struct.pack_into('<IH', hdr, 20, 0x300, 1)  # NO_MIP | NO_LOD, 1 frame
    struct.pack_into('<fff', hdr, 32, 0.5, 0.5, 0.5)
    struct.pack_into('<fIB', hdr, 48, 1.0, 3, 1)  # bump=1.0, FMT_BGR888=3, mips=1
    struct.pack_into('<I', hdr, 57, 0xFFFFFFFF)  # no low-res thumbnail
    struct.pack_into('<H', hdr, 63, 1)  # depth=1
    b0, b1 = bytes((c0[2], c0[1], c0[0])), bytes((c1[2], c1[1], c1[0]))
    row_a = b''.join((b0 if (x // tile_px) % 2 == 0 else b1) for x in range(w))
    row_b = b''.join((b1 if (x // tile_px) % 2 == 0 else b0) for x in range(w))
    pixels = b''.join((row_a if (y // tile_px) % 2 == 0 else row_b) for y in range(h))
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'wb') as f:
        f.write(hdr)
        f.write(pixels)


def write_project_materials(map_dir):
    mdir = os.path.join(map_dir, 'content', 'materials', 'rhdims')
    os.makedirs(mdir, exist_ok=True)
    # 256x256 (repeat 64x64 at scale 0.25) and 1024x1024 (repeat 256x256 at scale 0.25)
    write_vtf_bgr888(os.path.join(mdir, 'pat_256.vtf'), 256, 256, 32, (220, 90, 60), (45, 45, 55))
    write_vtf_bgr888(os.path.join(mdir, 'pat_1024.vtf'), 1024, 1024, 128, (60, 175, 220), (35, 50, 65))
    open(os.path.join(mdir, 'pat_256.vmt'), 'w', encoding='utf-8').write(
        '"LightmappedGeneric"\n{\n\t"$basetexture" "rhdims/pat_256"\n}\n'
    )
    open(os.path.join(mdir, 'pat_1024.vmt'), 'w', encoding='utf-8').write(
        '"LightmappedGeneric"\n{\n\t"$basetexture" "rhdims/pat_1024"\n}\n'
    )
    # Base with >=dx90 override + Patch overriding $basetexture and $basetexturetransform
    open(os.path.join(mdir, 'pat_dx9_base.vmt'), 'w', encoding='utf-8').write(
        '"LightmappedGeneric"\n{\n\t"$basetexture" "rhdims/pat_256"\n'
        '\t">=dx90"\n\t{\n\t\t"$basetexture" "rhdims/pat_256"\n'
        '\t\t"$basetexturetransform" "center .5 .5 scale 1 1 rotate 0 translate 0 0"\n\t}\n}\n'
    )
    open(os.path.join(mdir, 'pat_patch.vmt'), 'w', encoding='utf-8').write(
        '"Patch"\n{\n\t"include" "rhdims/pat_dx9_base"\n\t"insert"\n\t{\n'
        '\t\t"$basetexture" "rhdims/pat_1024"\n'
        '\t\t"$basetexturetransform" "center .5 .5 scale 2 2 rotate 0 translate 0 0"\n\t}\n}\n'
    )
    open(os.path.join(mdir, 'pat_mat4.vmt'), 'w', encoding='utf-8').write(
        '"LightmappedGeneric"\n{\n\t"$basetexture" "rhdims/pat_1024"\n'
        '\t"$basetexturetransform" "[2 0 0 0 0 2 0 0 0 0 1 0 0 0 0 1]"\n}\n'
    )
    open(os.path.join(mdir, 'pat_wvt.vmt'), 'w', encoding='utf-8').write(
        '"WorldVertexTransition"\n{\n\t"$basetexture" "rhdims/pat_256"\n'
        '\t"$basetexture2" "rhdims/pat_1024"\n'
        '\t"$basetexturetransform2" "center .5 .5 scale 0.5 0.5 rotate 0 translate 0 0"\n}\n'
    )


def make_fixture_map():
    d = f'{MAPS}/rhdims'
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    t = 16
    solids = [
        # Closed room 768x512x256
        box(-t, -t, -t, 768 + t, 512 + t, 0, WALL, 2),
        box(-t, -t, 256, 768 + t, 512 + t, 256 + t, WALL, 3),
        box(-t, -t, 0, 0, 512 + t, 256, WALL, 4),
        box(768, -t, 0, 768 + t, 512 + t, 256, WALL, 5),
        box(0, -t, 0, 768, 0, 256, WALL, 6),
        box(0, 512, 0, 768, 512 + t, 256, WALL, 7),
        # Fixed-width reference brush (128 x 64 x 64) next to the two crates
        box(64, 64, 0, 192, 128, 64, MAT_STOCK_A, 20),
        # Texture comparison panels (each 128 wide x 16 thick x 128 tall, uaxis/vaxis scale 0.25)
        box(32, 432, 0, 160, 448, 128, MAT_STOCK_A, 21),
        box(176, 432, 0, 304, 448, 128, MAT_STOCK_B, 22),
        box(320, 432, 0, 448, 448, 128, MAT_PAT_256, 23),
        box(464, 432, 0, 592, 448, 128, MAT_PAT_1024, 24),
        box(608, 432, 0, 736, 448, 128, MAT_PAT_PATCH, 25),
        box(32, 368, 0, 160, 384, 128, MAT_PAT_MAT4, 26),
        box(176, 368, 0, 304, 384, 128, MAT_PAT_WVT, 27),
    ]
    extra = (
        f'entity\n{{\n\t"id" "301"\n\t"classname" "prop_physics"\n\t"model" "{CRATE}"\n'
        f'\t"origin" "256 96 20"\n\t"angles" "0 0 0"\n}}\n'
        f'entity\n{{\n\t"id" "302"\n\t"classname" "prop_physics"\n\t"model" "{CRATE}"\n'
        f'\t"origin" "352 96 30"\n\t"angles" "0 0 0"\n\t"modelscale" "1.5"\n}}\n'
        f'entity\n{{\n\t"id" "303"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n'
        f'\t"origin" "160 256 64"\n\t"angles" "0 0 0"\n}}\n'
        f'entity\n{{\n\t"id" "304"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n'
        f'\t"origin" "384 256 96"\n\t"angles" "0 0 0"\n\t"uniformscale" "1.5"\n}}\n'
        f'entity\n{{\n\t"id" "305"\n\t"classname" "prop_dynamic"\n\t"model" "{WALLM}"\n'
        f'\t"origin" "608 256 96"\n\t"angles" "0 0 0"\n\t"modelscale" "1.5"\n}}\n'
    )
    vmf = (
        'versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
        + ''.join(solids) + '}\n'
        'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "384 180 8"\n}\n'
        'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 245 230 600"\n\t"origin" "384 256 220"\n}\n'
        + extra
    )
    vmf_path = f'{d}/rhdims.vmf'
    open(vmf_path, 'w', newline='\r\n').write(vmf)
    json.dump({'format': 1, 'name': 'rhdims', 'game_content': True, 'mounts': [], 'output': 'out'},
              open(f'{d}/rhdims.rhproj', 'w'), indent=1)
    write_project_materials(d)
    return vmf_path


def run_inspect(flag, target):
    r = subprocess.run([EXE, flag, target], env=env(), capture_output=True, text=True, encoding='utf-8', errors='replace', timeout=60)
    print(f'--- {flag} {target} (rc={r.returncode}) ---', flush=True)
    print(r.stdout.strip(), flush=True)
    if r.stderr.strip():
        print('stderr:', r.stderr.strip(), flush=True)
    return r.stdout


def bsp_inspect_sprp(path):
    """Reads LUMP_GAME 'sprp' version, stride, and per-prop (model, origin, trailing_f32s)."""
    data = open(path, 'rb').read()
    gl = bsp_lump(data, 35)
    n = struct.unpack_from('<i', gl, 0)[0]
    for k in range(n):
        gid, flags, ver, ofs, ln = struct.unpack_from('<iHHii', gl, 4 + k * 16)
        if gid != 0x73707270:
            continue
        sp = data[ofs:ofs + ln]
        if flags & 1:
            import lzma
            actual = struct.unpack_from('<I', sp, 4)[0]
            hdr = sp[12:17] + struct.pack('<Q', actual) + sp[17:]
            sp = lzma.decompress(hdr)
        nd = struct.unpack_from('<i', sp, 0)[0]
        names = [sp[4 + i * 128:4 + (i + 1) * 128].split(b'\0')[0].decode('latin1').lower().replace('\\', '/') for i in range(nd)]
        p = 4 + nd * 128
        nl = struct.unpack_from('<i', sp, p)[0]
        p += 4 + nl * 2
        np = struct.unpack_from('<i', sp, p)[0]
        p += 4
        stride = (len(sp) - p) // np if np else 0
        props = []
        for j in range(np):
            r = sp[p + j * stride:p + (j + 1) * stride]
            origin = struct.unpack_from('<fff', r, 0)
            angles = struct.unpack_from('<fff', r, 12)
            ti = struct.unpack_from('<H', r, 24)[0]
            tail = {}
            for off in (68, 72, 76):
                if off + 4 <= stride:
                    tail[off] = round(struct.unpack_from('<f', r, off)[0], 4)
            props.append({'model': names[ti] if ti < len(names) else '', 'origin': [round(x, 2) for x in origin], 'angles': [round(x, 2) for x in angles], 'tail_f32': tail})
        return {'version': ver, 'stride': stride, 'count': np, 'props': props}
    return {'version': 0, 'stride': 0, 'count': 0, 'props': []}


def bsp_inspect_texrepeat(path):
    """Reads LUMP_TEXINFO (6) + LUMP_TEXDATA (2) -> compiled (w, h) and in-world repeat per material."""
    data = open(path, 'rb').read()
    td_raw = bsp_lump(data, 2)
    ti_raw = bsp_lump(data, 6)
    st_raw = bsp_lump(data, 43)
    tb_raw = bsp_lump(data, 44)
    # dtexdata_t = 32 bytes: vec3 reflectivity (12), nameStringTableID (4), width (4), height (4), view_width (4), view_height (4)
    texdata = []
    for o in range(0, len(td_raw), 32):
        sid, w, h, vw, vh = struct.unpack_from('<iiiii', td_raw, o + 12)
        so = struct.unpack_from('<i', tb_raw, sid * 4)[0]
        end = st_raw.index(b'\0', so)
        name = st_raw[so:end].decode('latin1').lower().replace('\\', '/')
        texdata.append((name, w, h, vw, vh))
    # texinfo_t = 72 bytes: textureVecs[2][4] (32), lightmapVecs[2][4] (32), flags (4), texdata (4)
    out = {}
    for o in range(0, len(ti_raw), 72):
        svec = struct.unpack_from('<ffff', ti_raw, o)
        tvec = struct.unpack_from('<ffff', ti_raw, o + 16)
        td_idx = struct.unpack_from('<i', ti_raw, o + 68)[0]
        if 0 <= td_idx < len(texdata):
            name, w, h, vw, vh = texdata[td_idx]
            slen = math.sqrt(svec[0] ** 2 + svec[1] ** 2 + svec[2] ** 2)
            tlen = math.sqrt(tvec[0] ** 2 + tvec[1] ** 2 + tvec[2] ** 2)
            rep_u = (w / slen) if slen > 1e-6 else 0.0
            rep_v = (h / tlen) if tlen > 1e-6 else 0.0
            out.setdefault(name, {'w': w, 'h': h, 'view_w': vw, 'view_h': vh, 'repeat_u': round(rep_u, 2), 'repeat_v': round(rep_v, 2)})
    return out


def bsp_inspect_entities(path):
    data = open(path, 'rb').read()
    txt = bsp_lump(data, 0).decode('latin1', errors='replace')
    ents = []
    for blk in re.findall(r'\{([^}]*)\}', txt, re.S):
        kv = dict(re.findall(r'"([^"]+)"\s+"([^"]*)"', blk))
        if kv:
            ents.append(kv)
    return ents


def parse_vmt_tokens(text):
    """Tokenizes a Valve VMT string into quoted/unquoted tokens and '{' / '}' braces."""
    if text.startswith('\ufeff'):
        text = text[1:]
    toks = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c in ' \t\r\n':
            i += 1
        elif c == '/' and i + 1 < n and text[i + 1] == '/':
            j = text.find('\n', i + 2)
            i = n if j == -1 else j + 1
        elif c in '{}':
            toks.append(c)
            i += 1
        elif c == '"':
            j = text.find('"', i + 1)
            if j == -1:
                toks.append(text[i + 1:])
                break
            toks.append(text[i + 1:j])
            i = j + 1
        else:
            j = i
            while j < n and text[j] not in ' \t\r\n{}"':
                if text[j] == '/' and j + 1 < n and text[j + 1] == '/':
                    break
                j += 1
            toks.append(text[i:j])
            i = j
    return toks


def parse_vmt(text):
    """Returns (root_shader_lower, items) where items is a list of (key_lower, str | sub_items)."""
    toks = parse_vmt_tokens(text)
    if len(toks) < 2 or toks[1] != '{':
        return None, []
    shader = toks[0].lower()

    def parse_block(idx):
        items = []
        while idx < len(toks):
            t = toks[idx]
            if t == '}':
                return items, idx + 1
            if idx + 1 >= len(toks):
                break
            nxt = toks[idx + 1]
            if nxt == '{':
                sub, idx = parse_block(idx + 2)
                items.append((t.lower(), sub))
            else:
                items.append((t.lower(), nxt))
                idx += 2
        return items, idx

    body, _ = parse_block(2)
    return shader, body


def norm_vmt_ref(s):
    s = s.strip().replace('\\', '/').lower().lstrip('/')
    if s.startswith('materials/'):
        s = s[len('materials/'):]
    if s.endswith('.vmt'):
        s = s[:-4]
    return s


def norm_tex_ref(s):
    s = s.strip().replace('\\', '/').lower().lstrip('/')
    if s.startswith('materials/'):
        s = s[len('materials/'):]
    if s.endswith('.vtf'):
        s = s[:-4]
    return s


def collect_vmt_values(items, key):
    vals = []
    for k, v in items:
        if isinstance(v, list):
            vals.extend(collect_vmt_values(v, key))
        elif k == key:
            vals.append(v)
    return vals


def bsp_pak_files(path):
    data = open(path, 'rb').read()
    pak_raw = bsp_lump(data, 40)
    if not pak_raw:
        return {}
    import io, zipfile
    with zipfile.ZipFile(io.BytesIO(pak_raw)) as z:
        return {n.replace('\\', '/').lower(): z.read(n) for n in z.namelist()}


def validate_wvt_patch(pak, orig_mat, alias_mat, expected_basetex):
    """Validates that `alias_mat` has a real VBSP-generated patch VMT in the BSP pakfile for `orig_mat`."""
    vmt_key = f'materials/{alias_mat}.vmt'
    raw = pak.get(vmt_key)
    if raw is None:
        return False, f'missing pak VMT {vmt_key}'
    text = raw.decode('utf-8', errors='replace')
    shader, body = parse_vmt(text)
    if shader is None:
        return False, f'unparseable pak VMT {vmt_key}: {text[:160]!r}'
    includes = [norm_vmt_ref(v) for k, v in body if k == 'include' and isinstance(v, str)]
    basetexs = [norm_tex_ref(v) for v in collect_vmt_values(body, '$basetexture')]
    xforms = collect_vmt_values(body, '$basetexturetransform')
    if includes:
        if shader not in ('patch', 'lightmappedgeneric'):
            return False, f'unexpected shader {shader!r} in {vmt_key}'
        if includes != [orig_mat]:
            return False, f'pak VMT {vmt_key} include={includes} != [{orig_mat}]'
        if basetexs and any(b != expected_basetex for b in basetexs):
            return False, f'pak VMT {vmt_key} overrides $basetexture={basetexs} != {expected_basetex}'
        if xforms:
            return False, f'pak VMT {vmt_key} unexpectedly sets $basetexturetransform={xforms}'
        return True, f'pak VMT {vmt_key} shader={shader} include={includes[0]}'
    if shader == 'lightmappedgeneric' and basetexs and all(b == expected_basetex for b in basetexs) and not xforms:
        return True, f'pak VMT {vmt_key} shader={shader} $basetexture={basetexs[0]}'
    return False, f'pak VMT {vmt_key} not equivalent to {orig_mat}: shader={shader} includes={includes} basetexs={basetexs}'


def box_ext(bb):
    return [round(bb[1][k] - bb[0][k], 3) for k in range(3)]


# 1. SOURCE vs RENDER MESH CLI inspection
run_inspect('--inspect-model', CRATE)
run_inspect('--inspect-material', MAT_STOCK_A)
run_inspect('--inspect-material', MAT_STOCK_B)

vmf = make_fixture_map()
bsp = W + '/out/rhdims/rhdims.bsp'


def measure_scene(ed):
    ents = {e['id']: e for e in ed.call(cmd='list')['entities']}
    e301, e302 = ents[301], ents[302]
    e303, e304, e305 = ents[303], ents[304], ents[305]
    ext301, ext302 = box_ext(e301['box']), box_ext(e302['box'])
    ext303, ext304 = box_ext(e303['box']), box_ext(e304['box'])
    print(f'[RENDER MESH] crate 1.0 (301) ext={ext301} | crate 1.5 (302) ext={ext302} scale={e302.get("scale")}', flush=True)
    print(f'[RENDER MESH] wall  1.0 (303) ext={ext303} | wall  1.5 (304) ext={ext304} scale={e304.get("scale")}', flush=True)
    for k in range(3):
        ratio_c = ext302[k] / max(ext301[k], 1e-4)
        ratio_w = ext304[k] / max(ext303[k], 1e-4)
        check(abs(ratio_c - 1.5) < 0.02, f'crate render mesh axis {k} ratio 1.5: got {ratio_c:.4f} ({ext301[k]} vs {ext302[k]})')
        check(abs(ratio_w - 1.5) < 0.02, f'wall render mesh axis {k} ratio 1.5: got {ratio_w:.4f} ({ext303[k]} vs {ext304[k]})')

    # Compare .phy hull vs drawn VVD mesh for wood_crate001a.mdl
    shape = ed.call(cmd='drop', op='shape', ent=301)
    print(f'[SOURCE PHY vs RENDER VVD] crate 301: {shape}', flush=True)
    check(shape.get('hull') is not None and shape.get('drawn') is not None, f'crate has both phy hull and drawn mesh: {shape}')
    if shape.get('hull') and shape.get('drawn'):
        he = [shape['hull']['hi'][k] - shape['hull']['lo'][k] for k in range(3)]
        de = [shape['drawn']['hi'][k] - shape['drawn']['lo'][k] for k in range(3)]
        print(f'[PHY vs VVD EXTENTS (Bevy inches)] hull={[round(x, 2) for x in he]} drawn={[round(x, 2) for x in de]}', flush=True)
        for k in range(3):
            check(abs(he[k] - de[k]) < 4.0, f'crate phy hull vs VVD drawn axis {k} within 4u: hull={he[k]:.2f} drawn={de[k]:.2f}')

    # Measure active texture sizes & uaxis/vaxis on the test panels
    panels = {}
    for bid, expected_mat in [(20, MAT_STOCK_A), (21, MAT_STOCK_A), (22, MAT_STOCK_B), (23, MAT_PAT_256), (24, MAT_PAT_1024), (25, MAT_PAT_PATCH), (26, MAT_PAT_MAT4), (27, MAT_PAT_WVT)]:
        ed.call(cmd='face', op='select', brush=bid, side=5)
        info = ed.call(cmd='face', op='info')
        sz = info['size']
        sc = info['map']['scale'] if info.get('map') else [0.25, 0.25]
        rep = [round(sz[0] * sc[0], 2), round(sz[1] * sc[1], 2)]
        panels[expected_mat.lower()] = {'size': sz, 'scale': sc, 'repeat': rep}
        print(f'[RENDER FACE] brush {bid} ({info.get("material")}): active_vtf={sz} scale={sc} world_repeat={rep}', flush=True)
    ed.call(cmd='face', op='clear')

    check(panels[MAT_PAT_256.lower()]['size'] == [256, 256], f'pat_256 size is 256x256: {panels[MAT_PAT_256.lower()]}')
    check(panels[MAT_PAT_256.lower()]['repeat'] == [64.0, 64.0], f'pat_256 repeat at 0.25 is 64x64: {panels[MAT_PAT_256.lower()]}')
    check(panels[MAT_PAT_1024.lower()]['size'] == [1024, 1024], f'pat_1024 size is 1024x1024: {panels[MAT_PAT_1024.lower()]}')
    check(panels[MAT_PAT_1024.lower()]['repeat'] == [256.0, 256.0], f'pat_1024 repeat at 0.25 is 256x256: {panels[MAT_PAT_1024.lower()]}')
    # Patch over >=dx90 base (pat_256) inserting pat_1024 MUST report active VTF 1024x1024 (not 256 or 512 fallback!)
    check(panels[MAT_PAT_PATCH.lower()]['size'] == [1024, 1024], f'Patch over >=dx90 resolves active VTF 1024x1024: {panels[MAT_PAT_PATCH.lower()]}')
    # WVT uses $basetexture (256x256) for brush texdata UV normalization (matches Source Engine)
    check(panels[MAT_PAT_WVT.lower()]['size'] == [256, 256], f'WVT uses $basetexture 256x256: {panels[MAT_PAT_WVT.lower()]}')
    return {'ext301': ext301, 'ext302': ext302, 'ext303': ext303, 'ext304': ext304, 'panels': panels}


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    m1 = measure_scene(ed)

    # Regression: changing classname via `kv` MUST preserve scale by migrating modelscale <-> uniformscale
    ed.call(cmd='set', ids=[305], kv={'classname': 'prop_static'})
    e305_s = [e for e in ed.call(cmd='list')['entities'] if e['id'] == 305][0]
    check(e305_s['class'] == 'prop_static' and abs((e305_s.get('scale') or 0) - 1.5) < 1e-3,
          f'kv classname prop_dynamic->prop_static keeps scale 1.5: {e305_s}')
    ed.call(cmd='set', ids=[305], kv={'classname': 'prop_dynamic'})
    e305_d = [e for e in ed.call(cmd='list')['entities'] if e['id'] == 305][0]
    check(e305_d['class'] == 'prop_dynamic' and abs((e305_d.get('scale') or 0) - 1.5) < 1e-3,
          f'kv classname prop_static->prop_dynamic keeps scale 1.5: {e305_d}')

    # Visual shots (100% / 125%) of crates vs 128u reference brush, and texture panels
    ed.call(cmd='camera', pos=[220, 240, 88], ang=[12, -90])
    ed.settle(6)
    ed.shot('1_crates_vs_brush')
    ed.call(cmd='camera', pos=[384, 180, 72], ang=[4, 90])
    ed.settle(6)
    ed.shot('2_texture_panels')

    # Save and verify VMF on disk preserves exact keys without stale scale keys
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    saved_ents = {int(e['keys']['id']): e for e in ents_of(open(vmf, encoding='utf-8').read()) if 'id' in e['keys']}
    check(saved_ents[302]['keys'].get('modelscale') == '1.5' and 'uniformscale' not in saved_ents[302]['keys'],
          f'VMF 302 keeps modelscale=1.5 only: {saved_ents[302]["keys"]}')
    check(saved_ents[304]['keys'].get('uniformscale') == '1.5' and 'modelscale' not in saved_ents[304]['keys'],
          f'VMF 304 keeps uniformscale=1.5 only: {saved_ents[304]["keys"]}')
    check(saved_ents[305]['keys'].get('modelscale') == '1.5' and 'uniformscale' not in saved_ents[305]['keys'],
          f'VMF 305 after kv round-trip has modelscale=1.5 only: {saved_ents[305]["keys"]}')

    # Draft BSP compile (no live game launched)
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    ed.settle(4)
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('error'):
            break
        time.sleep(2)
    check(s.get('exit') == 0, f'draft build finished: exit {s.get("exit")} {s.get("error")}')
finally:
    ed.stop()

# 2. REOPEN verification
ed2 = Ed(tag + '_reopen', args=[vmf], scale=scale)
try:
    ed2.wait_loaded()
    m2 = measure_scene(ed2)
    check(m2['ext301'] == m1['ext301'] and m2['ext302'] == m1['ext302'], f'crate render boxes match after reopen: {m1} vs {m2}')
    check(m2['ext303'] == m1['ext303'] and m2['ext304'] == m1['ext304'], f'wall render boxes match after reopen: {m1} vs {m2}')
    check(m2['panels'] == m1['panels'], f'texture panel sizes/repeats match after reopen: {m1["panels"]} vs {m2["panels"]}')
finally:
    ed2.stop()

# 3. POST-COMPILE (draft BSP) verification
check(os.path.isfile(bsp), f'draft BSP exists: {bsp}')
if os.path.isfile(bsp):
    sprp = bsp_inspect_sprp(bsp)
    print(f'[POST-COMPILE BSP sprp] {sprp}', flush=True)
    check(sprp['count'] == 2, f'BSP sprp holds the two prop_static walls (not physics crates): {sprp}')
    if sprp['version'] < 11:
        print(f'[POST-COMPILE WARNING] sprp version={sprp["version"]} stride={sprp["stride"]}: static prop uniformscale=1.5 omitted in sprp v{sprp["version"]}!', flush=True)

    bsp_ents = bsp_inspect_entities(bsp)
    crates_bsp = [e for e in bsp_ents if e.get('model', '').lower().replace('\\', '/') == CRATE]
    print(f'[POST-COMPILE BSP entities] crates={crates_bsp}', flush=True)
    check(len(crates_bsp) == 2, f'BSP entities hold both prop_physics crates: {crates_bsp}')
    scales_bsp = sorted(float(e.get('modelscale', '1')) for e in crates_bsp)
    check(scales_bsp == [1.0, 1.5], f'BSP crate modelscale values are [1.0, 1.5]: {scales_bsp}')

    texrep = bsp_inspect_texrepeat(bsp)
    pak = bsp_pak_files(bsp)
    print(f'[POST-COMPILE BSP texdata/texinfo] {texrep}', flush=True)
    wvt_exact_alias = {
        MAT_PAT_WVT.lower(): (f'maps/rhdims/{MAT_PAT_WVT.lower()}_wvt_patch', 'rhdims/pat_256'),
    }
    for mat in (MAT_STOCK_A, MAT_STOCK_B, MAT_PAT_256, MAT_PAT_1024, MAT_PAT_PATCH, MAT_PAT_MAT4, MAT_PAT_WVT):
        k = mat.lower()
        bsp_k = k
        if bsp_k not in texrep and k in wvt_exact_alias:
            alias, expected_base = wvt_exact_alias[k]
            if alias in texrep:
                ok_patch, patch_detail = validate_wvt_patch(pak, k, alias, expected_base)
                print(f'[POST-COMPILE WVT PATCH] {k} -> {alias}: {patch_detail}', flush=True)
                check(ok_patch, f'BSP WVT patch {alias} is a valid VBSP patch for {k}: {patch_detail}')
                if ok_patch:
                    bsp_k = alias
        check(bsp_k in texrep, f'BSP texdata has {k} (resolved {bsp_k}): keys={sorted(texrep.keys())}')
        if bsp_k in texrep:
            ed_sz = m1['panels'][k]['size']
            bsp_sz = [texrep[bsp_k]['w'], texrep[bsp_k]['h']]
            ed_rep = m1['panels'][k]['repeat']
            bsp_rep = [texrep[bsp_k]['repeat_u'], texrep[bsp_k]['repeat_v']]
            print(f'[COMPARE {k} -> {bsp_k}] editor_size={ed_sz} vs bsp_size={bsp_sz} | editor_repeat={ed_rep} vs bsp_repeat={bsp_rep}', flush=True)
            check(bsp_sz == ed_sz, f'{k} editor vs BSP texdata size matches: editor={ed_sz} bsp={bsp_sz} ({bsp_k})')
            check(abs(ed_rep[0] - bsp_rep[0]) < 0.5 and abs(ed_rep[1] - bsp_rep[1]) < 0.5,
                  f'{k} editor vs BSP repeat matches: editor={ed_rep} bsp={bsp_rep} ({bsp_k})')

finish()
