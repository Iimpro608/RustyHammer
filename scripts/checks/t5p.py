"""«Красить» through real input: the palette built from the map's blend materials, a swatch that swaps the face's
blend (grass onto ground-only field), the question when both textures show and its answer, the note when the map
has no such blend, Alt+click eyedropper, soft and hard edge, each stroke one undo step, all undone byte for byte.
Leaves sbter/painted.vmf for rt_paint.py and the vbsp++ cut."""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't5p'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, 'rb').read()
# three 512-unit field patches side by side: only the ground shows, both show, only the dirt shows
GROUND, MIX, DIRT = (1792.0, -11520.0), (1792.0, -11008.0), (1792.0, -10496.0)
GRASS, GTEX, ROCK, DTEX = 'nature/forest_grass_99', 'widowsfield/ground_g/dirtfloor006a', 'df_temple_src/nature/rockwall011d', 'nature/forest_dirt_04'


def patch(path, c):
    """(material, alphas, vertices) of the floor patch whose square holds c."""
    text = open(path, encoding='utf-8').read()
    for b in T._blocks(text):
        p = T.Patch(b)
        if p.flat and p.x0 < c[0] < p.x1 and p.y0 < c[1] < p.y1:
            al = [x for r in T._rows(b, 'alphas') for x in r] or [0.0] * (p.n * p.n)
            return re.search(r'"material" "([^"]+)"', b).group(1), al, [v for row in p.pos for v in row]
    raise KeyError(c)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return s
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    ww, wh = e.window()
    cx, cy = ww / 2, wh / 2
    tr = T.Terrain(VMF)
    pitch, dist = 55, 900
    a = math.radians(pitch)

    def look(c):
        z = tr.height(*c)
        e.call(cmd='camera', pos=[c[0] - dist * math.cos(a), c[1], z + dist * math.sin(a)], ang=[pitch, 0])
        e.settle(10)
        e.inp({'move': [cx + 1, cy]}, {'move': [cx, cy]}, frames=6)
        return e.ui()['terrain_tool']['at']

    def open_spot(c, half=200):
        """A point of the patch around c with nothing built over it: the brush lands where the camera aims."""
        for dx in (0, -120, 120, -200, 200):
            for dy in (0, -120, 120, -200, 200):
                q = (c[0] + dx * half / 200, c[1] + dy * half / 200)
                at = look(q)
                if at and math.hypot(at[0] - q[0], at[1] - q[1]) < 24:
                    return q
        raise RuntimeError(f'no open ground around {c}')

    def stroke(px=30, frames=30):
        u0 = e.call(cmd='status')['undo']
        e.call(cmd='input', steps=[{'move': [cx - px, cy]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + px, cy], 'ms': frames * 1000 // 60}}, {'wait': 3}, {'release': 'left'}])
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(8)
        return e.call(cmd='status')['undo'] - u0

    look(GROUND)
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.click('terrain:brush:paint')
    e.inp({'move': [cx + 1, cy]}, {'move': [cx, cy]}, frames=20)
    # a brush that stays on one 512-unit face
    e.inp({'wheel': -5}, frames=4)
    tt = e.ui()['terrain_tool']
    check(abs(tt['radius'] - 127.3) < 1, f'radius by the wheel: {tt["radius"]:.1f}')
    sw = [s[0] for s in tt['swatches']]
    print('palette:', tt['swatches'])
    check(len(sw) == 8 and GRASS in sw and ROCK in sw and GTEX in sw, f'palette of the map\'s blend textures: {len(sw)} swatches')
    rects = e.ui()['rects']
    check(all(f'paint:swatch:{i}' in rects for i in range(len(sw))) and 'paint:soft' in rects and 'paint:hard' in rects, 'swatches and the edge switch on the card')
    e.settle(30)
    print(e.shot('palette'))

    # 1. grass onto a ground-only face: it becomes the grass + ground blend, painted toward grass
    m0, al0, _ = patch(VMF, GROUND)
    e.click(f'paint:swatch:{sw.index(GRASS)}')
    look(GROUND)
    d = stroke()
    check(d == 1, f'grass stroke: one undo step ({d})')
    save(e)
    m1, al1, _ = patch(VMF, GROUND)
    low = sum(1 for x in al1 if x < 200)
    check(m0.upper() == 'WIDOWSFIELD/FIELD_G' and m1.upper() == 'WIDOWSFIELD/FOREST_FLOOR_G', f'face swapped: {m0} -> {m1}')
    check(low > 3 and min(al0) >= 247, f'alpha moved toward grass under the brush: {low} vertices below 200')
    check(e.ui()['terrain_tool']['ask'] is None, 'no question: only the ground showed there')
    e.call(cmd='camera', pos=[GROUND[0] - 420, GROUND[1] - 60, tr.height(*GROUND) + 90], ang=[10, 8])
    e.settle(30)
    print(e.shot('grass_low'))

    # 2. rock onto a face where dirt and ground both show: a question, nothing painted
    e.click(f'paint:swatch:{sw.index(ROCK)}')
    look(MIX)
    mm0, ma0, _ = patch(VMF, MIX)
    d = stroke()
    tt = e.ui()['terrain_tool']
    check(d == 0 and tt['ask'] == [DTEX, GTEX], f'both textures show: asked {tt["ask"]}, no undo step ({d})')
    rects = e.ui()['rects']
    check('paint:replace:a' in rects and 'paint:replace:b' in rects and 'paint:keep' in rects, 'the answer buttons')
    # the square the answer changes is outlined on the ground while the question is up
    vs = patch(VMF, MIX)[2]
    sq = [min(v[0] for v in vs), min(v[1] for v in vs), max(v[0] for v in vs), max(v[1] for v in vs)]
    got = tt.get('ask_square')
    check(got and all(abs(a - b) < 1 for a, b in zip(got, sq)), f'the square of the question outlined: {got} = {sq}')
    print(e.shot('ask'))
    def above(c, name):
        e.call(cmd='camera', pos=[c[0] - 260, c[1], tr.height(*c) + 760], ang=[71, 0])
        e.settle(40)
        print(e.shot(name))

    above(MIX, 'mix_before')
    e.click('paint:replace:a')
    e.settle(6)
    check(e.ui()['terrain_tool']['ask'] is None, 'answered: the square changed at once, nothing kept for other squares')
    look(MIX)
    d = stroke()
    above(MIX, 'mix_live')
    save(e)
    mm1, ma1, _ = patch(VMF, MIX)
    above(MIX, 'mix_after')
    check(d == 1 and mm1.upper() == 'WIDOWSFIELD/BLEND_ROCK_GRASS_G', f'dirt replaced by rock: {mm0} -> {mm1}')
    moved = [(x, y) for x, y in zip(ma0, ma1) if abs(x - y) > 0.01]
    check(moved and all(y <= x for x, y in moved), f'the ground kept its place, rock painted in: {len(moved)} alphas lowered, raised: {[(round(x, 1), round(y, 1)) for x, y in moved if y > x]}')

    # 3. grass onto a dirt-only face: the map has no dirt + grass blend
    e.click(f'paint:swatch:{sw.index(GRASS)}')
    DIRT = open_spot(DIRT)
    print('open dirt at', DIRT)
    look(DIRT)
    d = stroke()
    tt = e.ui()['terrain_tool']
    # the palette also knows the blends in the folders of the ground's materials: when one pairs these two the
    # stroke paints; otherwise the card says there is no such blend
    check((d == 0 and tt['note'] and 'нет смеси' in tt['note']) or (d == 1 and not tt['note']), f'no such blend, or one that pairs them: {tt["note"]} ({d} steps)')
    if d == 1:
        e.call(cmd='undo')
    print(e.shot('note'))

    # 4. Alt+click picks the texture under the cursor
    pal = {m.upper(): (x, y) for m, x, y in e.call(cmd='disp', op='palette')['pairs']}
    u0 = e.call(cmd='status')['undo']
    for where, want in ((GROUND, GRASS), ((GROUND[0], GROUND[1] - 200), GTEX)):
        look(where)
        e.call(cmd='input', steps=[{'key_down': 'Alt'}, {'press': 'left'}, {'wait': 2}, {'release': 'left'}, {'key_up': 'Alt'}])
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(4)
        tt = e.ui()['terrain_tool']
        m, al, vs = patch(VMF, where)
        k = min(range(len(vs)), key=lambda i: math.hypot(vs[i][0] - tt['at'][0], vs[i][1] - tt['at'][1]))
        shows = pal[m.upper()][0 if al[k] < 127.5 else 1]
        check(tt['swatch'] == shows == want, f'Alt+click at {where}: took {tt["swatch"]}, the file shows {shows} there')
    check(e.call(cmd='status')['undo'] == u0, 'Alt+click paints nothing')

    # 5. hard edge: ground onto the dirt-only face at once, full strength to the rim
    e.click('paint:hard')
    look(DIRT)
    _, da0, dv = patch(VMF, DIRT)
    e.call(cmd='input', steps=[{'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'sleep': 200}, {'release': 'left'}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(8)
    at = e.ui()['terrain_tool']['at']
    r = e.ui()['terrain_tool']['radius']
    save(e)
    _, da1, _ = patch(VMF, DIRT)
    dd = [(math.hypot(v[0] - at[0], v[1] - at[1]) / r, y - x) for v, x, y in zip(dv, da0, da1)]
    inner = [g for f, g in dd if f < 0.3]
    rim = [g for f, g in dd if 0.6 < f < 0.9]
    print('hard edge: centre', [round(x) for x in inner], 'rim', [round(x) for x in rim])
    check(inner and rim and min(rim) > 0.9 * max(inner), 'hard edge: the rim painted as much as the centre')
    above(DIRT, 'hard_above')
    e.call(cmd='camera', pos=[MIX[0] - 900, MIX[1], tr.height(*MIX) + 700], ang=[40, 0])
    e.settle(30)
    print(e.shot('all_high'))
    shutil.copy2(VMF, W + '/painted.vmf')

    # every stroke undoes to the file as it was
    for _ in range(3):
        e.call(cmd='undo')
    save(e)
    check(open(VMF, 'rb').read() == orig, 'three undos: the saved file byte for byte the original')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
