"""Texture sets in «Своя текстура» and packing by any key, through real input:
- generates two 128×128 sets in the sandbox (OpenGL normal + roughness + AO + height; DirectX normal + roughness);
- drops the colour picture of the first set on a new map: asserts one card with the full set, clears one map with a
  real click and picks it back through the control port, creates the texture with a real click on card:create;
- checks the stock LightmappedGeneric .vmt (ends with >=DX120 $fallbackmaterial <m>_pbr, no $mraotexture), the
  companion PBR_Brush <m>_pbr.vmt ($mraotexture, $bumpmap <m>_normalh, $parallax 1), and parses the VTF headers and
  highest-mip pixels directly (green flip for OpenGL, no flip for DirectX, gloss alpha, height alpha in _normalh);
- applies the first texture to a block through real input in the material browser (confirming _pbr is hidden), saves,
  reopens the map, verifies the face and that opening the texture for editing restores the set;
- runs a draft build and verifies all 6 files are packed in the BSP;
- writes a hand-made material anykey.vmt with an invented key $sometexture -> anykey_extra.vtf, applies it to a second
  block, rebuilds and verifies anykey_extra.vtf is packed in the BSP;
- when RH_REAL_SET names a folder with a downloaded Poly Haven set, copies it into the sandbox, drops its colour file,
  verifies set discovery (DX over GL normal preference, separate roughness/AO + ARM fallback for metal), VMT/VTF files,
  sampled _mrao.vtf pixels against the source PNGs, applies it to a third block, saves, reopens, and checks BSP packing.

    python -I scripts/checks/texset_own.py   (WF_EXE, RH_ASSETS_SB, WF_SCALE, RH_LAYOUT=full, RH_REAL_SET)"""
import glob, math, os, re, shutil, struct, sys, time, zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa
import terrain_h as T

scale = float(os.environ.get('WF_SCALE') or 1.0)
tag = f'ts{int(scale * 100)}{"f" if not SIMPLE else "s"}'
install_copy()
for d in ('/packs', '/out', '/autosave', '/maps', '/lad', '/files'):
    shutil.rmtree(W + d, ignore_errors=True)
os.makedirs(MAPS, exist_ok=True)


# ------------------------------------------------------------------------------------------ test texture sets

def height_pattern(x, y):
    """Smooth repeating wave + brick ridge pattern in 0..255 with clear slopes in X and Y."""
    v = 0.5 + 0.35 * math.sin(2.0 * math.pi * y / 64.0) + 0.15 * math.cos(2.0 * math.pi * x / 64.0)
    return max(0, min(255, round(v * 255.0)))


def normal_from_height(x, y, w, h, opengl, strength=2.4):
    """Tangent-space normal from height_pattern: for OpenGL (+Y up), green > 128 where the surface faces up."""
    hx0 = height_pattern((x - 1) % w, y) / 255.0
    hx1 = height_pattern((x + 1) % w, y) / 255.0
    hy0 = height_pattern(x, (y - 1) % h) / 255.0
    hy1 = height_pattern(x, (y + 1) % h) / 255.0
    dhdx = (hx1 - hx0) * 0.5 * strength
    dhdy = (hy1 - hy0) * 0.5 * strength
    nx = -dhdx
    # y grows downwards in the image: when height grows downwards (dhdy > 0), the surface faces up the picture
    ny = dhdy if opengl else -dhdy
    nz = 1.0
    ln = math.sqrt(nx * nx + ny * ny + nz * nz)
    enc = lambda c: max(0, min(255, round((c / ln * 0.5 + 0.5) * 255.0)))
    return (enc(nx), enc(ny), enc(nz))


def rough_grad(x, y):
    v = max(0, min(255, round(30 + 190 * x / 127.0)))
    return (v, v, v)


def ao_brick(x, y):
    row = y // 24
    off = 24 if row % 2 else 0
    mortar = y % 24 < 3 or (x + off) % 48 < 3
    v = 135 if mortar else 245
    return (v, v, v)


def disp_px(x, y):
    v = height_pattern(x, y)
    return (v, v, v)


SET1 = f'{FILES}/set1'
SET2 = f'{FILES}/set2'
SET3 = f'{FILES}/set3'
wall_diff = png(f'{SET1}/wallset_diff.png', 128, 128, brick)
wall_nor = png(f'{SET1}/wallset_nor_gl.png', 128, 128, lambda x, y: normal_from_height(x, y, 128, 128, True))
wall_rough = png(f'{SET1}/wallset_rough.png', 128, 128, rough_grad)
wall_ao = png(f'{SET1}/wallset_ao.png', 128, 128, ao_brick)
wall_disp = png(f'{SET1}/wallset_disp.png', 128, 128, disp_px)

other_col = png(f'{SET2}/other_Color.png', 128, 128, dirt)
other_nor = png(f'{SET2}/other_NormalDX.png', 128, 128, lambda x, y: normal_from_height(x, y, 128, 128, False))
other_rough = png(f'{SET2}/other_Roughness.png', 128, 128, rough_grad)

height_col = png(f'{SET3}/heightonly_diff.png', 128, 128, brick)
height_disp = png(f'{SET3}/heightonly_disp.png', 128, 128, disp_px)

# Sample points on both upward-facing (g > 128 in GL) and downward-facing (g < 128 in GL) slopes
SAMPLES = [(24, 4), (96, 28), (48, 60), (80, 96)]
SET1_REF = [
    (x, y, normal_from_height(x, y, 128, 128, True)[1], rough_grad(x, y)[0], height_pattern(x, y), ao_brick(x, y)[0])
    for (x, y) in SAMPLES
]
SET2_REF = [
    (x, y, normal_from_height(x, y, 128, 128, False)[1])
    for (x, y) in SAMPLES
]


# ------------------------------------------------------------------------------------------ VTF header & mip parser

def vtf_mip_bytes(fmt, w, h):
    bw, bh = max(1, (w + 3) // 4), max(1, (h + 3) // 4)
    if fmt == 12:  # BGRA8888
        return w * h * 4
    if fmt == 3:   # BGR888
        return w * h * 3
    if fmt == 13:  # DXT1
        return bw * bh * 8
    if fmt == 15:  # DXT5
        return bw * bh * 16
    raise ValueError(f'unexpected VTF format {fmt}')


def parse_vtf(path):
    """Parses a VTF 7.x header and slices the largest (last) mip raw bytes."""
    b = open(path, 'rb').read()
    assert b[:4] == b'VTF\0', f'bad VTF signature in {path}'
    major, minor, hdr_size = struct.unpack_from('<III', b, 4)
    w, h, flags, frames = struct.unpack_from('<HHIH', b, 16)
    fmt = struct.unpack_from('<i', b, 52)[0]
    mips = b[56]
    low_fmt, lw, lh = struct.unpack_from('<iBB', b, 57)
    depth = struct.unpack_from('<H', b, 63)[0] if (major, minor) >= (7, 2) else 1
    off = hdr_size
    if low_fmt != -1 and lw and lh:
        off += vtf_mip_bytes(low_fmt, lw, lh)
    # Mips are stored smallest first; the highest mip is the last image in the file
    for m in range(mips - 1, 0, -1):
        mw, mh = max(1, w >> m), max(1, h >> m)
        off += vtf_mip_bytes(fmt, mw, mh) * max(1, frames) * max(1, depth)
    top_size = vtf_mip_bytes(fmt, w, h)
    assert off + top_size <= len(b), f'{path}: file truncated ({len(b)} < {off + top_size})'
    return {
        'version': (major, minor),
        'header_size': hdr_size,
        'w': w,
        'h': h,
        'flags': flags,
        'frames': frames,
        'format': fmt,
        'mips': mips,
        'top': b[off:off + top_size],
    }


def bgra_pixel(vtf, x, y):
    """(r, g, b, a) at (x, y) from a BGRA8888 VTF's highest mip."""
    o = (y * vtf['w'] + x) * 4
    b, g, r, a = vtf['top'][o:o + 4]
    return (r, g, b, a)


def bgr_pixel(vtf, x, y):
    """(r, g, b) at (x, y) from a BGR888 VTF's highest mip."""
    o = (y * vtf['w'] + x) * 3
    b, g, r = vtf['top'][o:o + 3]
    return (r, g, b)


def vtf_target_side(v):
    """Matches src/content/vtf.rs::target_side (MAX_SIDE = 1024)."""
    v = max(4, min(v, 2048))
    lo = 4
    while lo <= v // 2:
        lo *= 2
    s = lo * 2 if v >= lo * 1.5 else lo
    return min(s, 1024)


# ------------------------------------------------------------------------------------------ pure-Python PNG reader

def read_png(path):
    """Reads non-interlaced 8-bit or 16-bit grey, grey+alpha, RGB or RGBA PNGs (filter types 0..4).
    Returns ((w, h, bit_depth, channels, rows), None) or (None, reason)."""
    data = open(path, 'rb').read()
    if len(data) < 33 or data[:8] != b'\x89PNG\r\n\x1a\n':
        return None, 'not a PNG file'
    w = h = bit_depth = color_type = comp = filt = interlace = None
    idats = []
    i = 8
    while i + 12 <= len(data):
        ln, typ = struct.unpack_from('>I4s', data, i)
        if i + 12 + ln > len(data):
            return None, 'truncated PNG chunk'
        chunk = data[i + 8:i + 8 + ln]
        i += 12 + ln
        if typ == b'IHDR':
            if ln != 13:
                return None, f'bad IHDR length {ln}'
            w, h, bit_depth, color_type, comp, filt, interlace = struct.unpack('>IIBBBBB', chunk)
        elif typ == b'IDAT':
            idats.append(chunk)
        elif typ == b'IEND':
            break
    if not w or not h:
        return None, 'missing IHDR'
    channels_map = {0: 1, 2: 3, 4: 2, 6: 4}
    if comp != 0 or filt != 0 or interlace != 0 or bit_depth not in (8, 16) or color_type not in channels_map:
        return None, f'unsupported PNG layout (bit_depth={bit_depth}, color_type={color_type}, interlace={interlace})'
    channels = channels_map[color_type]
    bpp = channels * (bit_depth // 8)
    stride = w * bpp
    try:
        raw = zlib.decompress(b''.join(idats))
    except zlib.error as e:
        return None, f'zlib error: {e}'
    if len(raw) < h * (1 + stride):
        return None, f'truncated PNG data ({len(raw)} < {h * (1 + stride)})'
    rows = []
    prev = bytes(stride)
    o = 0
    for _ in range(h):
        f = raw[o]
        cur = bytearray(raw[o + 1:o + 1 + stride])
        o += 1 + stride
        if f == 0:
            pass
        elif f == 1:
            for x in range(bpp, stride):
                cur[x] = (cur[x] + cur[x - bpp]) & 255
        elif f == 2:
            for x in range(stride):
                cur[x] = (cur[x] + prev[x]) & 255
        elif f == 3:
            for x in range(bpp):
                cur[x] = (cur[x] + (prev[x] >> 1)) & 255
            for x in range(bpp, stride):
                cur[x] = (cur[x] + ((cur[x - bpp] + prev[x]) >> 1)) & 255
        elif f == 4:
            for x in range(bpp):
                cur[x] = (cur[x] + prev[x]) & 255
            for x in range(bpp, stride):
                a = cur[x - bpp]
                b = prev[x]
                c = prev[x - bpp]
                p = a + b - c
                pa = abs(p - a)
                pb = abs(p - b)
                pc = abs(p - c)
                cur[x] = (cur[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        else:
            return None, f'unsupported PNG filter {f}'
        rows.append(cur)
        prev = cur
    return (w, h, bit_depth, channels, rows), None


def png_luma(img, x, y):
    """8-bit luminance of pixel (x, y) from read_png() output, matching import::luma_u8."""
    _w, _h, bit_depth, channels, rows = img
    sb = bit_depth // 8
    o = x * channels * sb
    row = rows[y]
    if channels < 3:
        return row[o]
    r, g, b = row[o], row[o + sb], row[o + 2 * sb]
    return max(0, min(255, round(0.299 * r + 0.587 * g + 0.114 * b)))


def png_region_luma(img, mx, my, mw, mh):
    """Average 8-bit luminance of the source PNG area corresponding to (mx, my) of a mw×mh map."""
    sw, sh = img[0], img[1]
    x0 = mx * sw // mw
    x1 = min(sw, max(x0 + 1, (mx + 1) * sw // mw))
    y0 = my * sh // mh
    y1 = min(sh, max(y0 + 1, (my + 1) * sh // mh))
    total, n = 0, 0
    for y in range(y0, y1):
        for x in range(x0, x1):
            total += png_luma(img, x, y)
            n += 1
    return round(total / max(n, 1))


# ------------------------------------------------------------------------------------------ editor helpers

def until(what, pred, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    check(False, f'timed out: {what}')
    return None


def save(ed):
    ed.ctrl('s', frames=4)
    until('saved', lambda: (lambda s: not s['busy'] and not s['unsaved'])(ed.call(cmd='status')), 180)
    ed.settle(4)
    if ed.rect('report:ok'):
        ed.click('report:ok')


def mine_dir(ed):
    return next((p['dir'] for p in ed.call(cmd='assets', op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)


def made(ed, stem):
    d = mine_dir(ed)
    for v in sorted(glob.glob((d or '?') + f'/materials/**/{stem}*.vmt', recursive=True)):
        m = v.replace('\\', '/').split('/materials/', 1)[1][:-4]
        if not m.endswith(('_beneath', '_normal', '_normalh', '_mrao', '_pbr', '_b')):
            return m
    return None


def click_in_card(ed, mark):
    """Clicks a control inside the card's scrollable body, wheeling card:body until the rect is inside it."""
    r = ed.wait_rect(mark)
    for _ in range(40):
        body = ed.rect('card:body')
        if not body or (r[1] >= body[1] + 2 and r[3] <= body[3] - 2):
            break
        cx, cy = (body[0] + body[2]) / 2, (body[1] + body[3]) / 2
        ed.inp({'move': [cx, cy]}, {'wheel': 2 if r[1] < body[1] else -2}, frames=4)
        r = ed.rect(mark) or r
    ed.settle(4)
    r = ed.rect(mark) or r
    ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)


def pick_face_center(ed, pos, ang):
    until('face tool active', lambda: (ed.call(cmd='ui') or {}).get('tool') == 'Faces', 10)
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)
    v = ed.view()
    c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    ed.inp({'move': c}, frames=3)
    until(
        'face hovered at view center',
        lambda: not (ed.call(cmd='ui') or {}).get('over_ui') and (ed.call(cmd='face', op='info') or {}).get('hover') is not None,
        10,
    )
    ed.inp({'click_at': c}, frames=6)
    return ed.call(cmd='face', op='info')


def run_draft_build(ed):
    if not ed.rect('build:go'):
        tiles = [x for x in ed.rects() if 'Собрать' in x]
        ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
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
    ed.key('Escape', frames=4)
    return job


def base_name(p):
    return os.path.basename(p).lower() if p else None


def in_dir(p, folder):
    return bool(p) and os.path.normcase(os.path.abspath(os.path.dirname(p))) == os.path.normcase(os.path.abspath(folder))


def stem_tokens(p):
    stem = os.path.splitext(os.path.basename(p))[0].lower()
    return [t for t in re.split(r'[_\-\s]+', stem) if t]


def check_set_vmts(mdir, mat, with_parallax, label):
    vmt = open(f'{mdir}/materials/{mat}.vmt', encoding='utf-8').read()
    pbr = open(f'{mdir}/materials/{mat}_pbr.vmt', encoding='utf-8').read()
    vmt_norm = vmt.replace('\r\n', '\n').rstrip()
    check(
        vmt.startswith('"LightmappedGeneric"')
        and f'"$bumpmap" "{mat}_normal"' in vmt
        and '"$normalmapalphaenvmapmask" "1"' in vmt
        and '"$envmap" "env_cubemap"' in vmt
        and '$mraotexture' not in vmt.lower()
        and vmt_norm.endswith(f'">=DX120"\n\t{{\n\t\t"$fallbackmaterial" "{mat}_pbr"\n\t}}\n}}'),
        f'{label} stock .vmt matches DX12 fallback scheme:\n{vmt}',
    )
    if with_parallax:
        check(
            pbr.startswith('"PBR_Brush"')
            and f'"$mraotexture" "{mat}_mrao"' in pbr
            and f'"$bumpmap" "{mat}_normalh"' in pbr
            and '"$parallax" "1"' in pbr
            and '"$parallaxdepth"' in pbr
            and '"$parallaxcenter"' in pbr,
            f'{label} companion _pbr.vmt uses PBR_Brush with _normalh and parallax:\n{pbr}',
        )
    else:
        check(
            pbr.startswith('"PBR_Brush"')
            and f'"$mraotexture" "{mat}_mrao"' in pbr
            and f'"$bumpmap" "{mat}_normal"' in pbr
            and '$parallax' not in pbr.lower(),
            f'{label} companion _pbr.vmt has no parallax without height map:\n{pbr}',
        )


def check_bsp_set_pak(job, mat, label):
    check(job.get('exit') == 0, f'{label}: exit {job.get("exit")} {job.get("error")}')
    bsp = (job.get('finished') or {}).get('out')
    if bsp and os.path.isfile(bsp):
        pak = bsp_pak_names(bsp)
        want = [
            f'materials/{mat}.vmt',
            f'materials/{mat}.vtf',
            f'materials/{mat}_normal.vtf',
            f'materials/{mat}_pbr.vmt',
            f'materials/{mat}_mrao.vtf',
            f'materials/{mat}_normalh.vtf',
        ]
        missing = [w for w in want if w.lower() not in pak]
        check(not missing, f'{label}: BSP pak holds all 6 set files (missing: {missing})')
    else:
        check(False, f'no BSP after {label}: {bsp}')


# ------------------------------------------------------------------------------------------ run

ed = Ed(tag, args=('--start',), scale=scale)
try:
    ed.settle(5)
    ed.call(cmd='new_map', name='texset', size='small', ground='grass', time='day', dir=MAPS, force=True)
    ed.wait_loaded()
    ed.settle(20)
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}», scale {scale}')
    vmf = ed.call(cmd='app', op='state').get('map')
    z0 = T.Terrain(vmf).height(0.0, 0.0) or 0.0

    # Two wall blocks on the map: first for the set texture, second for the any-key packing check
    ed.call(cmd='brush', op='box', lo=[-128, 128, z0], hi=[128, 160, z0 + 192], detail=False)
    ed.call(cmd='brush', op='box', lo=[256, 128, z0], hi=[384, 160, z0 + 192], detail=False)
    ed.call(cmd='brush', op='clear')
    ed.call(cmd='face', op='clear')
    ed.settle(4)

    # b) Drop wallset_diff.png -> one card with the full OpenGL set
    ed.inp({'move': [640, 400]}, {'drag_file': wall_diff}, frames=2)
    ed.inp({'drop': wall_diff}, frames=8)
    cards = until('one card for wallset', lambda: ed.call(cmd='assets', op='state').get('cards'), 20) or []
    check(len(cards) == 1, f'one card opened for the set: {len(cards)}')
    c = cards[0]
    s = c.get('set') or {}
    check(
        base_name(s.get('normal')) == 'wallset_nor_gl.png'
        and s.get('normal_gl') is True
        and base_name(s.get('roughness')) == 'wallset_rough.png'
        and base_name(s.get('ao')) == 'wallset_ao.png'
        and base_name(s.get('height')) == 'wallset_disp.png'
        and s.get('metal') is None,
        f'card holds the discovered set: {s}',
    )
    ed.settle(6)
    ed.shot('1_card_set')

    # Clear one map with a real click, then pick it back through the control port
    click_in_card(ed, 'card:set:ao:clear')
    c_cleared = (ed.call(cmd='assets', op='state').get('cards') or [{}])[0]
    check((c_cleared.get('set') or {}).get('ao') is None, f'AO cleared by click: {c_cleared.get("set")}')
    ed.call(cmd='assets', op='card', id=c['id'], ao=wall_ao)
    c_restored = (ed.call(cmd='assets', op='state').get('cards') or [{}])[0]
    check(base_name((c_restored.get('set') or {}).get('ao')) == 'wallset_ao.png', f'AO restored by control port: {c_restored.get("set")}')

    # c) Create first texture with a real click on card:create
    ed.click('card:create', frames=8)
    m1 = until('first set texture made', lambda: made(ed, 'wallset'), 90)
    until('worker idle after m1', lambda: ed.call(cmd='assets', op='state').get('busy') == 0, 30)
    check(bool(m1), f'first set texture made: {m1}')
    mdir = mine_dir(ed)

    check_set_vmts(mdir, m1, True, 'm1')

    nor1 = parse_vtf(f'{mdir}/materials/{m1}_normal.vtf')
    check(
        nor1['format'] == 12
        and (nor1['flags'] & 0x80) == 0x80
        and (nor1['flags'] & 0x2000) == 0x2000
        and nor1['w'] == 128 and nor1['h'] == 128
        and nor1['mips'] > 1,
        f'm1 _normal.vtf header: fmt={nor1["format"]} flags=0x{nor1["flags"]:x} {nor1["w"]}x{nor1["h"]} mips={nor1["mips"]}',
    )
    gl_ok = all(
        abs(bgra_pixel(nor1, x, y)[1] - (255 - sg)) <= 3
        and abs(bgra_pixel(nor1, x, y)[3] - (255 - sr)) <= 3
        for (x, y, sg, sr, _, _) in SET1_REF
    )
    check(gl_ok, f'm1 _normal.vtf flipped OpenGL green and gloss alpha: {[(bgra_pixel(nor1, x, y), 255 - sg, 255 - sr) for (x, y, sg, sr, _, _) in SET1_REF]}')

    mrao1_path = f'{mdir}/materials/{m1}_mrao.vtf'
    mrao1 = parse_vtf(mrao1_path)
    mrao_ok = (
        mrao1['format'] == 3
        and mrao1['w'] <= 512 and mrao1['h'] <= 512
        and mrao1['mips'] > 1
        and all(
            bgr_pixel(mrao1, x, y)[0] == 0
            and abs(bgr_pixel(mrao1, x, y)[1] - sr) <= 1
            and abs(bgr_pixel(mrao1, x, y)[2] - sao) <= 1
            for (x, y, _, sr, _, sao) in SET1_REF
        )
    )
    check(mrao_ok, f'm1 _mrao.vtf uncompressed BGR888 <=512 with exact M/R/AO channels: fmt={mrao1["format"]} {mrao1["w"]}x{mrao1["h"]} mips={mrao1["mips"]}')
    check(not os.path.exists(f'{mdir}/materials/{m1}_height.vtf'), 'no separate _height.vtf is written')

    norh1 = parse_vtf(f'{mdir}/materials/{m1}_normalh.vtf')
    nh_ok = (
        norh1['format'] == 12
        and (norh1['flags'] & 0x80) == 0x80
        and (norh1['flags'] & 0x2000) == 0x2000
        and all(
            abs(bgra_pixel(norh1, x, y)[1] - (255 - sg)) <= 3
            and abs(bgra_pixel(norh1, x, y)[3] - sh) <= 3
            for (x, y, sg, _, sh, _) in SET1_REF
        )
    )
    check(nh_ok, f'm1 _normalh.vtf BGRA8888 with flipped green and height alpha: {[(bgra_pixel(norh1, x, y), 255 - sg, sh) for (x, y, sg, _, sh, _) in SET1_REF]}')

    # Second set (DirectX normal): green channel is NOT flipped
    ed.inp({'move': [640, 400]}, {'drag_file': other_col}, frames=2)
    ed.inp({'drop': other_col}, frames=8)
    c2 = until('second set card', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    s2 = (c2 or {}).get('set') or {}
    check(base_name(s2.get('normal')) == 'other_normaldx.png' and s2.get('normal_gl') is False, f'second set detected as DirectX: {s2}')
    ed.click('card:create', frames=8)
    m2 = until('second set texture made', lambda: made(ed, 'other'), 90)
    until('worker idle after m2', lambda: ed.call(cmd='assets', op='state').get('busy') == 0, 30)
    check(bool(m2), f'second set texture made: {m2}')
    nor2 = parse_vtf(f'{mdir}/materials/{m2}_normal.vtf')
    dx_ok = nor2['format'] == 12 and all(abs(bgra_pixel(nor2, x, y)[1] - sg) <= 3 for (x, y, sg) in SET2_REF)
    check(dx_ok, f'm2 _normal.vtf DirectX green unchanged: {[(bgra_pixel(nor2, x, y), sg) for (x, y, sg) in SET2_REF]}')
    pbr2 = open(f'{mdir}/materials/{m2}_pbr.vmt', encoding='utf-8').read()
    check(f'"$bumpmap" "{m2}_normal"' in pbr2 and '$parallax' not in pbr2.lower(), f'm2 _pbr.vmt has no parallax without height map:\n{pbr2}')

    # Third set (colour + height only, no normal map): derives _normal.vtf and _normalh.vtf with parallax
    ed.inp({'move': [640, 400]}, {'drag_file': height_col}, frames=2)
    ed.inp({'drop': height_col}, frames=8)
    c3 = until('third set card', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    s3 = (c3 or {}).get('set') or {}
    check(s3.get('normal') is None and base_name(s3.get('height')) == 'heightonly_disp.png', f'third set height-only: {s3}')
    ed.click('card:create', frames=8)
    m3 = until('third set texture made', lambda: made(ed, 'heightonly'), 90)
    until('worker idle after m3', lambda: ed.call(cmd='assets', op='state').get('busy') == 0, 30)
    check(bool(m3), f'third set texture made: {m3}')
    vmt3 = open(f'{mdir}/materials/{m3}.vmt', encoding='utf-8').read()
    pbr3 = open(f'{mdir}/materials/{m3}_pbr.vmt', encoding='utf-8').read()
    nor3 = parse_vtf(f'{mdir}/materials/{m3}_normal.vtf')
    norh3 = parse_vtf(f'{mdir}/materials/{m3}_normalh.vtf')
    mrao3 = parse_vtf(f'{mdir}/materials/{m3}_mrao.vtf')
    check(
        f'"$bumpmap" "{m3}_normal"' in vmt3
        and f'"$bumpmap" "{m3}_normalh"' in pbr3
        and '"$parallax" "1"' in pbr3
        and nor3['format'] == 3
        and (nor3['flags'] & 0x80) == 0x80
        and norh3['format'] == 12
        and (norh3['flags'] & 0x80) == 0x80
        and mrao3['format'] == 3
        and all(abs(bgra_pixel(norh3, x, y)[3] - height_pattern(x, y)) <= 2 for (x, y) in SAMPLES),
        f'height-only set built derived _normal/_normalh with parallax and BGR888 _mrao:\n{vmt3}\n{pbr3}',
    )

    # d) Apply first texture m1 to Block 1 through real input in the material browser, checking search hides _pbr
    ed.key('g', frames=6)
    fi = pick_face_center(ed, [0, -160, z0 + 96], [0, 90])
    check(fi.get('selected') == 1, f'Block 1 face picked: {fi}')
    ed.click('face:browse', frames=8)
    ed.wait_rect('mat:search')
    ed.click('mat:search', frames=4)
    ed.inp({'text': f'{m1}_pbr'}, frames=6)
    mb_pbr = (ed.call(cmd='ui') or {}).get('mat_browser') or {}
    check(
        mb_pbr.get('open') is True
        and (mb_pbr.get('query') or '').lower() == f'{m1}_pbr'.lower()
        and mb_pbr.get('total') == 0
        and f'{m1}_pbr'.lower() not in [x.lower() for x in (mb_pbr.get('items') or [])],
        f'searching for _pbr companion yields zero browser items: {mb_pbr}',
    )
    ed.ctrl('a', frames=4)
    ed.key('Backspace', frames=4)
    ed.inp({'text': m1}, frames=6)
    mb_m1 = (ed.call(cmd='ui') or {}).get('mat_browser') or {}
    items_m1 = [x.lower() for x in (mb_m1.get('items') or [])]
    check(
        m1.lower() in items_m1 and f'{m1}_pbr'.lower() not in items_m1 and f'{m2}_pbr'.lower() not in items_m1,
        f'searching for {m1} shows {m1} and hides _pbr companions: {mb_m1}',
    )
    ed.click(f'mat:{m1}', frames=10)
    applied = until('m1 applied to block', lambda: (ed.call(cmd='face', op='info').get('material') or '').lower() == m1.lower(), 15)
    check(bool(applied), f'Block 1 face has {m1}: {ed.call(cmd="face", op="info").get("material")}')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.settle(8)
    ed.shot('2_block_textured')

    # e) Save and stop editor
    save(ed)
finally:
    ed.stop()

# Reopen saved map: verify face material, edit-own card restores the set, draft build packs all 6 files, any-key packing works
ed = Ed(tag + 'b', args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.settle(10)
    ed.key('g', frames=6)
    fi = pick_face_center(ed, [0, -160, z0 + 96], [0, 90])
    check((fi.get('material') or '').lower() == m1.lower(), f'after reopen Block 1 still wears {m1}: {fi.get("material")}')

    # Open the texture's card for editing through the material browser button
    ed.click('face:browse', frames=8)
    ed.wait_rect('mat:edit_own')
    ed.click('mat:edit_own', frames=8)
    ed.wait_rect('card:create')
    c_edit = until('edit card opened', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 15) or {}
    se = c_edit.get('set') or {}
    check(
        c_edit.get('editing') == m1
        and bool(se.get('normal'))
        and se.get('normal_gl') is True
        and bool(se.get('roughness'))
        and bool(se.get('ao'))
        and bool(se.get('height'))
        and se.get('metal') is None,
        f'edit card restored the texture set after reopen: {se}',
    )
    ed.settle(6)
    ed.shot('3_reopened_card')
    ed.click('card:cancel', frames=6)
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)

    # f) Draft build: BSP holds all 6 files of the texture set
    job = run_draft_build(ed)
    check_bsp_set_pak(job, m1, 'draft build 1')

    # g) Packing by any key: hand-written anykey.vmt + anykey_extra.vtf in «Мои текстуры»
    mdir = mine_dir(ed)
    shutil.copy2(f'{mdir}/materials/{m1}.vtf', f'{mdir}/materials/anykey_extra.vtf')
    open(f'{mdir}/materials/anykey.vmt', 'w', encoding='utf-8', newline='\r\n').write(
        f'"LightmappedGeneric"\n{{\n\t"$basetexture" "{m1}"\n\t"$sometexture" "anykey_extra"\n}}\n'
    )
    ed.call(cmd='assets', op='pack_on', pack='my_textures', on=True)
    ed.settle(4)
    sel2 = ed.call(cmd='face', op='select', ray=[320, 0, z0 + 96, 0, 1, 0])
    check(sel2.get('selected') == 1, f'Block 2 face selected via ray: {sel2}')
    ed.call(cmd='face', op='material', material='anykey')
    check((ed.call(cmd='face', op='info').get('material') or '').lower() == 'anykey', 'Block 2 face has anykey')
    save(ed)

    job2 = run_draft_build(ed)
    check(job2.get('exit') == 0, f'draft build 2 (anykey): exit {job2.get("exit")} {job2.get("error")}')
    bsp2 = (job2.get('finished') or {}).get('out')
    if bsp2 and os.path.isfile(bsp2):
        pak2 = bsp_pak_names(bsp2)
        check('materials/anykey.vmt' in pak2 and 'materials/anykey_extra.vtf' in pak2, f'BSP pak holds anykey_extra.vtf: {[k for k in sorted(pak2) if "anykey" in k]}')
    else:
        check(False, f'no BSP after draft build 2: {bsp2}')
finally:
    ed.stop()

# ------------------------------------------------------------------------------------------ optional real set

real_src = os.environ.get('RH_REAL_SET')
if not real_src:
    print('skip real set (RH_REAL_SET not set)', flush=True)
elif not os.path.isdir(real_src):
    check(False, f'RH_REAL_SET is not a directory: {real_src}')
else:
    real_dir = f'{FILES}/real_set'
    shutil.rmtree(real_dir, ignore_errors=True)
    shutil.copytree(real_src, real_dir)
    real_files = sorted(
        os.path.join(real_dir, n)
        for n in os.listdir(real_dir)
        if os.path.isfile(os.path.join(real_dir, n))
    )
    real_diff = next((p for p in real_files if '_diff_' in os.path.basename(p).lower()), None)
    real_nor_gl = next((p for p in real_files if (
        any(t in ('nor', 'normal') for t in stem_tokens(p)) and any(t in ('gl', 'opengl') for t in stem_tokens(p))
    ) or any(t in ('norgl', 'normalgl', 'noropengl', 'normalopengl') for t in stem_tokens(p))), None)
    real_nor_dx = next((p for p in real_files if (
        any(t in ('nor', 'normal') for t in stem_tokens(p)) and any(t in ('dx', 'directx') for t in stem_tokens(p))
    ) or any(t in ('nordx', 'normaldx', 'nordirectx', 'normaldirectx') for t in stem_tokens(p))), None)
    real_rough = next((p for p in real_files if any(t in ('rough', 'roughness') for t in stem_tokens(p))), None)
    real_ao = next((p for p in real_files if any(t in ('ao', 'ambientocclusion') for t in stem_tokens(p))), None)
    real_disp = next((p for p in real_files if any(t in ('disp', 'displacement', 'height') for t in stem_tokens(p))), None)
    real_arm = next((p for p in real_files if 'arm' in stem_tokens(p)), None)
    real_metal = next((p for p in real_files if any(t in ('metal', 'metallic', 'metalness') for t in stem_tokens(p))), None)

    check(
        bool(real_diff and real_nor_gl and real_nor_dx and real_rough and real_ao and real_disp and real_arm),
        f'real set folder lists colour, GL/DX normals, roughness, AO, height and ARM: {[os.path.basename(p) for p in real_files]}',
    )
    if real_diff:
        real_stem = re.sub(r'[^a-z0-9]+', '_', os.path.basename(real_diff).lower().split('_diff_', 1)[0]).strip('_')
        z3 = T.Terrain(vmf).height(-320.0, 144.0) or z0
        mr = None

        ed = Ed(tag + 'r', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            ed.settle(10)
            # Third block face dedicated to the real texture set (same 256x32x192 size and camera offset as Block 1)
            ed.call(cmd='brush', op='box', lo=[-448, 128, z3], hi=[-192, 160, z3 + 192], detail=False)
            ed.call(cmd='brush', op='clear')
            ed.call(cmd='face', op='clear')
            ed.settle(4)

            ed.inp({'move': [640, 400]}, {'drag_file': real_diff}, frames=2)
            ed.inp({'drop': real_diff}, frames=8)
            rcards = until('one card for real set', lambda: ed.call(cmd='assets', op='state').get('cards'), 20) or []
            check(len(rcards) == 1, f'one card opened for real set: {len(rcards)}')
            rc = rcards[0] if rcards else {}
            rs = rc.get('set') or {}
            print(f'real set reported: image={rc.get("image")} set={rs}', flush=True)

            check(
                in_dir(rc.get('image'), real_dir)
                and base_name(rc.get('image')) == base_name(real_diff)
                and in_dir(rs.get('normal'), real_dir)
                and in_dir(rs.get('roughness'), real_dir)
                and in_dir(rs.get('ao'), real_dir)
                and in_dir(rs.get('height'), real_dir),
                f'real set card names colour, normal, roughness, AO and height from sandbox copy: {rs}',
            )

            # src/content/texset.rs (Builder::insert, MapKind::Normal): at equal resolution, DirectX beats OpenGL
            chosen_nor = base_name(rs.get('normal'))
            print(f'real set chosen normal: {chosen_nor} (normal_gl={rs.get("normal_gl")})', flush=True)
            nor_is_gl = chosen_nor == base_name(real_nor_gl)
            nor_is_dx = chosen_nor == base_name(real_nor_dx)
            check(
                (nor_is_gl ^ nor_is_dx) and (rs.get('normal_gl') is nor_is_gl),
                f'exactly one normal chosen and convention matches file: chosen={chosen_nor} normal_gl={rs.get("normal_gl")}',
            )
            check(
                nor_is_dx and rs.get('normal_gl') is False,
                f'DirectX normal preferred over OpenGL at equal resolution: chosen={chosen_nor} normal_gl={rs.get("normal_gl")}',
            )

            # src/content/texset.rs keeps separate roughness/AO and ARM together; src/content/import.rs feeds
            # MRAO G from separate roughness, MRAO B (and basetexture AO bake) from separate AO, and MRAO R
            # (metal) from ARM B-channel when no separate metal map is present.
            check(
                base_name(rs.get('roughness')) == base_name(real_rough)
                and base_name(rs.get('ao')) == base_name(real_ao)
                and base_name(rs.get('height')) == base_name(real_disp)
                and in_dir(rs.get('arm'), real_dir)
                and base_name(rs.get('arm')) == base_name(real_arm)
                and base_name(rs.get('metal')) == base_name(real_metal),
                f'real set keeps separate roughness/AO plus ARM fallback for metal: {rs}',
            )

            ed.settle(6)
            card_shot = ed.shot('4_real_card')
            print(f'real set card shot: {card_shot}', flush=True)

            ed.click('card:create', frames=8)
            mr = until('real set texture made', lambda: made(ed, real_stem), 120)
            until('worker idle after real set', lambda: ed.call(cmd='assets', op='state').get('busy') == 0, 60)
            check(bool(mr), f'real set texture made: {mr}')

            if mr:
                mdir = mine_dir(ed)
                check_set_vmts(mdir, mr, True, 'real set')

                src_size = rc.get('size') or [1024, 1024]
                want_cw, want_ch = vtf_target_side(src_size[0]), vtf_target_side(src_size[1])
                col_r = parse_vtf(f'{mdir}/materials/{mr}.vtf')
                print(f'real set colour .vtf: {col_r["w"]}x{col_r["h"]} fmt={col_r["format"]} mips={col_r["mips"]}', flush=True)
                want_col_mips = int(math.log2(max(want_cw, want_ch))) + 1
                check(
                    col_r['w'] == want_cw and col_r['h'] == want_ch and col_r['mips'] == want_col_mips,
                    f'real set colour .vtf matches target_side({src_size[0]}x{src_size[1]})={want_cw}x{want_ch} with full mip chain: {col_r["w"]}x{col_r["h"]} mips={col_r["mips"]}',
                )

                nor_r = parse_vtf(f'{mdir}/materials/{mr}_normal.vtf')
                want_nor_mips = int(math.log2(max(nor_r['w'], nor_r['h']))) + 1
                check(
                    nor_r['format'] == 12
                    and (nor_r['flags'] & 0x80) == 0x80
                    and (nor_r['flags'] & 0x2000) == 0x2000
                    and 0 < nor_r['w'] <= 1024 and 0 < nor_r['h'] <= 1024
                    and nor_r['mips'] == want_nor_mips,
                    f'real set _normal.vtf header: fmt={nor_r["format"]} flags=0x{nor_r["flags"]:x} {nor_r["w"]}x{nor_r["h"]} mips={nor_r["mips"]} (want {want_nor_mips})',
                )

                norh_r = parse_vtf(f'{mdir}/materials/{mr}_normalh.vtf')
                check(
                    norh_r['format'] == 12
                    and (norh_r['flags'] & 0x80) == 0x80
                    and (norh_r['flags'] & 0x2000) == 0x2000
                    and norh_r['w'] == nor_r['w'] and norh_r['h'] == nor_r['h']
                    and norh_r['mips'] == want_nor_mips,
                    f'real set _normalh.vtf matches _normal size: fmt={norh_r["format"]} {norh_r["w"]}x{norh_r["h"]} mips={norh_r["mips"]}',
                )

                mrao_r = parse_vtf(f'{mdir}/materials/{mr}_mrao.vtf')
                want_mrao_mips = int(math.log2(max(mrao_r['w'], mrao_r['h']))) + 1
                check(
                    mrao_r['format'] == 3
                    and 0 < mrao_r['w'] <= 512 and 0 < mrao_r['h'] <= 512
                    and mrao_r['mips'] == want_mrao_mips,
                    f'real set _mrao.vtf BGR888 <=512 with full mip chain: fmt={mrao_r["format"]} {mrao_r["w"]}x{mrao_r["h"]} mips={mrao_r["mips"]} (want {want_mrao_mips})',
                )
                check(not os.path.exists(f'{mdir}/materials/{mr}_height.vtf'), 'real set writes no separate _height.vtf')

                # Compare sampled _mrao.vtf pixels against source roughness and AO PNGs at matching relative positions
                rough_png, rough_err = read_png(real_rough) if real_rough else (None, 'missing roughness file')
                ao_png, ao_err = read_png(real_ao) if real_ao else (None, 'missing AO file')
                if rough_png is None or ao_png is None:
                    print(f'note: skip real set MRAO pixel comparison (rough={rough_err}, ao={ao_err})', flush=True)
                else:
                    mw, mh = mrao_r['w'], mrao_r['h']
                    rel_pts = [(0.15, 0.20), (0.37, 0.62), (0.55, 0.35), (0.78, 0.80), (0.25, 0.75), (0.82, 0.18)]
                    samples = []
                    for (u, v) in rel_pts:
                        mx, my = min(mw - 1, int(u * mw)), min(mh - 1, int(v * mh))
                        got_m, got_r, got_ao = bgr_pixel(mrao_r, mx, my)
                        exp_r = png_region_luma(rough_png, mx, my, mw, mh)
                        exp_ao = png_region_luma(ao_png, mx, my, mw, mh)
                        samples.append((mx, my, (got_m, got_r, got_ao), exp_r, exp_ao))
                    mrao_px_ok = all(
                        abs(got[1] - exp_r) <= 40 and abs(got[2] - exp_ao) <= 40
                        for (_mx, _my, got, exp_r, exp_ao) in samples
                    )
                    check(mrao_px_ok, f'real set _mrao.vtf samples match source roughness/AO within 40/255: {samples}')

                # Apply real-set texture to Block 3 face with real input, capture view, save
                ed.key('g', frames=6)
                fi3 = pick_face_center(ed, [-320, -160, z3 + 96], [0, 90])
                check(fi3.get('selected') == 1, f'Block 3 face picked: {fi3}')
                ed.click('face:browse', frames=8)
                ed.wait_rect('mat:search')
                ed.click('mat:search', frames=4)
                ed.ctrl('a', frames=4)
                ed.key('Backspace', frames=4)
                ed.inp({'text': mr}, frames=6)
                until(
                    'real set material listed in browser',
                    lambda: mr.lower() in [x.lower() for x in (((ed.call(cmd='ui') or {}).get('mat_browser') or {}).get('items') or [])],
                    15,
                )
                ed.click(f'mat:{mr}', frames=10)
                applied_r = until('real set applied to block', lambda: (ed.call(cmd='face', op='info').get('material') or '').lower() == mr.lower(), 15)
                check(bool(applied_r), f'Block 3 face has {mr}: {ed.call(cmd="face", op="info").get("material")}')
                ed.key('Escape', frames=4)
                ed.key('Escape', frames=4)
                ed.settle(8)
                view_shot = ed.shot('5_real_view')
                print(f'real set view shot: {view_shot}', flush=True)
                save(ed)
        finally:
            ed.stop()

        if mr:
            ed = Ed(tag + 'rb', args=[vmf], scale=scale)
            try:
                ed.wait_loaded()
                ed.settle(10)
                ed.key('g', frames=6)
                fi3 = pick_face_center(ed, [-320, -160, z3 + 96], [0, 90])
                check((fi3.get('material') or '').lower() == mr.lower(), f'after reopen Block 3 still wears {mr}: {fi3.get("material")}')
                ed.key('Escape', frames=4)
                ed.key('Escape', frames=4)
                job_r = run_draft_build(ed)
                check_bsp_set_pak(job_r, mr, 'draft build (real set)')
            finally:
                ed.stop()

finish()
