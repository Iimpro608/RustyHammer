"""Ground blends carry normal maps: a new grass map painted with an own relief texture writes a WorldVertexTransition
blend beside the map with $bumpmap and $bumpmap2 (the texture's normal and either the grass material's normal or the
map's shared flat_normal.vtf). Reopened, the squares keep the blend and the file is unchanged; a draft build packs the
blend, the colour texture, its normal map and the flat map (if used) into the BSP. Overwriting the blend with old
colour-only text moves only the sides touched by the next paint stroke to a new bumped blend while leaving the old
file and untouched sides as they are, and a build leaves the overwritten blend and map file unchanged.

    python -I scripts/checks/terr_normal.py   (WF_EXE, RH_ASSETS_SB, WF_SCALE, RH_LAYOUT=full)"""
import glob, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa
import terrain_h as T

scale = float(os.environ.get('WF_SCALE') or 1.0)
tag = f'tn{int(scale * 100)}{"f" if not SIMPLE else "s"}'
install_copy()
for d in ('/packs', '/out', '/autosave', '/maps', '/lad', '/files'):
    shutil.rmtree(W + d, ignore_errors=True)
os.makedirs(MAPS, exist_ok=True)
pic = png(f'{FILES}/redtile.png', 128, 128, brick)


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
wall_diff = png(f'{SET1}/wallset_diff.png', 128, 128, dirt)
wall_nor = png(f'{SET1}/wallset_nor_gl.png', 128, 128, lambda x, y: normal_from_height(x, y, 128, 128, True))
wall_rough = png(f'{SET1}/wallset_rough.png', 128, 128, rough_grad)
wall_ao = png(f'{SET1}/wallset_ao.png', 128, 128, ao_brick)
wall_disp = png(f'{SET1}/wallset_disp.png', 128, 128, disp_px)


def until(what, pred, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    check(False, f'timed out: {what}')
    return None


def tt(ed):
    return (ed.call(cmd='ui') or {}).get('terrain_tool') or {}


def sides(path):
    """Ground squares of the file: (material, vertex positions, alphas)."""
    text = open(path, encoding='utf-8').read()
    out = []
    for m in re.finditer(r'\n(\t+)side\r?\n\1\{\r?\n(.*?)\r?\n\1\}\r?\n', text, re.S):
        s = m.group(2).replace('\r\n', '\n')
        if 'dispinfo' not in s:
            continue
        p = T.Patch(s)
        mat = re.search(r'"material" "([^"]+)"', s).group(1).upper()
        al = [x for r in T._rows(s, 'alphas') for x in r]
        pos = [p.pos[r][c] for r in range(p.n) for c in range(p.n)]
        out.append((mat, pos, al))
    return out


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


def open_paint(ed):
    def in_paint():
        u = ed.call(cmd='ui') or {}
        return u.get('tool') == 'Terrain' and (u.get('terrain_tool') or {}).get('brush') == 'paint'
    if in_paint():
        return
    ed.key('3', frames=6)
    if in_paint():
        return
    # a non-paint last ground tool folds the group column; a second press unfolds it before clicking
    if (ed.call(cmd='ui') or {}).get('tool') == 'Terrain':
        ed.key('3', frames=6)
    ed.click('tool:Красить', frames=8)
    until('paint brush active', in_paint, 10)


def _dx95_applies(name):
    return name.lower() in (
        'replace', 'insert', '>=dx90', '>dx90', '>=dx95', '<=dx95', '==dx95',
        'lightmappedgeneric_dx9', 'worldvertextransition_dx9',
    )


def _parse_block(toks, i):
    kv = {}
    while i < len(toks):
        is_brace, val = toks[i]
        if is_brace and val == '}':
            return kv, i + 1
        key = val
        i += 1
        if i >= len(toks):
            break
        if toks[i] == (True, '}'):
            return kv, i + 1
        if toks[i] == (True, '{'):
            sub, i = _parse_block(toks, i + 1)
            if _dx95_applies(key):
                kv.update(sub)
        else:
            kv[key.lower()] = toks[i][1]
            i += 1
    return kv, i


def vmt_parse(text):
    """Top-level shader name and DX95 key-values (lowercase keys) of a VMT."""
    raw = re.sub(r'//[^\n]*', '', text.lstrip('\ufeff'))
    toks = []
    for q, b, u in re.findall(r'"([^"]*)"|([{}])|([^\s"{}]+)', raw):
        if b:
            toks.append((True, b))
        elif u:
            toks.append((False, u))
        else:
            toks.append((False, q))
    if len(toks) < 2 or toks[1] != (True, '{'):
        return '', {}
    kv, _ = _parse_block(toks, 2)
    return toks[0][1].lower(), kv


def vmt_kv(text):
    """Plain DX95 key-values of a VMT as lowercase key -> value."""
    return vmt_parse(text)[1]


def game_read(path):
    try:
        return hl2_file(path)
    except KeyError:
        gmod_vpk = os.path.dirname(HL2) + '/garrysmod/garrysmod_dir.vpk'
        if os.path.isfile(gmod_vpk):
            v = Vpk(gmod_vpk)
            if path.lower() in v.files:
                return v.read(path)
        return None


def game_vmt(mat, depth=0):
    if depth > 6:
        return '', {}
    m = mat.replace('\\', '/').lower().removeprefix('materials/').removesuffix('.vmt')
    raw = game_read(f'materials/{m}.vmt')
    if raw is None:
        return '', {}
    shader, kv = vmt_parse(raw.decode('latin1'))
    if shader == 'patch' and 'include' in kv:
        inc_sh, inc_kv = game_vmt(kv['include'], depth + 1)
        inc_kv.update({k: v for k, v in kv.items() if k != 'include'})
        return inc_sh, inc_kv
    return shader, kv


def _bump_from_kv(kv, second=False):
    if kv.get('$ssbump', '').strip().lower() in ('1', 'true'):
        return None
    raw = (kv.get('$bumpmap2') or '') if second else (kv.get('$bumpmap') or kv.get('$normalmap') or '')
    bump = raw.strip().replace('\\', '/').lower().removeprefix('materials/').removesuffix('.vtf')
    if not bump or game_read(f'materials/{bump}.vtf') is None:
        return None
    return bump


def stock_normal(tex):
    """Ordinary normal map of a stock game material, or None when absent or $ssbump."""
    shader, kv = game_vmt(tex)
    if shader:
        if not (shader == 'lightmappedgeneric' or shader.startswith('lightmappedgeneric_') or 'worldvertextransition' in shader):
            return None
        return _bump_from_kv(kv, second=False)
    # Match layer_for_tex fallback when the base texture has no standalone .vmt
    bsh, bkv = game_vmt('nature/blenddirtgrass001a')
    if 'worldvertextransition' in bsh:
        want = tex.replace('\\', '/').lower().removeprefix('materials/').removesuffix('.vtf')
        for key, second in (('$basetexture', False), ('$basetexture2', True)):
            t = bkv.get(key, '').strip().replace('\\', '/').lower().removeprefix('materials/').removesuffix('.vtf')
            if t == want:
                return _bump_from_kv(bkv, second=second)
    return None


vmt_path = saved_text = flat_rel = ''
flat_used = False

ed = Ed(tag, args=('--start',), scale=scale)
try:
    ed.settle(5)
    ed.call(cmd='new_map', name='krasim', size='small', ground='grass', time='day', dir=MAPS, force=True)
    ed.wait_loaded()
    ed.settle(20)
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}», scale {scale}')
    vmf = ed.call(cmd='app', op='state').get('map')

    # an own texture from a picture with «Объёмная поверхность» on
    ed.inp({'move': [640, 400]}, {'drag_file': pic}, frames=2)
    ed.inp({'drop': pic}, frames=8)
    c = until('the card', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    ed.call(cmd='assets', op='card', id=c['id'], title='redtile', usage='wall', relief=True)
    ed.click('card:create', frames=8)
    ed.shot('0_create_clicked')
    own = until('own texture made', lambda: made(ed, 'redtile'), 90)
    until('asset worker idle', lambda: ed.call(cmd='assets', op='state').get('busy', 0) == 0, 30)
    check(bool(own), f'own texture made: {own}')
    pack_dir = mine_dir(ed)
    own_vmt = open(f'{pack_dir}/materials/{own}.vmt', encoding='utf-8').read()
    own_normal = f'{own}_normal'.lower()
    check(vmt_kv(own_vmt).get('$bumpmap', '').lower() == own_normal, f'own material names its normal: {vmt_kv(own_vmt).get("$bumpmap")}')
    check(os.path.isfile(f'{pack_dir}/materials/{own_normal}.vtf'), f'own normal .vtf exists on disk: {own_normal}')
    ed.call(cmd='brush', op='clear')
    ed.call(cmd='face', op='clear')
    ed.key('Escape', frames=4)

    open_paint(ed)
    z0 = T.Terrain(vmf).height(0.0, 0.0) or 0.0
    ed.call(cmd='camera', pos=[0, 0, z0 + 2600], ang=[89.9, 90])
    ed.settle(12)
    before_tiles = [s[0] for s in tt(ed).get('swatches') or []]
    check(len(before_tiles) > 0 and own not in before_tiles, f'the palette has its ready tiles: {len(before_tiles)}')

    # «Другая…» → the usual material window → the own texture. The tool card is a scroll: the tile after the
    # palette may lie below the window's edge
    win_h = 800 / scale
    r = ed.wait_rect('paint:other')
    for _ in range(40):
        if r[1] <= win_h * 0.3:
            break
        ed.inp({'move': [(r[0] + r[2]) / 2, win_h * 0.3]}, {'wheel': -1}, frames=4)
        r = ed.rect('paint:other') or r
    ed.settle(6)
    r = ed.rect('paint:other') or r
    print('   «Другая…» at', [round(x) for x in r], flush=True)
    ed.click_at((r[0] + r[2]) / 2, r[1] + 20, frames=8)
    ed.shot('1_other_clicked')
    ed.wait_rect('mat:search')
    ed.shot('1_browser')
    ed.click(f'mat:{own}', frames=10)
    tex = until('in hand', lambda: tt(ed).get('swatch') if tt(ed).get('swatch') not in before_tiles else None, 15)
    tiles = [s[0] for s in tt(ed).get('swatches') or []]
    check(bool(tex) and tiles and tiles[0] == tex, f'the picked texture is in hand and the first tile: {tex}, tiles {tiles[:3]}')
    check(ed.rect('mat:search') is None, 'the material window closed on the pick')
    pal = ed.call(cmd='disp', op='palette')
    check([own] == [x[1] for x in pal.get('extras') or []], f'the palette of this map lists it: {pal.get("extras")}')

    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def at(sx, sy):
        for _ in range(5):
            ed.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
            p = tt(ed).get('at')
            if p is not None:
                return p
            ed.settle(4)
        raise RuntimeError('no ground under the cursor')
    # small steps: in «Простой» at 1.25 the view is narrow and the key hints cover its lower left
    a0, ax, ay = at(cx, cy), at(cx + 80, cy), at(cx, cy - 80)
    m = [[(ax[0] - a0[0]) / 80, (ay[0] - a0[0]) / -80], [(ax[1] - a0[1]) / 80, (ay[1] - a0[1]) / -80]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        return [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def ground(s):
        return [a0[0] + m[0][0] * (s[0] - cx) + m[0][1] * (s[1] - cy), a0[1] + m[1][0] * (s[0] - cx) + m[1][1] * (s[1] - cy)]
    # the stroke a little below the middle of the view: the tool chip and the light switch float over its upper
    # left, the key hints over its lower left, the map's markers sit at its middle
    ys = v[1] + 0.62 * (v[3] - v[1])
    A, B = ground([cx - 0.35 * (cx - v[0]), ys]), ground([cx + 0.35 * (v[2] - cx), ys])
    Y, X0, HALF = (A[1] + B[1]) / 2, (A[0] + B[0]) / 2, abs(B[0] - A[0]) / 2
    print(f'   stroke on the ground: y {Y:.0f}, x {X0 - HALF:.0f}..{X0 + HALF:.0f}', flush=True)
    save(ed)
    ed.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    ed.settle(10)
    shot0 = ed.shot('2_before')
    undo0 = ed.call(cmd='status').get('undo', 0)
    sa, sb = scr((X0 - HALF, Y)), scr((X0 + HALF, Y))
    n = 40
    ed.inp({'move': sa}, {'sleep': 120}, {'press': 'left'},
           *[x for k in range(1, n + 1) for x in ({'move': [sa[0] + (sb[0] - sa[0]) * k / n, sa[1] + (sb[1] - sa[1]) * k / n]}, {'sleep': 30})],
           {'release': 'left'}, {'sleep': 200}, frames=4)
    until('the stroke is a step', lambda: ed.call(cmd='status').get('undo', 0) > undo0, 10)
    t = tt(ed)
    print(f'   brush {t.get("brush")}, dabs {t.get("dabs")}, ask {t.get("ask")}, at {t.get("at")}, view {v}, from {sa} to {sb}', flush=True)
    check(not tt(ed).get('note'), f'nothing refused: {tt(ed).get("note")}')
    ed.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    ed.settle(10)
    shot1 = ed.shot('3_after')
    save(ed)

    # the blend beside the map: grass kept, the own texture second, plus $bumpmap and $bumpmap2
    folder = os.path.dirname(vmf)
    vmts = [p for p in glob.glob(folder + '/**/materials/rh_*/blend_*.vmt', recursive=True) if not p.lower().endswith('_pbr.vmt')]
    check(len(vmts) == 1, f'one blend of the map written beside it: {vmts}')
    blend = text = ''
    if vmts:
        vmt_path = vmts[0]
        saved_text = open(vmt_path, encoding='utf-8', newline='').read()
        text = saved_text
        content_root = vmt_path.replace('\\', '/').split('/materials/', 1)[0]
        blend = vmt_path.replace('\\', '/').split('/materials/', 1)[1][:-4].upper()
        own_dir = blend.lower().split('/')[0]
        b2 = re.search(r'"\$basetexture2" "([^"]+)"', text)
        check('worldvertextransition' in text.lower() and b2 and b2.group(1).lower() == tex.lower(), f'it is a two-texture blend with the own texture: {text.split()[0]} {b2 and b2.group(1)}')
        check('$ssbump' not in saved_text.lower(), 'stock blend writes no $ssbump key')
        check('>=dx120' not in saved_text.lower() and not os.path.exists(vmt_path[:-4] + '_pbr.vmt'), 'non-PBR blend writes no >=DX120 block and no _pbr companion')
        kv = vmt_kv(saved_text)
        base1, base2 = kv.get('$basetexture', '').lower(), kv.get('$basetexture2', '').lower()
        n1, n2 = kv.get('$bumpmap', '').lower(), kv.get('$bumpmap2', '').lower()
        check(tex.lower() in (base1, base2), f'blend names the painted texture: {base1} / {base2}')
        if base2 == tex.lower():
            grass_tex, grass_bump, own_bump = base1, n1, n2
        else:
            grass_tex, grass_bump, own_bump = base2, n2, n1
        check(own_bump == own_normal, f'blend names the texture normal ({own_normal}): got {own_bump}')
        expected_grass_bump = stock_normal(grass_tex)
        flat_rel = f'{own_dir}/flat_normal'
        flat_used = expected_grass_bump is None
        if flat_used:
            check(grass_bump == flat_rel, f'grass has no normal -> blend names flat map ({flat_rel}): got {grass_bump}')
            check(os.path.isfile(f'{content_root}/materials/{flat_rel}.vtf'), f'flat normal .vtf exists on disk: {flat_rel}')
        else:
            check(grass_bump == expected_grass_bump, f'grass has normal ({expected_grass_bump}) -> blend names it: got {grass_bump}')
        for key in ('$basetexture', '$basetexture2', '$bumpmap', '$bumpmap2'):
            tname = kv.get(key, '').lower()
            rel = f'materials/{tname}.vtf'
            exists = (os.path.isfile(f'{content_root}/{rel}') or os.path.isfile(f'{pack_dir}/{rel}') or game_read(rel) is not None)
            check(bool(tname) and exists, f'{key} texture exists ({rel})')
    sq = sides(vmf)
    on = [s for s in sq if s[0] == blend]
    mid = [a for (mt, pos, al) in on for (p, a) in zip(pos, al) if abs(p[1] - Y) < 40 and abs(p[0] - X0) < HALF * 0.5]
    check(len(on) > 0, f'squares under the stroke took that blend: {len(on)} of {len(sq)}')
    check(bool(mid) and max(mid) >= 128, f'their alphas moved to the own texture at the stroke middle: up to {round(max(mid)) if mid else None}')
    far = [s for s in sq if s[0] == blend and all(abs(p[1] - Y) > 700 for p in s[1])]
    check(not far, f'squares far from the stroke kept their material: {len(far)}')

    # on screen: the stroke turned to the texture's red
    c0, c1 = scr((X0 - HALF * 0.4, Y)), scr((X0 + HALF * 0.4, Y))
    k = scale
    box_ = (min(c0[0], c1[0]) * k, ((c0[1] + c1[1]) / 2 - 6) * k, max(c0[0], c1[0]) * k, ((c0[1] + c1[1]) / 2 + 6) * k)
    m0, m1 = mean_rgb(shot0, box_), mean_rgb(shot1, box_)
    red = lambda c: c[0] - c[1]
    print(f'   at the stroke: {[round(x) for x in m0]} -> {[round(x) for x in m1]}', flush=True)
    check(red(m1) - red(m0) >= 30, f'on screen the stroke is red now (red over green {red(m0):.0f} -> {red(m1):.0f})')
finally:
    ed.stop()

# --- the editor started again on the saved file
ed = Ed(tag + 'b', args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.settle(10)
    open_paint(ed)
    ed.settle(10)
    tiles = [s[0] for s in tt(ed).get('swatches') or []]
    check(tex in tiles and tiles[0] == tex, f'after open the texture is still the first tile: {tiles[:3]}')
    sq = sides(vmf)
    check(any(s[0] == blend for s in sq), 'after open the squares keep the blend')
    if vmt_path:
        check(open(vmt_path, encoding='utf-8', newline='').read() == saved_text, 'after open the blend file is unchanged')
    pal = ed.call(cmd='disp', op='palette')
    check(any(p[0].upper() == blend and p[2].lower() == tex.lower() for p in pal['pairs']), f'the editor knows the blend: {blend}')
    ed.shot('4_reopened')

    tiles_b = [x for x in ed.rects() if 'Собрать' in x]
    ed.inp({'key': 'F9'}, frames=2) if not tiles_b else ed.click(tiles_b[0], frames=6)
    ed.shot('4_build_clicked')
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
    check(job.get('exit') == 0, f'draft build with the game\'s compilers: exit {job.get("exit")} {job.get("error")}')
    bsp = (job.get('finished') or {}).get('out')
    if bsp and os.path.isfile(bsp):
        pak = bsp_pak_names(bsp)
        bl = f'materials/{blend.lower()}.vmt'
        check(bl in pak, f'the BSP carries the blend: {bl}')
        check(f'materials/{tex.lower()}.vtf' in pak, f'and the own texture: materials/{tex.lower()}.vtf ({sorted(pak)[:6]})')
        check(f'materials/{own_normal}.vtf' in pak, f'and the own normal: materials/{own_normal}.vtf')
        if flat_used:
            check(f'materials/{flat_rel}.vtf' in pak, f'and the flat normal: materials/{flat_rel}.vtf')
        check(blend.lower() in bsp_texdata_names(bsp), 'the compiled ground uses the blend')
    else:
        check(False, f'no BSP: {bsp}')

    if vmt_path:
        # case 1: overwrite with old colour-only text, paint one more stroke -> touched sides move to a new blend
        # with bump keys, old file stays byte-identical and untouched far sides keep their old material
        strip_keys = (
            '"$bumpmap"', '"$bumpmap2"', '"$bumptransform"', '"$bumptransform2"', '"$ssbump"',
            '"$envmap"', '"$envmaptint"', '"$normalmapalphaenvmapmask"', '"$basealphaenvmapmask"',
            '"$basetexturenoenvmap"', '"$basetexture2noenvmap"',
        )
        legacy = ''.join(l for l in saved_text.splitlines(True) if not any(k in l.lower() for k in strip_keys))
        open(vmt_path, 'wb').write(legacy.encode('utf-8'))
        check('$bumpmap' not in open(vmt_path, encoding='utf-8').read().lower(), 'blend overwritten with old colour-only text')
        sq_before_refresh = sides(vmf)

        ed.shot('5_before_job_close')
        ed.wait_rect('job:close')
        ed.click('job:close', frames=6)
        ed.shot('5_job_closed')
        until('build window closed', lambda: ed.rect('job:close') is None and not ed.call(cmd='compile', op='status').get('job'), 10)
        ed.settle(6)

        tiles2 = [s[0] for s in tt(ed).get('swatches') or []]
        sw_idx = tiles2.index(tex) if tex in tiles2 else 0
        if tt(ed).get('swatch') != tex:
            win_h = 800 / scale
            r = ed.wait_rect(f'paint:swatch:{sw_idx}')
            for _ in range(40):
                if r[1] <= win_h * 0.3:
                    break
                ed.inp({'move': [(r[0] + r[2]) / 2, win_h * 0.3]}, {'wheel': -1}, frames=4)
                r = ed.rect(f'paint:swatch:{sw_idx}') or r
            ed.settle(6)
            r = ed.rect(f'paint:swatch:{sw_idx}') or r
            print(f'   swatch {sw_idx} at', [round(x) for x in r], flush=True)
            ed.click_at((r[0] + r[2]) / 2, r[1] + 20, frames=8)
            ed.shot('5_swatch_clicked')
            until('swatch selected again', lambda: tt(ed).get('swatch') == tex, 15)

        ed.call(cmd='camera', pos=[0, 0, z0 + 2600], ang=[89.9, 90])
        ed.settle(12)
        v = ed.view()
        cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

        def at(sx, sy):
            for _ in range(5):
                ed.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                p = tt(ed).get('at')
                if p is not None:
                    return p
                ed.settle(4)
            raise RuntimeError('no ground under the cursor')
        a0, ax, ay = at(cx, cy), at(cx + 80, cy), at(cx, cy - 80)
        m = [[(ax[0] - a0[0]) / 80, (ay[0] - a0[0]) / -80], [(ax[1] - a0[1]) / 80, (ay[1] - a0[1]) / -80]]
        det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

        def scr(p):
            return [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                    cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

        undo_r = ed.call(cmd='status').get('undo', 0)
        sa, sb = scr((X0 - HALF, Y)), scr((X0 + HALF, Y))
        n = 40
        ed.inp({'move': sa}, {'sleep': 120}, {'press': 'left'},
               *[x for k in range(1, n + 1) for x in ({'move': [sa[0] + (sb[0] - sa[0]) * k / n, sa[1] + (sb[1] - sa[1]) * k / n]}, {'sleep': 30})],
               {'release': 'left'}, {'sleep': 200}, frames=4)
        ed.shot('6_after_refresh_stroke')
        until('refresh paint stroke is a step', lambda: ed.call(cmd='status').get('undo', 0) > undo_r, 10)

        def find_new_blend():
            xs = [
                p for p in glob.glob(folder + '/**/materials/rh_*/blend_*.vmt', recursive=True)
                if not p.lower().endswith('_pbr.vmt') and os.path.normcase(p) != os.path.normcase(vmt_path)
            ]
            return xs[0] if xs else None
        vmt_new = until('new blend created by paint stroke', find_new_blend, 15)
        check(bool(vmt_new), f'paint stroke wrote a new blend file: {vmt_new}')
        check(open(vmt_path, 'rb').read() == legacy.encode('utf-8'), 'old colour-only blend file was left byte-identical on disk')
        blend_new = ''
        if vmt_new:
            new_text = open(vmt_new, encoding='utf-8', newline='').read()
            new_kv = vmt_kv(new_text)
            blend_new = vmt_new.replace('\\', '/').split('/materials/', 1)[1][:-4].upper()
            check('$bumpmap' in new_kv and '$bumpmap2' in new_kv and new_text == saved_text,
                  f'new blend carries up-to-date bump keys: {new_kv}')
        save(ed)
        sq_after_refresh = sides(vmf)
        if blend_new:
            on_new = [s for s in sq_after_refresh if s[0] == blend_new]
            check(len(on_new) > 0, f'touched sides moved to the new blend ({blend_new}): {len(on_new)}')
            far_changed = [
                i for i, (sb_i, sa_i) in enumerate(zip(sq_before_refresh, sq_after_refresh))
                if all(abs(p[1] - Y) > 700 for p in sa_i[1]) and sa_i[0] != sb_i[0]
            ]
            check(not far_changed, f'untouched far sides kept their old material: {len(far_changed)}')

        # case 2: overwrite the active blend with old colour-only text, start draft build -> leaves blend and map unchanged
        target_vmt = vmt_new or vmt_path
        target_blend = blend_new or blend
        vmf_before_build2 = open(vmf, 'rb').read()
        open(target_vmt, 'wb').write(legacy.encode('utf-8'))
        check('$bumpmap' not in open(target_vmt, encoding='utf-8').read().lower(), 'blend overwritten again before build')
        tiles_b = [x for x in ed.rects() if 'Собрать' in x]
        ed.inp({'key': 'F9'}, frames=2) if not tiles_b else ed.click(tiles_b[0], frames=6)
        ed.shot('7_build2_clicked')
        ed.wait_rect('build:go')
        if ed.rect('build:mode:draft'):
            ed.click('build:mode:draft')
        ed.click('build:go', frames=6)
        job2 = {}
        t0 = time.time()
        while time.time() - t0 < 900:
            job2 = ed.call(cmd='compile', op='status').get('job') or {}
            if job2 and not job2.get('running'):
                break
            time.sleep(1)
        check(job2.get('exit') == 0, f'second draft build after stale blend succeeded: exit {job2.get("exit")} {job2.get("error")}')
        check(open(target_vmt, 'rb').read() == legacy.encode('utf-8'), 'draft build left overwritten blend file bytes unchanged')
        check(open(vmf, 'rb').read() == vmf_before_build2, 'draft build left map file unchanged')
        check(not ed.call(cmd='status').get('unsaved'), 'draft build did not dirty the map')
        bsp2 = (job2.get('finished') or {}).get('out')
        if bsp2 and os.path.isfile(bsp2):
            pak2 = bsp_pak_names(bsp2)
            bl = f'materials/{target_blend.lower()}.vmt'
            check(bl in pak2, f'blend packed into second BSP: {bl}')
            check(pak2.get(bl) == open(target_vmt, 'rb').read(), 'packed blend bytes in second BSP equal disk bytes')
        else:
            check(False, f'no second BSP: {bsp2}')

        # --- Stage 2: own texture from a set of maps -> stock blend + PBR_Brush companion + all files packed
        ed.wait_rect('job:close')
        ed.click('job:close', frames=6)
        until('second build window closed', lambda: ed.rect('job:close') is None and not ed.call(cmd='compile', op='status').get('job'), 10)
        ed.settle(6)

        ed.inp({'move': [640, 400]}, {'drag_file': wall_diff}, frames=2)
        ed.inp({'drop': wall_diff}, frames=8)
        c2 = until('set texture card', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
        check(bool(c2 and c2.get('set')), f'set card detected sibling maps: {c2 and c2.get("set")}')
        if c2:
            ed.call(cmd='assets', op='card', id=c2['id'], title='wallset', usage='wall')
            ed.click('card:create', frames=8)
        own2 = until('set own texture made', lambda: made(ed, 'wallset'), 90)
        until('asset worker idle after set', lambda: ed.call(cmd='assets', op='state').get('busy', 0) == 0, 30)
        check(bool(own2), f'own texture from set made: {own2}')
        pack_dir2 = mine_dir(ed)
        own2_normal = f'{own2}_normal'.lower()
        own2_normalh = f'{own2}_normalh'.lower()
        own2_mrao = f'{own2}_mrao'.lower()
        check(os.path.isfile(f'{pack_dir2}/materials/{own2}_pbr.vmt'), f'set texture has _pbr.vmt: {own2}_pbr')
        check(os.path.isfile(f'{pack_dir2}/materials/{own2_normal}.vtf'), f'set texture has stock normal: {own2_normal}')
        check(os.path.isfile(f'{pack_dir2}/materials/{own2_normalh}.vtf'), f'set texture has height normal: {own2_normalh}')
        check(os.path.isfile(f'{pack_dir2}/materials/{own2_mrao}.vtf'), f'set texture has MRAO: {own2_mrao}')
        ed.call(cmd='brush', op='clear')
        ed.call(cmd='face', op='clear')
        ed.key('Escape', frames=4)

        open_paint(ed)
        ed.call(cmd='camera', pos=[0, 0, z0 + 2600], ang=[89.9, 90])
        ed.settle(12)
        before_tiles2 = [s[0] for s in tt(ed).get('swatches') or []]
        win_h = 800 / scale
        r = ed.wait_rect('paint:other')
        for _ in range(40):
            if r[1] <= win_h * 0.3:
                break
            ed.inp({'move': [(r[0] + r[2]) / 2, win_h * 0.3]}, {'wheel': -1}, frames=4)
            r = ed.rect('paint:other') or r
        ed.settle(6)
        r = ed.rect('paint:other') or r
        ed.click_at((r[0] + r[2]) / 2, r[1] + 20, frames=8)
        ed.wait_rect('mat:search')
        ed.click(f'mat:{own2}', frames=10)
        tex2 = until('set texture in hand', lambda: tt(ed).get('swatch') if tt(ed).get('swatch') not in before_tiles2 else None, 15)
        check(bool(tex2), f'set texture picked in paint palette: {tex2}')

        v = ed.view()
        cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

        def at2(sx, sy):
            for _ in range(5):
                ed.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                p = tt(ed).get('at')
                if p is not None:
                    return p
                ed.settle(4)
            raise RuntimeError('no ground under the cursor (stage 2)')
        a0, ax, ay = at2(cx, cy), at2(cx + 80, cy), at2(cx, cy - 80)
        m2 = [[(ax[0] - a0[0]) / 80, (ay[0] - a0[0]) / -80], [(ax[1] - a0[1]) / 80, (ay[1] - a0[1]) / -80]]
        det2 = m2[0][0] * m2[1][1] - m2[0][1] * m2[1][0]

        def scr2(p):
            return [cx + (m2[1][1] * (p[0] - a0[0]) - m2[0][1] * (p[1] - a0[1])) / det2,
                    cy + (-m2[1][0] * (p[0] - a0[0]) + m2[0][0] * (p[1] - a0[1])) / det2]

        def ground2(s):
            return [a0[0] + m2[0][0] * (s[0] - cx) + m2[0][1] * (s[1] - cy), a0[1] + m2[1][0] * (s[0] - cx) + m2[1][1] * (s[1] - cy)]
        # paint on fresh grass well above Stage 1's stroke
        ys2 = v[1] + 0.30 * (v[3] - v[1])
        A2, B2 = ground2([cx - 0.35 * (cx - v[0]), ys2]), ground2([cx + 0.35 * (v[2] - cx), ys2])
        Y2, X2, HALF2 = (A2[1] + B2[1]) / 2, (A2[0] + B2[0]) / 2, abs(B2[0] - A2[0]) / 2
        undo2 = ed.call(cmd='status').get('undo', 0)
        sa2, sb2 = scr2((X2 - HALF2, Y2)), scr2((X2 + HALF2, Y2))
        n = 40
        ed.inp({'move': sa2}, {'sleep': 120}, {'press': 'left'},
               *[x for k in range(1, n + 1) for x in ({'move': [sa2[0] + (sb2[0] - sa2[0]) * k / n, sa2[1] + (sb2[1] - sa2[1]) * k / n]}, {'sleep': 30})],
               {'release': 'left'}, {'sleep': 200}, frames=4)
        until('stage 2 paint step', lambda: ed.call(cmd='status').get('undo', 0) > undo2, 10)
        ed.shot('8_after_set_stroke')
        save(ed)

        prev_vmts = {os.path.normcase(p) for p in (vmt_path, vmt_new) if p}
        vmts2 = [
            p for p in glob.glob(folder + '/**/materials/rh_*/blend_*.vmt', recursive=True)
            if not p.lower().endswith('_pbr.vmt') and os.path.normcase(p) not in prev_vmts
        ]
        check(len(vmts2) == 1, f'one new blend written for set texture: {vmts2}')
        if vmts2:
            vmt2_path = vmts2[0]
            saved2 = open(vmt2_path, encoding='utf-8', newline='').read()
            blend2 = vmt2_path.replace('\\', '/').split('/materials/', 1)[1][:-4].upper()
            own_dir2 = blend2.lower().split('/')[0]
            pbr2_path = vmt2_path[:-4] + '_pbr.vmt'
            pbr2_name = f'{blend2.lower()}_pbr'
            kv2 = vmt_kv(saved2)
            check('worldvertextransition' in saved2.lower(), 'set blend uses WorldVertexTransition')
            check('$bumpmap' in kv2 and '$bumpmap2' in kv2, f'set stock blend carries both bumps: {kv2}')
            check('$ssbump' not in saved2.lower(), 'set stock blend writes no $ssbump')
            check('$mraotexture' not in saved2.lower(), 'set stock blend writes no $mraotexture')
            check(
                saved2.replace('\r\n', '\n').endswith(f'\t">=DX120"\n\t{{\n\t\t"$fallbackmaterial" "{pbr2_name}"\n\t}}\n}}\n'),
                f'set stock blend ends with >=DX120 fallback to {pbr2_name}',
            )
            check(os.path.isfile(pbr2_path), f'companion _pbr.vmt exists on disk: {pbr2_path}')
            if os.path.isfile(pbr2_path):
                pbr2_text = open(pbr2_path, encoding='utf-8', newline='').read()
                pbr2_sh, pbr2_kv = vmt_parse(pbr2_text)
                check(pbr2_sh == 'pbr_brush', f'companion uses PBR_Brush: {pbr2_sh}')
                check('$basetexture2' in pbr2_kv and '$bumpmap2' in pbr2_kv, f'companion has blend keys: {pbr2_kv}')
                mraos = {pbr2_kv.get('$mraotexture', '').lower(), pbr2_kv.get('$mraotexture2', '').lower()}
                bumps = {pbr2_kv.get('$bumpmap', '').lower(), pbr2_kv.get('$bumpmap2', '').lower()}
                check(own2_mrao in mraos and 'dev/default_mrao' in mraos, f'companion names MRAO and default_mrao: {mraos}')
                check(own2_normalh in bumps, f'companion names height normal ({own2_normalh}): {bumps}')
                check('$parallax' not in pbr2_text.lower(), 'blend companion omits $parallax')

            # third draft build: verify set blend, companion, colour, stock normal, PBR normalh, MRAO and flat normal pack into BSP
            tiles_b = [x for x in ed.rects() if 'Собрать' in x]
            ed.inp({'key': 'F9'}, frames=2) if not tiles_b else ed.click(tiles_b[0], frames=6)
            ed.wait_rect('build:go')
            if ed.rect('build:mode:draft'):
                ed.click('build:mode:draft')
            ed.click('build:go', frames=6)
            job3 = {}
            t0 = time.time()
            while time.time() - t0 < 900:
                job3 = ed.call(cmd='compile', op='status').get('job') or {}
                if job3 and not job3.get('running'):
                    break
                time.sleep(1)
            check(job3.get('exit') == 0, f'third draft build (set blend) succeeded: exit {job3.get("exit")} {job3.get("error")}')
            bsp3 = (job3.get('finished') or {}).get('out')
            if bsp3 and os.path.isfile(bsp3):
                pak3 = bsp_pak_names(bsp3)
                bl2 = f'materials/{blend2.lower()}.vmt'
                pbr2_rel = f'materials/{pbr2_name}.vmt'
                check(bl2 in pak3 and pak3[bl2] == open(vmt2_path, 'rb').read(), f'BSP packs set blend with exact disk bytes: {bl2}')
                check(pbr2_rel in pak3 and pak3[pbr2_rel] == open(pbr2_path, 'rb').read(), f'BSP packs companion _pbr.vmt with exact disk bytes: {pbr2_rel}')
                check(f'materials/{tex2.lower()}.vtf' in pak3, f'BSP packs set colour texture: materials/{tex2.lower()}.vtf')
                check(f'materials/{own2_normal}.vtf' in pak3, f'BSP packs set stock normal: materials/{own2_normal}.vtf')
                check(f'materials/{own2_normalh}.vtf' in pak3, f'BSP packs set height normal: materials/{own2_normalh}.vtf')
                check(f'materials/{own2_mrao}.vtf' in pak3, f'BSP packs set MRAO: materials/{own2_mrao}.vtf')
                flat2 = f'{own_dir2}/flat_normal'
                if flat2 in (kv2.get('$bumpmap', '').lower(), kv2.get('$bumpmap2', '').lower()):
                    check(f'materials/{flat2}.vtf' in pak3, f'BSP packs flat normal for set blend: materials/{flat2}.vtf')
                check(blend2.lower() in bsp_texdata_names(bsp3), 'compiled ground uses the set blend')
            else:
                check(False, f'no third BSP: {bsp3}')
finally:
    ed.stop()
finish()
