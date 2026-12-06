"""Ground blends carry normal maps: a new grass map painted with an own relief texture writes a WorldVertexTransition
blend beside the map with $bumpmap and $bumpmap2 (the texture's normal and either the grass material's normal or the
map's shared flat_normal.vtf). Reopened, the squares keep the blend and the file is unchanged; a draft build packs the
blend, the colour texture, its normal map and the flat map (if used) into the BSP. Overwriting the blend with old
colour-only text is brought up to date on the next paint stroke and before a build.

    python -I scripts/checks/terr_normal.py   (WF_EXE, RH_ASSETS_SB, WF_SCALE, RH_LAYOUT=full)"""
import glob, os, re, shutil, sys, time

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
        if not m.endswith(('_beneath', '_normal', '_b')):
            return m
    return None


def open_paint(ed):
    ed.key('3', frames=4)
    ed.click('tool:Красить', frames=8)


def vmt_kv(text):
    """Plain key-values of a VMT as lowercase key -> value."""
    out = {}
    for k, v in re.findall(r'"([^"]+)"\s+"([^"]*)"', re.sub(r'//[^\n]*', '', text)):
        out[k.lower()] = v
    return out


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
    text = re.sub(r'//[^\n]*', '', raw.decode('latin1'))
    sh = re.search(r'"?([A-Za-z0-9_]+)"?\s*\{', text)
    shader = sh.group(1).lower() if sh else ''
    kv = vmt_kv(text)
    if shader == 'patch' and 'include' in kv:
        inc_sh, inc_kv = game_vmt(kv['include'], depth + 1)
        inc_kv.update({k: v for k, v in kv.items() if k != 'include'})
        return inc_sh, inc_kv
    return shader, kv


def stock_normal(tex):
    """Ordinary normal map of a stock game material, or None when absent or $ssbump."""
    shader, kv = game_vmt(tex)
    if not (shader == 'lightmappedgeneric' or shader.startswith('lightmappedgeneric_') or 'worldvertextransition' in shader):
        return None
    bump = (kv.get('$bumpmap') or kv.get('$normalmap') or '').strip().replace('\\', '/').lower()
    bump = bump.removeprefix('materials/').removesuffix('.vtf')
    if not bump or game_read(f'materials/{bump}.vtf') is None:
        return None
    if kv.get('$ssbump', '').strip().lower() in ('1', 'true'):
        return None
    return bump


def screen_map(ed):
    """Calibrates screen <-> ground mapping under the current top-down camera."""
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

    def ground(s):
        return [a0[0] + m[0][0] * (s[0] - cx) + m[0][1] * (s[1] - cy), a0[1] + m[1][0] * (s[0] - cx) + m[1][1] * (s[1] - cy)]

    return v, cx, scr, ground


def drag_stroke(ed, sa, sb, n=40):
    ed.inp({'move': sa}, {'sleep': 120}, {'press': 'left'},
           *[x for k in range(1, n + 1) for x in ({'move': [sa[0] + (sb[0] - sa[0]) * k / n, sa[1] + (sb[1] - sa[1]) * k / n]}, {'sleep': 30})],
           {'release': 'left'}, {'sleep': 200}, frames=4)


def wait_build(ed, timeout=900):
    job = {}
    t0 = time.time()
    while time.time() - t0 < timeout:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running'):
            return job
        time.sleep(1)
    return job


ed = Ed(tag, args=('--start',), scale=scale)
try:
    ed.settle(5)
    ed.call(cmd='new_map', name='krasim', size='small', ground='grass', time='day', dir=MAPS, force=True)
    ed.wait_loaded()
    ed.settle(20)
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}», scale {scale}')
    vmf = ed.call(cmd='app', op='state').get('map')

    # an own texture with «Объёмная поверхность» on -> LightmappedGeneric with $bumpmap <own>_normal
    ed.inp({'move': [640, 400]}, {'drag_file': pic}, frames=2)
    ed.inp({'drop': pic}, frames=8)
    c = until('the card', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    ed.call(cmd='assets', op='card', id=c['id'], title='redtile', usage='wall', relief=True)
    ed.click('card:create', frames=8)
    own = until('own texture made', lambda: made(ed, 'redtile'), 90)
    until('asset worker idle', lambda: ed.call(cmd='assets', op='state').get('busy', 0) == 0, 30)
    check(bool(own), f'own relief texture made: {own}')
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

    # «Другая…» → pick the relief texture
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
    ed.click(f'mat:{own}', frames=10)
    tex = until('in hand', lambda: tt(ed).get('swatch') if tt(ed).get('swatch') not in before_tiles else None, 15)
    check(bool(tex), f'picked texture in hand: {tex}')

    v, cx, scr, ground = screen_map(ed)
    ys = v[1] + 0.62 * (v[3] - v[1])
    A, B = ground([cx - 0.35 * (cx - v[0]), ys]), ground([cx + 0.35 * (v[2] - cx), ys])
    Y, X0, HALF = (A[1] + B[1]) / 2, (A[0] + B[0]) / 2, abs(B[0] - A[0]) / 2
    save(ed)
    ed.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    ed.settle(10)
    shot0 = ed.shot('1_before_stroke')
    undo0 = ed.call(cmd='status').get('undo', 0)
    drag_stroke(ed, scr((X0 - HALF, Y)), scr((X0 + HALF, Y)))
    until('the stroke is a step', lambda: ed.call(cmd='status').get('undo', 0) > undo0, 10)
    check(not tt(ed).get('note'), f'nothing refused: {tt(ed).get("note")}')
    ed.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    ed.settle(10)
    shot1 = ed.shot('2_after_stroke')
    save(ed)

    # verify the written blend carries $bumpmap and $bumpmap2
    folder = os.path.dirname(vmf)
    vmts = glob.glob(folder + '/**/materials/rh_*/blend_*.vmt', recursive=True)
    check(len(vmts) == 1, f'one blend written beside the map: {vmts}')
    vmt_path = vmts[0]
    content_root = vmt_path.replace('\\', '/').split('/materials/', 1)[0]
    blend = vmt_path.replace('\\', '/').split('/materials/', 1)[1][:-4].upper()
    own_dir = blend.lower().split('/')[0]
    saved_text = open(vmt_path, encoding='utf-8').read()
    kv = vmt_kv(saved_text)
    check('worldvertextransition' in saved_text.lower(), f'blend uses WorldVertexTransition: {saved_text.splitlines()[0]}')
    b1, b2 = kv.get('$basetexture', '').lower(), kv.get('$basetexture2', '').lower()
    n1, n2 = kv.get('$bumpmap', '').lower(), kv.get('$bumpmap2', '').lower()
    check(tex.lower() in (b1, b2), f'blend names the painted texture: {b1} / {b2}')
    if b2 == tex.lower():
        grass_tex, grass_bump, own_bump = b1, n1, n2
    else:
        grass_tex, grass_bump, own_bump = b2, n2, n1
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
    check(any(s[0] == blend for s in sq), f'squares under the stroke took the blend: {blend}')
    c0, c1 = scr((X0 - HALF * 0.4, Y)), scr((X0 + HALF * 0.4, Y))
    box_ = (min(c0[0], c1[0]) * scale, ((c0[1] + c1[1]) / 2 - 6) * scale, max(c0[0], c1[0]) * scale, ((c0[1] + c1[1]) / 2 + 6) * scale)
    m0, m1 = mean_rgb(shot0, box_), mean_rgb(shot1, box_)
    red = lambda c: c[0] - c[1]
    check(red(m1) - red(m0) >= 30, f'on screen the stroke is red now (red over green {red(m0):.0f} -> {red(m1):.0f})')
finally:
    ed.stop()

# --- reopen on the saved map, verify persistence, draft build packing, and stale-blend refresh
ed = Ed(tag + 'b', args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.settle(10)
    open_paint(ed)
    ed.settle(10)
    sq = sides(vmf)
    check(any(s[0] == blend for s in sq), 'after reopen the squares keep the blend')
    check(open(vmt_path, encoding='utf-8').read() == saved_text, 'after reopen the blend file is unchanged')
    ed.shot('3_reopened')

    # draft build with the game's compilers («Черновик»)
    tiles_b = [x for x in ed.rects() if 'Собрать' in x]
    ed.inp({'key': 'F9'}, frames=2) if not tiles_b else ed.click(tiles_b[0], frames=6)
    ed.wait_rect('build:go')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    job = wait_build(ed)
    check(job.get('exit') == 0, f'draft build succeeded: exit {job.get("exit")} {job.get("error")}')
    bsp = (job.get('finished') or {}).get('out')
    if bsp and os.path.isfile(bsp):
        pak = bsp_pak_names(bsp)
        check(f'materials/{blend.lower()}.vmt' in pak, f'BSP pak holds the blend .vmt: materials/{blend.lower()}.vmt')
        check(f'materials/{tex.lower()}.vtf' in pak, f'BSP pak holds the colour .vtf: materials/{tex.lower()}.vtf')
        check(f'materials/{own_normal}.vtf' in pak, f'BSP pak holds the normal .vtf: materials/{own_normal}.vtf')
        if flat_used:
            check(f'materials/{flat_rel}.vtf' in pak, f'BSP pak holds the flat normal .vtf: materials/{flat_rel}.vtf')
        check(blend.lower() in bsp_texdata_names(bsp), 'the compiled ground uses the blend')
    else:
        check(False, f'no BSP: {bsp}')

    # up-to-date case 1: overwrite with old colour-only text, paint one more stroke -> bump keys restored
    strip_keys = (
        '"$bumpmap"', '"$bumpmap2"', '"$ssbump"',
        '"$envmap"', '"$envmaptint"', '"$normalmapalphaenvmapmask"', '"$basealphaenvmapmask"',
        '"$basetexturenoenvmap"', '"$basetexture2noenvmap"',
        '"$mraotexture"', '"$mraotexture2"',
    )
    legacy = ''.join(l for l in saved_text.splitlines(True) if not any(k in l.lower() for k in strip_keys))
    open(vmt_path, 'wb').write(legacy.encode('utf-8'))
    check('$bumpmap' not in open(vmt_path, encoding='utf-8').read().lower(), 'blend overwritten with old colour-only text')

    if ed.rect('job:close'):
        ed.click('job:close', frames=4)
    else:
        ed.key('Escape', frames=4)
    open_paint(ed)
    tiles2 = [s[0] for s in tt(ed).get('swatches') or []]
    sw_idx = tiles2.index(tex) if tex in tiles2 else 0
    ed.wait_rect(f'paint:swatch:{sw_idx}')
    ed.click(f'paint:swatch:{sw_idx}', frames=6)
    until('swatch selected again', lambda: tt(ed).get('swatch') == tex, 10)
    ed.call(cmd='camera', pos=[0, 0, z0 + 2600], ang=[89.9, 90])
    ed.settle(12)
    v, cx, scr, _ = screen_map(ed)
    drag_stroke(ed, scr((X0 - HALF, Y)), scr((X0 + HALF, Y)), n=20)
    restored = until('blend refreshed by paint stroke', lambda: (lambda t: t if '$bumpmap' in t.lower() else None)(open(vmt_path, encoding='utf-8').read()), 15)
    check(restored == saved_text, 'paint stroke brought old colour-only blend back up to date')
    ed.shot('4_after_refresh_stroke')

    # up-to-date case 2: overwrite again, start draft build -> refreshed before packing
    open(vmt_path, 'wb').write(legacy.encode('utf-8'))
    ed.call(cmd='compile', op='start', mode='draft')
    ed.settle(4)
    job2 = wait_build(ed)
    check(job2.get('exit') == 0, f'second draft build after stale blend succeeded: exit {job2.get("exit")} {job2.get("error")}')
    check(open(vmt_path, encoding='utf-8').read() == saved_text, 'draft build brought old colour-only blend back up to date')
    bsp2 = (job2.get('finished') or {}).get('out')
    if bsp2 and os.path.isfile(bsp2):
        pak2 = bsp_pak_names(bsp2)
        check(f'materials/{own_normal}.vtf' in pak2, 'refreshed blend normal .vtf packed into second BSP')
        if flat_used:
            check(f'materials/{flat_rel}.vtf' in pak2, 'refreshed blend flat normal .vtf packed into second BSP')
finally:
    ed.stop()
finish()
