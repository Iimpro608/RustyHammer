"""«Красить» with any texture, through input on a map made by «Новая карта» (grass): an own texture is made from a
picture, then in the ground palette «Другая…» opens the usual material window and a click on that texture puts it in
hand as a new tile. One stroke paints the ground with it: the map gets its own blend of grass and that texture beside
it, the painted squares take that blend and their alphas move to the texture, and on screen the stroke turns to the
texture's colour. Saved, the editor started again on the file: the tile is in the palette, the squares keep the
blend. A draft build with the game's own compilers carries the blend and the texture inside the BSP.

    python -I scripts/checks/terrpaint_own.py   (WF_EXE, RH_ASSETS_SB, WF_SCALE, RH_LAYOUT=full)"""
import glob, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa
import terrain_h as T

scale = float(os.environ.get('WF_SCALE') or 1.0)
tag = f'tp{int(scale * 100)}{"f" if not SIMPLE else "s"}'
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


ed = Ed(tag, args=('--start',), scale=scale)
try:
    ed.settle(5)
    ed.call(cmd='new_map', name='krasim', size='small', ground='grass', time='day', dir=MAPS, force=True)
    ed.wait_loaded()
    ed.settle(20)
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}», scale {scale}')
    vmf = ed.call(cmd='app', op='state').get('map')

    # an own texture from a picture, as «Свои текстуры» makes it
    ed.inp({'move': [640, 400]}, {'drag_file': pic}, frames=2)
    ed.inp({'drop': pic}, frames=8)
    c = until('the card', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    ed.call(cmd='assets', op='card', id=c['id'], title='redtile', usage='wall')
    ed.click('card:create', frames=8)
    own = until('own texture made', lambda: made(ed, 'redtile'), 90)
    check(bool(own), f'own texture made: {own}')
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

    # the blend beside the map: grass kept, the own texture second
    folder = os.path.dirname(vmf)
    vmts = glob.glob(folder + '/**/materials/rh_*/blend_*.vmt', recursive=True)
    check(len(vmts) == 1, f'one blend of the map written beside it: {vmts}')
    blend = text = ''
    if vmts:
        text = open(vmts[0], encoding='utf-8').read()
        blend = vmts[0].replace('\\', '/').split('/materials/', 1)[1][:-4].upper()
        b2 = re.search(r'"\$basetexture2" "([^"]+)"', text)
        check('worldvertextransition' in text.lower() and b2 and b2.group(1).lower() == tex.lower(), f'it is a two-texture blend with the own texture: {text.split()[0]} {b2 and b2.group(1)}')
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
    pal = ed.call(cmd='disp', op='palette')
    check(any(p[0].upper() == blend and p[2].lower() == tex.lower() for p in pal['pairs']), f'the editor knows the blend: {blend}')
    ed.shot('4_reopened')

    tiles_b = [x for x in ed.rects() if 'Собрать' in x]
    ed.inp({'key': 'F9'}, frames=2) if not tiles_b else ed.click(tiles_b[0], frames=6)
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
        check(blend.lower() in bsp_texdata_names(bsp), 'the compiled ground uses the blend')
    else:
        check(False, f'no BSP: {bsp}')
finally:
    ed.stop()
finish()
