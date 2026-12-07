"""Viewport relief and shine check: six coplanar wall blocks in a 3x2 grid lit at a grazing angle by
light_environment — stock LightmappedGeneric with $bumpmap, stock plain material, synthetic directional normal
map (left stripe leans toward light, right away, DirectX green), and three split-half shine mask fixtures
($normalmapalphaenvmapmask, separate $envmapmask, and inverted LightmappedGeneric $basealphaenvmapmask).
Toggles `material_relief` through the control port, waits by editor state, checks `material_info`, and compares
the on/off/on2 window shots inside each block's screen region.

    python -I scripts/checks/view_normal.py   (WF_EXE, RH_ASSETS_SB, WF_SCALE, RH_LAYOUT=full)"""
import json, math, os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa

scale = float(os.environ.get('WF_SCALE') or 1.0)
tag = f'vn{int(scale * 100)}{"f" if not SIMPLE else "s"}'
install_copy()
for d in ('/out', '/autosave', '/maps', '/lad'):
    shutil.rmtree(W + d, ignore_errors=True)
os.makedirs(MAPS, exist_ok=True)


# ------------------------------------------------------------------------------------------ VPK material discovery

BUMP_CANDIDATES = [
    'brick/brickwall001a',
    'brick/brickwall003a',
    'concrete/concretefloor001a',
    'tile/tilefloor001a',
    'metal/metalwall001a',
    'stone/stonewall006a',
    'brick/brickwall005a',
    'brick/brickwall014a',
    'brick/brickwall026b',
    'concrete/concretewall001a',
    'stone/stonewall005a',
]

PLAIN_CANDIDATES = [
    'dev/dev_measuregeneric01',
    'dev/dev_measuregeneric01b',
    'dev/dev_measurewall01a',
    'dev/dev_measurewall01b',
    'dev/reflectivity_50',
    'dev/reflectivity_30',
    'concrete/concretewall011a',
    'plaster/plasterwall001a',
]


def open_vpks():
    out = []
    gmod_root = os.path.dirname(HL2)
    paths = [
        f'{HL2}/hl2_misc_dir.vpk',
        f'{HL2}/hl2_textures_dir.vpk',
        f'{gmod_root}/garrysmod/garrysmod_dir.vpk',
    ]
    for p in paths:
        if os.path.isfile(p):
            out.append(Vpk(p))
    return out


def vpk_read(vpks, rel):
    key = rel.replace('\\', '/').lstrip('/').lower()
    for v in vpks:
        if key in v.files:
            return v.read(key)
    return None


def vpk_exists(vpks, rel):
    key = rel.replace('\\', '/').lstrip('/').lower()
    return any(key in v.files for v in vpks)


def tokenize_vmt(text):
    text = re.sub(r'//[^\r\n]*', '', text)
    return [m.group(1) if m.group(1) is not None else m.group(0)
            for m in re.finditer(r'"([^"]*)"|[{}]|[^\s{}"]+', text)]


def parse_block(toks, i):
    items = []
    while i < len(toks):
        t = toks[i]
        if t == '}':
            return items, i + 1
        i += 1
        if i >= len(toks):
            break
        if toks[i] == '{':
            sub, i = parse_block(toks, i + 1)
            items.append((t.lower(), sub))
        else:
            items.append((t.lower(), toks[i]))
            i += 1
    return items, i


def load_vmt(vpks, mat_name, depth=0):
    if depth > 6:
        return None, {}
    path = mat_name.replace('\\', '/').lstrip('/').lower()
    if not path.startswith('materials/'):
        path = 'materials/' + path
    if not path.endswith('.vmt'):
        path += '.vmt'
    raw = vpk_read(vpks, path)
    if raw is None:
        return None, {}
    toks = tokenize_vmt(raw.decode('latin1', errors='replace'))
    if len(toks) < 2 or toks[1] != '{':
        return None, {}
    shader = toks[0].lower()
    items, _ = parse_block(toks, 2)
    if shader == 'patch':
        inc = next((v for k, v in items if k == 'include' and isinstance(v, str)), None)
        if not inc:
            return None, {}
        shader, params = load_vmt(vpks, inc, depth + 1)
        if shader is None:
            return None, {}
        for k, v in items:
            if k in ('insert', 'replace') and isinstance(v, list):
                for pk, pv in v:
                    if isinstance(pv, str) and (k == 'insert' or pk in params):
                        params[pk] = pv
        return shader, params
    params = {}
    for k, v in items:
        if isinstance(v, str):
            params[k] = v
        elif isinstance(v, list) and k in ('>=dx90', '>=dx90_20b', 'dx95', '>=dx95'):
            for sk, sv in v:
                if isinstance(sv, str):
                    params[sk] = sv
    return shader, params


def is_true(val):
    if val is None:
        return False
    s = val.strip().lower()
    if s in ('1', 'true'):
        return True
    try:
        return float(s) != 0.0
    except ValueError:
        return False


def vtf_rel(name):
    p = name.replace('\\', '/').lstrip('/').lower()
    if not p.startswith('materials/'):
        p = 'materials/' + p
    if not p.endswith('.vtf'):
        p += '.vtf'
    return p


def pick_materials(vpks):
    bump_mat = None
    bump_vtf = None
    for cand in BUMP_CANDIDATES:
        shader, params = load_vmt(vpks, cand)
        if shader != 'lightmappedgeneric':
            continue
        if is_true(params.get('$ssbump')):
            continue
        b = (params.get('$bumpmap') or params.get('$normalmap') or '').strip()
        if not b:
            continue
        bv = vtf_rel(b)
        if vpk_exists(vpks, bv):
            bump_mat, bump_vtf = cand, bv
            break

    plain_mat = None
    for cand in PLAIN_CANDIDATES:
        shader, params = load_vmt(vpks, cand)
        if shader != 'lightmappedgeneric':
            continue
        if (params.get('$bumpmap') or params.get('$normalmap') or '').strip():
            continue
        if (params.get('$envmap') or '').strip():
            continue
        base = (params.get('$basetexture') or '').strip()
        if base and vpk_exists(vpks, vtf_rel(base)):
            plain_mat = cand
            break

    return bump_mat, bump_vtf, plain_mat


# ------------------------------------------------------------------------------------------ geometry and image diff

DIR_MAT = 'vn_test/dir_check'
SHINE_MAT = 'vn_test/shine_check'
ENVMASK_MAT = 'vn_test/envmask_check'
BASEALPHA_MAT = 'vn_test/basealpha_check'


def write_rgba_vtf(path, w, h, pixels, flags=0x2000):
    """Writes a 1-mip uncompressed RGBA8888 VTF 7.2 file (80-byte header + pixel data)."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    hdr = bytearray(80)
    hdr[0:4] = b'VTF\x00'
    struct.pack_into('<III', hdr, 4, 7, 2, 80)
    struct.pack_into('<HHIH', hdr, 16, w, h, flags, 1)
    struct.pack_into('<fff', hdr, 32, 0.5, 0.5, 0.5)
    struct.pack_into('<fI', hdr, 48, 1.0, 0)  # bumpmap_scale=1.0, format=0 (RGBA8888)
    hdr[56] = 1  # mip count
    struct.pack_into('<I', hdr, 57, 0xFFFFFFFF)  # no low-res thumbnail
    struct.pack_into('<H', hdr, 63, 1)  # depth = 1
    with open(path, 'wb') as f:
        f.write(hdr)
        f.write(pixels)


def resolve_sandbox_pack_dir():
    """Resolves the own-textures pack folder and fails immediately if it lies outside the sandbox."""
    sb_raw = os.environ.get('RH_ASSETS_SB') or W
    sb_abs = os.path.normcase(os.path.realpath(os.path.abspath(sb_raw)))
    packs_root = os.environ.get('WF_LIBRARY') or (W + '/packs')
    packs_abs = os.path.realpath(os.path.abspath(packs_root))
    pack_dir = os.path.join(packs_abs, 'my_textures')
    pack_cmp = os.path.normcase(os.path.realpath(pack_dir))
    inside = False
    try:
        inside = os.path.commonpath([sb_abs, pack_cmp]) == sb_abs and pack_cmp != sb_abs
    except ValueError:
        inside = False
    if not inside:
        check(
            False,
            f'fixture pack folder is outside RH_ASSETS_SB sandbox: {pack_dir} not inside {sb_raw} '
            f'(check WF_LIBRARY / RH_ASSETS_SB)',
        )
        finish()
    return packs_abs, pack_dir


def setup_fixture_materials():
    """Creates synthetic relief and shine-mask materials inside the sandbox own-textures pack."""
    packs_root, pack_dir = resolve_sandbox_pack_dir()
    os.makedirs(pack_dir, exist_ok=True)
    manifest_path = os.path.join(pack_dir, 'pack.json')
    manifest = {}
    if os.path.isfile(manifest_path):
        try:
            manifest = json.load(open(manifest_path, encoding='utf-8'))
        except Exception:
            manifest = {}
    manifest.setdefault('name', 'Мои текстуры')
    manifest.setdefault('uid', 'my_textures')
    manifest['on'] = True
    json.dump(manifest, open(manifest_path, 'w', encoding='utf-8'), ensure_ascii=False, indent=2)

    mat_dir = os.path.join(pack_dir, 'materials', 'vn_test')
    os.makedirs(mat_dir, exist_ok=True)
    flat_grey = bytes([128, 128, 128, 255]) * (64 * 64)

    # 1. Directional normal map on flat grey: left half leans left (-X) & slightly up (DirectX G < 128) toward
    #    the light_environment from the left/above; right half leans right (+X) & slightly down (DirectX G > 128).
    write_rgba_vtf(os.path.join(mat_dir, 'dir_check.vtf'), 64, 64, flat_grey, flags=0x2000)
    dir_norm = bytearray()
    for _y in range(64):
        for x in range(64):
            dir_norm.extend((32, 96, 205, 255) if x < 32 else (223, 159, 205, 255))
    write_rgba_vtf(os.path.join(mat_dir, 'dir_check_n.vtf'), 64, 64, bytes(dir_norm), flags=0x2080)
    open(os.path.join(mat_dir, 'dir_check.vmt'), 'w', encoding='utf-8', newline='\n').write(
        '"LightmappedGeneric"\n'
        '{\n'
        '\t"$basetexture" "vn_test/dir_check"\n'
        '\t"$bumpmap" "vn_test/dir_check_n"\n'
        '}\n'
    )

    # 2. Bump-alpha shine mask: flat normal, alpha 255 on left half (shiny) and 0 on right half (matte).
    write_rgba_vtf(os.path.join(mat_dir, 'shine_check.vtf'), 64, 64, flat_grey, flags=0x2000)
    shine_norm = bytearray()
    for _y in range(64):
        for x in range(64):
            shine_norm.extend((128, 128, 255, 255 if x < 32 else 0))
    write_rgba_vtf(os.path.join(mat_dir, 'shine_check_n.vtf'), 64, 64, bytes(shine_norm), flags=0x2080)
    open(os.path.join(mat_dir, 'shine_check.vmt'), 'w', encoding='utf-8', newline='\n').write(
        '"LightmappedGeneric"\n'
        '{\n'
        '\t"$basetexture" "vn_test/shine_check"\n'
        '\t"$bumpmap" "vn_test/shine_check_n"\n'
        '\t"$normalmapalphaenvmapmask" "1"\n'
        '\t"$envmap" "env_cubemap"\n'
        '\t"$envmaptint" "[1 1 1]"\n'
        '}\n'
    )

    # 3. Separate $envmapmask: white on left half (shiny), black on right half (matte).
    write_rgba_vtf(os.path.join(mat_dir, 'envmask_check.vtf'), 64, 64, flat_grey, flags=0x2000)
    env_mask = bytearray()
    for _y in range(64):
        for x in range(64):
            env_mask.extend((255, 255, 255, 255) if x < 32 else (0, 0, 0, 255))
    write_rgba_vtf(os.path.join(mat_dir, 'envmask_check_m.vtf'), 64, 64, bytes(env_mask), flags=0x2000)
    open(os.path.join(mat_dir, 'envmask_check.vmt'), 'w', encoding='utf-8', newline='\n').write(
        '"LightmappedGeneric"\n'
        '{\n'
        '\t"$basetexture" "vn_test/envmask_check"\n'
        '\t"$envmap" "env_cubemap"\n'
        '\t"$envmapmask" "vn_test/envmask_check_m"\n'
        '\t"$envmaptint" "[1 1 1]"\n'
        '}\n'
    )

    # 4. LightmappedGeneric $basealphaenvmapmask (inverted: 1 - alpha): alpha 0 on left half (shiny), 255 on right (matte).
    ba_px = bytearray()
    for _y in range(64):
        for x in range(64):
            ba_px.extend((128, 128, 128, 0 if x < 32 else 255))
    write_rgba_vtf(os.path.join(mat_dir, 'basealpha_check.vtf'), 64, 64, bytes(ba_px), flags=0x2000)
    open(os.path.join(mat_dir, 'basealpha_check.vmt'), 'w', encoding='utf-8', newline='\n').write(
        '"LightmappedGeneric"\n'
        '{\n'
        '\t"$basetexture" "vn_test/basealpha_check"\n'
        '\t"$envmap" "env_cubemap"\n'
        '\t"$basealphaenvmapmask" "1"\n'
        '\t"$envmaptint" "[1 1 1]"\n'
        '}\n'
    )

    return packs_root


def stretched_box(x1, y1, z1, x2, y2, z2, mat, sid):
    """Creates a box whose front face (y = y1) maps a 64-px texture once across x1..x2 (u = 0..1)."""
    solid = box(x1, y1, z1, x2, y2, z2, mat, sid)
    scale = (x2 - x1) / 64.0
    shift = -x1 / scale
    front_marker = f'"id" "{sid * 10 + 5}"\n'
    idx = solid.index(front_marker)
    return solid[:idx] + solid[idx:].replace(
        '"uaxis" "[1 0 0 0] 0.25"',
        f'"uaxis" "[1 0 0 {shift:g}] {scale:g}"',
        1,
    )


def make_test_map(name, bump_mat, plain_mat):
    d = f'{MAPS}/{name}'
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    solids = [
        # Floor
        box(-600, -300, -16, 600, 512, 0, plain_mat, 2),
        # Bottom row (z = 0..132), coplanar front faces at y = 256:
        box(-270, 256, 0, -78, 320, 132, bump_mat, 3),
        box(-48, 256, 0, 144, 320, 132, plain_mat, 4),
        stretched_box(174, 256, 0, 366, 320, 132, DIR_MAT, 5),
        # Top row (z = 156..288), coplanar front faces at y = 256:
        stretched_box(-270, 256, 156, -78, 320, 288, SHINE_MAT, 6),
        stretched_box(-48, 256, 156, 144, 320, 288, ENVMASK_MAT, 7),
        stretched_box(174, 256, 156, 366, 320, 288, BASEALPHA_MAT, 8),
    ]
    vmf = (
        'versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
        + ''.join(solids) + '}\n'
        'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 90 0"\n\t"origin" "0 0 8"\n}\n'
        # Uniform grazing directional light from left/front/above across all coplanar blocks
        'entity\n{\n\t"id" "101"\n\t"classname" "light_environment"\n\t"angles" "0 20 0"\n\t"pitch" "-20"\n'
        '\t"_light" "255 245 230 420"\n\t"_ambient" "180 190 210 180"\n\t"origin" "0 0 320"\n}\n'
    )
    path = f'{d}/{name}.vmf'
    open(path, 'w', newline='\r\n').write(vmf)
    json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'},
              open(f'{d}/{name}.rhproj', 'w'), indent=1)
    return path


def project(pt, cam_pos, pitch_deg, yaw_deg, fov_deg, win_w, win_h):
    p = math.radians(pitch_deg)
    y = math.radians(yaw_deg)
    f = (math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p))
    r = (math.sin(y), -math.cos(y), 0.0)
    u = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])
    q = (pt[0] - cam_pos[0], pt[1] - cam_pos[1], pt[2] - cam_pos[2])
    z = q[0] * f[0] + q[1] * f[1] + q[2] * f[2]
    x = q[0] * r[0] + q[1] * r[1] + q[2] * r[2]
    yv = q[0] * u[0] + q[1] * u[1] + q[2] * u[2]
    ty = math.tan(math.radians(fov_deg) / 2.0)
    tx = ty * win_w / max(win_h, 1.0)
    ndc_x = x / (z * tx)
    ndc_y = yv / (z * ty)
    return (ndc_x + 1.0) * 0.5 * win_w, (1.0 - ndc_y) * 0.5 * win_h, z


def face_screen_rect(x0, x1, y_plane, z0, z1, cam_pos, ang, fov, win_w, win_h, view_rect):
    """Conservative axis-aligned box strictly inside a vertical wall face's screen projection and `view_rect`."""
    corners = [
        project((x0, y_plane, z0), cam_pos, ang[0], ang[1], fov, win_w, win_h),
        project((x1, y_plane, z0), cam_pos, ang[0], ang[1], fov, win_w, win_h),
        project((x0, y_plane, z1), cam_pos, ang[0], ang[1], fov, win_w, win_h),
        project((x1, y_plane, z1), cam_pos, ang[0], ang[1], fov, win_w, win_h),
    ]
    assert all(c[2] > 10.0 for c in corners), f'face behind camera: {corners}'
    # Inner rectangle of the perspective quad: inner x bounds and inner y bounds
    left = max(corners[0][0], corners[2][0])
    right = min(corners[1][0], corners[3][0])
    top = max(corners[2][1], corners[3][1])
    bot = min(corners[0][1], corners[1][1])
    # Clamp inside the unobstructed middle of the 3D view (avoiding top mode bar and bottom key hints)
    vx0, vy0, vx1, vy1 = view_rect
    vh = vy1 - vy0
    left = max(left, vx0 + 16)
    right = min(right, vx1 - 16)
    top = max(top, vy0 + vh * 0.16)
    bot = min(bot, vy1 - vh * 0.22)
    return (left, top, right, bot)


def mad_rgb(p_a, p_b, logical_box, win_w, win_h):
    """Mean absolute RGB difference per channel between two PNGs inside a logical-pixel rectangle."""
    wa, bppa, la = png_lines(p_a)
    wb, bppb, lb = png_lines(p_b)
    assert (wa, len(la)) == (wb, len(lb)), f'shot size mismatch: {(wa, len(la))} vs {(wb, len(lb))}'
    ha = len(la)
    sx, sy = wa / max(win_w, 1.0), ha / max(win_h, 1.0)
    x0 = max(0, int(round(logical_box[0] * sx)))
    y0 = max(0, int(round(logical_box[1] * sy)))
    x1 = min(wa, int(round(logical_box[2] * sx)))
    y1 = min(ha, int(round(logical_box[3] * sy)))
    total, n = 0.0, 0
    for y in range(y0, y1):
        ra, rb = la[y], lb[y]
        for x in range(x0, x1):
            oa, ob = x * bppa, x * bppb
            total += abs(ra[oa] - rb[ob]) + abs(ra[oa + 1] - rb[ob + 1]) + abs(ra[oa + 2] - rb[ob + 2])
            n += 3
    return total / max(n, 1), (x1 - x0) * (y1 - y0)


def rect_mean_rgb(path, logical_box, win_w, win_h):
    """Mean RGB colour inside a logical-pixel rectangle of a PNG."""
    w, bpp, lines = png_lines(path)
    h = len(lines)
    sx, sy = w / max(win_w, 1.0), h / max(win_h, 1.0)
    x0 = max(0, int(round(logical_box[0] * sx)))
    y0 = max(0, int(round(logical_box[1] * sy)))
    x1 = min(w, int(round(logical_box[2] * sx)))
    y1 = min(h, int(round(logical_box[3] * sy)))
    sr = sg = sb = 0.0
    n = 0
    for y in range(y0, y1):
        r = lines[y]
        for x in range(x0, x1):
            o = x * bpp
            sr += r[o]
            sg += r[o + 1]
            sb += r[o + 2]
            n += 1
    n = max(n, 1)
    return (sr / n, sg / n, sb / n)


def fmt_rgb(c):
    return f'({c[0]:.1f}, {c[1]:.1f}, {c[2]:.1f})'


def luma(c):
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def until(what, pred, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.15)
    check(False, f'timed out: {what}')
    return None


def wait_settled(ed, what, expected_relief=None, timeout=60):
    """Waits until relief reload, light work and exposure adaptation have all settled."""
    ed.settle(6)
    t0 = time.time()
    last, same = None, 0
    settled = False
    last_st = {}
    while time.time() - t0 < timeout:
        # Exposure adapts only while frames are drawn: step a few frames before polling status.
        ed.settle(6)
        st = ed.call(cmd='status')
        last_st = st
        relief_ok = expected_relief is None or st.get('material_relief') is expected_relief
        relief_busy = bool(st.get('material_relief_busy'))
        l = st.get('light') or {}
        if not relief_ok or relief_busy or l.get('busy'):
            last, same = None, 0
            time.sleep(0.5)
            continue
        if 'exposure' not in l or l.get('exposure') is None:
            # A build or view mode without exposure in status: give the light time.
            time.sleep(4)
            settled = True
            break
        exp = round(l.get('exposure') or 0, 3)
        # One equal pair can fall inside a redraw that has not reached the exposure yet: wait for 1.5 s
        # of the same value with nothing busy.
        same = same + 1 if exp == last else 0
        if same >= 3 and time.time() - t0 >= 1.0:
            settled = True
            break
        last = exp
        time.sleep(0.5)
    l = last_st.get('light') or {}
    check(
        settled,
        f'view settled ({what}): relief={last_st.get("material_relief")}, '
        f'relief_busy={last_st.get("material_relief_busy")}, '
        f'light_busy={l.get("busy")}, exposure={l.get("exposure")}',
    )
    if settled:
        ed.settle(10)
        time.sleep(0.5)
    return ed.call(cmd='status')


# ------------------------------------------------------------------------------------------ run check

vpks = open_vpks()
check(len(vpks) > 0, f'game VPKs opened: {len(vpks)}')
bump_mat, bump_vtf, plain_mat = pick_materials(vpks)
check(bool(bump_mat), f'stock bump material picked: {bump_mat} ({bump_vtf})')
check(bool(plain_mat), f'stock plain material picked: {plain_mat}')
if not bump_mat or not plain_mat:
    finish()

packs_root = setup_fixture_materials()
vmf = make_test_map('viewnormal', bump_mat, plain_mat)
ed = Ed(tag, args=[vmf], extra_env={'WF_LIBRARY': packs_root}, scale=scale)
try:
    st = ed.wait_loaded()
    wait_settled(ed, 'after map open')

    # Ensure starting state has relief enabled
    cur_set = ed.call(cmd='settings')['settings']
    if not cur_set.get('material_relief', True):
        ed.call(cmd='settings', set={'material_relief': True})
        wait_settled(ed, 'after initial relief enable', expected_relief=True)

    # Switch to fast game light so light_environment illuminates all coplanar blocks uniformly at a grazing angle
    ed.call(cmd='run', name='view.lit_game')
    until('fast game light active', lambda: 'быстро' in ((ed.call(cmd='status').get('light') or {}).get('mode') or '').lower(), 15)
    wait_settled(ed, 'after fast light switch', expected_relief=True)

    # Position camera at an oblique grazing angle so all six blocks sit inside view_rect
    st = ed.call(cmd='status')
    cv = st['camera_view']
    win_w, win_h = cv['size']
    fov = cv['fov'] or 62.0
    v = ed.view()
    cam_pos = [-460.0, -180.0, 148.0]
    target = [-10.0, 256.0, 144.0]
    dx, dy, dz = target[0] - cam_pos[0], target[1] - cam_pos[1], target[2] - cam_pos[2]
    base_yaw = math.degrees(math.atan2(dy, dx))
    base_pitch = math.degrees(math.atan2(-dz, math.hypot(dx, dy)))
    # Shift yaw slightly so midpoint lands at the centre of view_rect instead of full window centre
    vcx = (v[0] + v[2]) * 0.5
    ndc_shift = (vcx / max(win_w, 1.0)) * 2.0 - 1.0
    tx = math.tan(math.radians(fov) / 2.0) * win_w / max(win_h, 1.0)
    yaw = base_yaw + math.degrees(math.atan(ndc_shift * tx))
    ang = [base_pitch, yaw]

    ed.call(cmd='camera', pos=cam_pos, ang=ang)
    ed.settle(15)

    # Move pointer to the corner of the view so no hover highlight sits on any block
    ed.inp({'move': [v[0] + 6, v[1] + 6]}, frames=6)
    st_on = wait_settled(ed, 'before shot on', expected_relief=True)

    # Check material info via control port with setting ON
    check(st_on.get('material_relief') is True, f'status reports material_relief=True: {st_on.get("material_relief")}')
    mi_bump_on = ed.call(cmd='face', op='material_info', material=bump_mat)
    mi_plain_on = ed.call(cmd='face', op='material_info', material=plain_mat)
    mi_dir_on = ed.call(cmd='face', op='material_info', material=DIR_MAT)
    mi_shine_on = ed.call(cmd='face', op='material_info', material=SHINE_MAT)
    mi_env_on = ed.call(cmd='face', op='material_info', material=ENVMASK_MAT)
    mi_ba_on = ed.call(cmd='face', op='material_info', material=BASEALPHA_MAT)
    check(mi_bump_on.get('loaded') and mi_bump_on.get('relief') is True,
          f'bump material has relief ON: {mi_bump_on}')
    check(mi_plain_on.get('loaded') and mi_plain_on.get('relief') is False,
          f'plain material has relief OFF: {mi_plain_on}')
    check(mi_dir_on.get('loaded') and mi_dir_on.get('relief') is True
          and (mi_dir_on.get('shine') or 0.0) == 0.0 and mi_dir_on.get('shine_mask') == 'none',
          f'directional normal material has relief ON: {mi_dir_on}')
    check(mi_shine_on.get('loaded') and mi_shine_on.get('relief') is True
          and (mi_shine_on.get('shine') or 0.0) > 0.0 and mi_shine_on.get('shine_mask') == 'bump_alpha',
          f'shine material has bump_alpha shine ON: {mi_shine_on}')
    check(mi_env_on.get('loaded') and (mi_env_on.get('shine') or 0.0) > 0.0
          and mi_env_on.get('shine_mask') == 'envmap_mask',
          f'envmask material has envmap_mask shine ON: {mi_env_on}')
    check(mi_ba_on.get('loaded') and (mi_ba_on.get('shine') or 0.0) > 0.0
          and mi_ba_on.get('shine_mask') == 'base_alpha_inv',
          f'basealpha material has base_alpha_inv shine ON: {mi_ba_on}')

    shot_on = ed.shot('on')

    # Turn material_relief OFF through control port and wait by editor state
    ed.call(cmd='settings', set={'material_relief': False})
    wait_settled(ed, 'before shot off', expected_relief=False)
    mi_bump_off = ed.call(cmd='face', op='material_info', material=bump_mat)
    mi_dir_off = ed.call(cmd='face', op='material_info', material=DIR_MAT)
    mi_shine_off = ed.call(cmd='face', op='material_info', material=SHINE_MAT)
    mi_env_off = ed.call(cmd='face', op='material_info', material=ENVMASK_MAT)
    mi_ba_off = ed.call(cmd='face', op='material_info', material=BASEALPHA_MAT)
    check(mi_bump_off.get('loaded') and mi_bump_off.get('relief') is False,
          f'bump material reloads to relief OFF: {mi_bump_off}')
    check(mi_dir_off.get('loaded') and mi_dir_off.get('relief') is False,
          f'directional normal material reloads to relief OFF: {mi_dir_off}')
    check(mi_shine_off.get('loaded') and mi_shine_off.get('relief') is False
          and (mi_shine_off.get('shine') or 0.0) == 0.0 and mi_shine_off.get('shine_mask') == 'none',
          f'shine material reloads to shine OFF: {mi_shine_off}')
    check(mi_env_off.get('loaded') and (mi_env_off.get('shine') or 0.0) == 0.0
          and mi_env_off.get('shine_mask') == 'none',
          f'envmask material reloads to shine OFF: {mi_env_off}')
    check(mi_ba_off.get('loaded') and (mi_ba_off.get('shine') or 0.0) == 0.0
          and mi_ba_off.get('shine_mask') == 'none',
          f'basealpha material reloads to shine OFF: {mi_ba_off}')
    shot_off = ed.shot('off')

    # Turn material_relief back ON, confirm normal maps and masks reload cleanly, and take a third shot
    ed.call(cmd='settings', set={'material_relief': True})
    wait_settled(ed, 'before shot on2', expected_relief=True)
    mi_bump_back = ed.call(cmd='face', op='material_info', material=bump_mat)
    mi_dir_back = ed.call(cmd='face', op='material_info', material=DIR_MAT)
    mi_shine_back = ed.call(cmd='face', op='material_info', material=SHINE_MAT)
    mi_env_back = ed.call(cmd='face', op='material_info', material=ENVMASK_MAT)
    mi_ba_back = ed.call(cmd='face', op='material_info', material=BASEALPHA_MAT)
    check(mi_bump_back.get('relief') is True, f'bump material reloads back to relief ON: {mi_bump_back}')
    check(mi_dir_back.get('relief') is True, f'directional normal material reloads back to relief ON: {mi_dir_back}')
    check(mi_shine_back.get('relief') is True and (mi_shine_back.get('shine') or 0.0) > 0.0
          and mi_shine_back.get('shine_mask') == 'bump_alpha',
          f'shine material reloads back to bump_alpha shine ON: {mi_shine_back}')
    check((mi_env_back.get('shine') or 0.0) > 0.0 and mi_env_back.get('shine_mask') == 'envmap_mask',
          f'envmask material reloads back to envmap_mask shine ON: {mi_env_back}')
    check((mi_ba_back.get('shine') or 0.0) > 0.0 and mi_ba_back.get('shine_mask') == 'base_alpha_inv',
          f'basealpha material reloads back to base_alpha_inv shine ON: {mi_ba_back}')
    shot_on2 = ed.shot('on2')

    # Compare pixel regions inside each block's front face across all three shots
    bump_rect = face_screen_rect(-254, -94, 256, 18, 114, cam_pos, ang, fov, win_w, win_h, v)
    plain_rect = face_screen_rect(-32, 128, 256, 18, 114, cam_pos, ang, fov, win_w, win_h, v)
    dir_l_rect = face_screen_rect(190, 254, 256, 18, 114, cam_pos, ang, fov, win_w, win_h, v)
    dir_r_rect = face_screen_rect(286, 350, 256, 18, 114, cam_pos, ang, fov, win_w, win_h, v)
    shine_l_rect = face_screen_rect(-254, -190, 256, 174, 270, cam_pos, ang, fov, win_w, win_h, v)
    shine_r_rect = face_screen_rect(-158, -94, 256, 174, 270, cam_pos, ang, fov, win_w, win_h, v)
    env_l_rect = face_screen_rect(-32, 32, 256, 174, 270, cam_pos, ang, fov, win_w, win_h, v)
    env_r_rect = face_screen_rect(64, 128, 256, 174, 270, cam_pos, ang, fov, win_w, win_h, v)
    ba_l_rect = face_screen_rect(190, 254, 256, 174, 270, cam_pos, ang, fov, win_w, win_h, v)
    ba_r_rect = face_screen_rect(286, 350, 256, 174, 270, cam_pos, ang, fov, win_w, win_h, v)

    bump_m_on = rect_mean_rgb(shot_on, bump_rect, win_w, win_h)
    bump_m_off = rect_mean_rgb(shot_off, bump_rect, win_w, win_h)
    bump_m_on2 = rect_mean_rgb(shot_on2, bump_rect, win_w, win_h)
    plain_m_on = rect_mean_rgb(shot_on, plain_rect, win_w, win_h)
    plain_m_off = rect_mean_rgb(shot_off, plain_rect, win_w, win_h)
    plain_m_on2 = rect_mean_rgb(shot_on2, plain_rect, win_w, win_h)
    print(f'   bump  mean RGB: on={fmt_rgb(bump_m_on)} off={fmt_rgb(bump_m_off)} on2={fmt_rgb(bump_m_on2)}', flush=True)
    print(f'   plain mean RGB: on={fmt_rgb(plain_m_on)} off={fmt_rgb(plain_m_off)} on2={fmt_rgb(plain_m_on2)}', flush=True)

    bump_diff, bump_px = mad_rgb(shot_on, shot_off, bump_rect, win_w, win_h)
    plain_diff, plain_px = mad_rgb(shot_on, shot_off, plain_rect, win_w, win_h)
    bump_sym, _ = mad_rgb(shot_on, shot_on2, bump_rect, win_w, win_h)
    plain_sym, _ = mad_rgb(shot_on, shot_on2, plain_rect, win_w, win_h)
    bump_off_luma = luma(bump_m_off)
    bump_rel = bump_diff / max(bump_off_luma, 1.0)

    print(
        f'   bump  rect {[round(x) for x in bump_rect]} ({bump_px} px): '
        f'on/off MAD = {bump_diff:.2f}, rel = {bump_rel:.4f} (off luma {bump_off_luma:.1f}), on/on2 MAD = {bump_sym:.2f}',
        flush=True,
    )
    print(f'   plain rect {[round(x) for x in plain_rect]} ({plain_px} px): on/off MAD = {plain_diff:.2f}, on/on2 MAD = {plain_sym:.2f}', flush=True)

    check(bump_px >= 400 and plain_px >= 400, f'bump/plain blocks cover enough screen pixels: bump={bump_px}, plain={plain_px}')
    check(
        bump_rel >= 0.015,
        f'bump block visibly changes between ON and OFF: MAD {bump_diff:.2f}, rel {bump_rel:.4f} >= 0.015 (off luma {bump_off_luma:.1f})',
    )
    check(plain_diff <= 0.5, f'plain block stays unchanged between ON and OFF: MAD {plain_diff:.2f} <= 0.5')
    check(bump_sym <= 0.5, f'bump block matches between ON and ON-again: MAD {bump_sym:.2f} <= 0.5')
    check(plain_sym <= 0.5, f'plain block matches between ON and ON-again: MAD {plain_sym:.2f} <= 0.5')

    def check_split_pair(label, l_rect, r_rect, min_on_delta, on_desc):
        l_on = rect_mean_rgb(shot_on, l_rect, win_w, win_h)
        r_on = rect_mean_rgb(shot_on, r_rect, win_w, win_h)
        l_off = rect_mean_rgb(shot_off, l_rect, win_w, win_h)
        r_off = rect_mean_rgb(shot_off, r_rect, win_w, win_h)
        l_on2 = rect_mean_rgb(shot_on2, l_rect, win_w, win_h)
        r_on2 = rect_mean_rgb(shot_on2, r_rect, win_w, win_h)
        l_sym, l_px = mad_rgb(shot_on, shot_on2, l_rect, win_w, win_h)
        r_sym, r_px = mad_rgb(shot_on, shot_on2, r_rect, win_w, win_h)
        on_delta = luma(l_on) - luma(r_on)
        off_delta = abs(luma(l_off) - luma(r_off))
        on2_delta = luma(l_on2) - luma(r_on2)
        print(
            f'   {label:9s} L/R mean: on={fmt_rgb(l_on)}/{fmt_rgb(r_on)} '
            f'off={fmt_rgb(l_off)}/{fmt_rgb(r_off)} on2={fmt_rgb(l_on2)}/{fmt_rgb(r_on2)}',
            flush=True,
        )
        print(
            f'   {label:9s} L/R rects ({l_px}/{r_px} px): ON L-R = {on_delta:.2f}, '
            f'OFF |L-R| = {off_delta:.2f}, ON2 L-R = {on2_delta:.2f}, on/on2 MAD = {l_sym:.2f}/{r_sym:.2f}',
            flush=True,
        )
        check(l_px >= 200 and r_px >= 200, f'{label} halves cover enough screen pixels: left={l_px}, right={r_px}')
        check(on_delta >= min_on_delta, f'{label} ON {on_desc}: {on_delta:.2f} >= {min_on_delta:.1f}')
        check(off_delta <= 2.0, f'{label} OFF leaves left and right halves equal within noise: {off_delta:.2f} <= 2.0')
        check(on2_delta >= min_on_delta, f'{label} ON-again restores {on_desc}: {on2_delta:.2f} >= {min_on_delta:.1f}')
        check(l_sym <= 0.5 and r_sym <= 0.5, f'{label} halves match between ON and ON-again: MAD {l_sym:.2f}/{r_sym:.2f} <= 0.5')

    check_split_pair('dir', dir_l_rect, dir_r_rect, 12.0, 'makes stripe leaning toward light brighter than away')
    check_split_pair('shine', shine_l_rect, shine_r_rect, 8.0, 'makes bump_alpha left half brighter than right')
    check_split_pair('envmask', env_l_rect, env_r_rect, 8.0, 'makes envmapmask white left half brighter than black right')
    check_split_pair('basealpha', ba_l_rect, ba_r_rect, 8.0, 'makes inverted base_alpha left half brighter than right')
finally:
    ed.stop()

finish()
