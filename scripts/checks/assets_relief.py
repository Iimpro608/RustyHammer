"""«Объёмная поверхность», «Блестит» and «Зернистость вблизи» on the own-texture card, through real input:
- a picture dropped on a picked wall, the three switched on by clicks, the depth slider pulled to «глубоко»;
- the relief map: BGR888 with the normal-map flag, every mip, and read by an independent reader it leans the
  way the game's own maps lean (red against the picture's slope to the right, green against the slope down);
- the material names the relief map, the game's grain and the reflection point; the view draws it next to the
  same picture without them (frames for the eye);
- the card's texts fit at interface scale 1.0, 1.25 and 1.5;
- save → reopen keeps it; a draft build with the game's own compilers and one with tools++ both pack the picture
  and its relief map byte for byte, leave the game's grain out, mark the faces for bumped light, and take the
  material into vbsp's reflection patch.
Usage: assets_relief.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import json, os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa
import vtfread

tag = 'relief'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
cube = 'entity\n{\n\t"id" "102"\n\t"classname" "env_cubemap"\n\t"origin" "256 256 96"\n}\n'
vmf = make_map(extra=cube)
stone_png = png(f'{FILES}/Камень.png', 256, 256, brick)
plain_png = png(f'{FILES}/Камень гладкий.png', 256, 256, brick)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def mine(ed):
    return next((p for p in ed.assets(op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)


def face_mat(ed):
    return (ed.call(cmd='face', op='info').get('material') or '').lower()


def pick_face(ed, pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(6)
    v = ed.view()
    c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    ed.inp({'move': c}, frames=3)
    ed.inp({'click_at': c}, frames=4)
    return ed.call(cmd='face', op='info')


def card_click(ed, name, frames=4):
    """A choice of the card, wheeled into sight first: at a larger interface the choices scroll."""
    for _ in range(40):
        r, body = ed.wait_rect(name), ed.rect('card:body')
        if body is None or (r[1] >= body[1] - 1 and r[3] <= body[3] + 1):
            break
        ed.inp({'move': [(body[0] + body[2]) / 2, (body[1] + body[3]) / 2]}, {'wheel': 1 if r[1] < body[1] else -1}, frames=4)
    ed.click(name, frames=frames)


def card_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    box = ed.rect('card:window')
    inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
    cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')
    for k in ('card:relief', 'card:depth', 'card:shiny', 'card:grain', 'card:create'):
        r = ed.rect(k)
        check(r is not None and box and box[0] - 1 <= r[0] and r[2] <= box[2] + 1,f'{where}: {k} inside the card: {r} in {box}')


def slope_agreement(rows, pic):
    """How the relief map's red and green follow the picture's slopes: +1 = always the game's way."""
    w, h = len(rows[0]), len(rows)
    lum = [[sum(c * k for c, k in zip(pic(x, y)[:3], (0.299, 0.587, 0.114))) for x in range(w)] for y in range(h)]
    sx = sy = ax = ay = 0.0
    for y in range(1, h - 1):
        for x in range(1, w - 1):
            dx = lum[y][x + 1] - lum[y][x - 1]
            dy = lum[y + 1][x] - lum[y - 1][x]
            r, g = rows[y][x][0] - 128, rows[y][x][1] - 128
            sx += r * -dx
            sy += g * -dy
            ax += abs(r * dx)
            ay += abs(g * dy)
    return sx / max(ax, 1), sy / max(ay, 1)


def png_rows(p):
    """Luminance rows of an editor frame (8-bit RGB or RGBA PNG)."""
    import zlib
    data = open(p, 'rb').read()
    w, h = struct.unpack_from('>II', data, 16)
    bpp = 4 if data[25] == 6 else 3
    idat, i = b'', 8
    while i < len(data):
        ln, typ = struct.unpack_from('>I4s', data, i)
        if typ == b'IDAT':
            idat += data[i + 8:i + 8 + ln]
        i += 12 + ln
    raw, stride = zlib.decompress(idat), w * bpp
    out, prev, o = [], bytearray(stride), 0
    for _ in range(h):
        f = raw[o]
        line = bytearray(raw[o + 1:o + 1 + stride])
        o += 1 + stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pp = a + b - c
                pa, pb, pc = abs(pp - a), abs(pp - b), abs(pp - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        out.append([line[x * bpp] * 0.3 + line[x * bpp + 1] * 0.59 + line[x * bpp + 2] * 0.11 for x in range(w)])
        prev = line
    return out


def bumps_read(relief_png, plain_png, box):
    """How the relief changes the lit wall against the same wall flat: bricks stand out of the mortar, so their top
    edges (dark above, bright below on screen) face the sky and get lighter, their bottom edges darker. +1: bumps
    read as bumps; a relief lit from the wrong side gives a negative number."""
    r, p = png_rows(relief_png), png_rows(plain_png)
    x0, y0, x1, y1 = [int(v) for v in box]
    sdg = sdd = sgg = 0.0
    for y in range(y0 + 1, y1 - 1):
        for x in range(x0, x1, 2):
            d = r[y][x] - p[y][x]
            g = p[y + 1][x] - p[y - 1][x]
            sdg += d * g
            sdd += d * d
            sgg += g * g
    return sdg / max((sdd * sgg) ** 0.5, 1e-9)


def run_build(ed, toolspp):
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
    ed.wait_rect('build:go')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    job = {}
    while time.time() - t0 < 1200:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running'):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'{toolspp}: draft build: exit {job.get("exit")} {job.get("error")}')
    return ((job.get('finished') or {}).get('out')) or W + '/out/rhtest/rhtest.bsp'


def texinfo_flags(bsp, wanted):
    """Surface flags of every texinfo whose material (after vbsp's patches) is `wanted` or a patch of it."""
    b = open(bsp, 'rb').read()
    ti = bsp_lump(b, 6)
    td = bsp_lump(b, 2)
    table = bsp_lump(b, 44)
    strings = bsp_lump(b, 43)
    out = []
    for k in range(len(ti) // 72):
        flags, tdi = struct.unpack_from('<ii', ti, k * 72 + 64)
        if tdi < 0:
            continue
        sid = struct.unpack_from('<i', td, tdi * 32 + 12)[0]
        o = struct.unpack_from('<i', table, sid * 4)[0]
        name = strings[o:strings.index(b'\0', o)].decode('latin1').lower()
        if name == wanted or re.fullmatch(rf'maps/rhtest/{re.escape(wanted)}_-?\d+_-?\d+_-?\d+', name):
            out.append((name, flags))
    return out


def bsp_checks(bsp, label, stone, files):
    check(os.path.isfile(bsp), f'{label}: BSP at {bsp}')
    if not os.path.isfile(bsp):
        return
    pak = bsp_pak_names(bsp)
    for rel, path in files.items():
        check(pak.get(rel) == open(path, 'rb').read(), f'{label}: {rel} packed byte for byte')
    check(not any('noise_detail' in n for n in pak), f'{label}: the game\'s own grain is not packed')
    patched = [n for n in pak if n.startswith('materials/maps/rhtest/') and stone.split('/')[-1] in n and n.endswith('.vmt')]
    inc = pak.get(patched[0], b'').decode('latin1', 'replace').lower() if patched else ''
    check(patched and f'"{stone}' in inc.replace('materials/', '').replace('.vmt', ''), f'{label}: vbsp took «Блестит» to the reflection point: {patched[:2]} {inc[:160]!r}')
    fl = texinfo_flags(bsp, stone)
    # SURF_BUMPLIGHT: vbsp read $bumpmap and vrad stores the three-direction lightmaps for these faces
    check(fl and all(f & 0x800 for _, f in fl), f'{label}: the faces are lit as relief (SURF_BUMPLIGHT): {fl[:3]}')
    plain = texinfo_flags(bsp, stone + '_gladkiy')
    check(plain and not any(f & 0x800 for _, f in plain), f'{label}: the plain copy is lit flat: {plain[:3]}')


# ---------------------------------------------------------------- the card at the three scales
for scale in (1.25, 1.5):
    ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
    try:
        ed.wait_loaded()
        ed.drop(stone_png)
        ed.wait_rect('card:create')
        card_click(ed, 'card:relief')
        card_click(ed, 'card:shiny')
        card_click(ed, 'card:grain')
        ed.settle(8)
        card_fits(ed, f'scale {scale}')
        ed.shot(f'card_{int(scale * 100)}')
        ed.click('card:cancel', frames=4)
    finally:
        ed.stop()

ed = Ed(tag, args=[vmf])
try:
    ed.wait_loaded()
    ed.key('g', frames=6)
    fi = pick_face(ed, [120, 256, 128], [0, 0])
    check(fi.get('selected') == 1, f'the +x wall face is picked: {fi.get("material")}')
    ed.drop(stone_png)
    ed.wait_rect('card:create')
    check(ed.rect('card:depth') is None, 'the depth slider waits for «Объёмная поверхность»')
    card_click(ed, 'card:relief')
    ed.wait_rect('card:depth')
    card_click(ed, 'card:depth', frames=2)
    d = ed.rect('card:depth')
    ed.inp({'move': [d[0] + 3, (d[1] + d[3]) / 2]}, {'press': 'left'}, {'drag': {'to': [d[2] - 2, (d[1] + d[3]) / 2], 'frames': 10}}, {'release': 'left'}, frames=6)
    card_click(ed, 'card:shiny')
    card_click(ed, 'card:grain')
    ed.settle(6)
    card = ed.assets(op='state')['cards'][0]
    check(card['relief'] and card['shiny'] and card['grain'] and card['depth'] > 5.5, f'the card took the clicks: {card}')
    card_fits(ed, 'scale 1.0')
    ed.shot('1_card')
    ed.click('card:create', frames=6)
    stone = wait(lambda: face_mat(ed).startswith('mytex_') and face_mat(ed), 'the face takes the new material')
    check(stone.endswith('/kamen'), f'the picked face has it: {stone}')
    p = mine(ed)
    base = f'{p["dir"]}/materials/{stone}'
    vmt = open(base + '.vmt', encoding='utf-8').read()
    for k in (f'"$bumpmap" "{stone}_normal"', '"$envmap" "env_cubemap"', '"$detail" "detail/noise_detail_01"', '"$detailscale"', '"$detailblendfactor"'):
        check(k.lower() in vmt.lower(), f'the material says {k}')
    check('noise_detail_01.vtf' in ''.join(n.lower() for n in Vpk(f'{HL2}/hl2_textures_dir.vpk').files if 'detail/' in n), 'the grain is a texture every player has')
    nh, nrows = vtfread.read(base + '_normal.vtf')
    check(nh['format_name'] == 'BGR888' and nh['flags'] & 0x80 and (nh['w'], nh['h']) == (256, 256) and nh['mips'] == 9,
          f'relief map: BGR888, normal flag, 256×256 with every mip: {nh}')
    rx, gy = slope_agreement(nrows, brick)
    check(rx > 0.5 and gy > 0.5, f'relief leans as the game\'s maps do: red {rx:+.2f}, green {gy:+.2f} (stock HL2 bricks measure +0.3…+0.9)')

    # the same picture plain, on the next wall, for the eye
    ed.key('Escape', frames=4)
    ed.key('g', frames=6)
    pick_face(ed, [256, 120, 128], [0, 90])
    ed.drop(plain_png)
    ed.wait_rect('card:create')
    ed.click('card:create', frames=6)
    plain = wait(lambda: face_mat(ed).endswith('/kamen_gladkiy') and face_mat(ed), 'the plain stone on the +y wall')
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    ed.call(cmd='camera', pos=[300, 330, 120], ang=[0, 20])
    ed.settle(20)
    ed.shot('2_relief_and_plain')
    ed.call(cmd='camera', pos=[470, 120, 150], ang=[10, 70])
    ed.settle(20)
    ed.shot('3_relief_grazing')

    # the same wall head-on with relief, then with the plain copy of the same picture: the difference has to
    # follow the bricks' top and bottom edges the way raised bricks are lit
    head = dict(pos=[300, 256, 128], ang=[0, 0])
    ed.call(cmd='camera', **head)
    ed.settle(20)
    ed.shot('6_head_relief')
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    ed.call(cmd='face', op='material', material=plain)
    wait(lambda: face_mat(ed) == plain, 'the plain copy on the +x wall')
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    ed.call(cmd='camera', **head)
    ed.settle(20)
    ed.shot('7_head_plain')
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    box = (cx - 150, cy - 120, cx + 150, cy + 120)
    shots = f'{W}/shots/{tag}_'
    score = bumps_read(shots + '6_head_relief.png', shots + '7_head_plain.png', box)
    check(score > 0.2, f'bumps read as bumps in the view: {score:+.2f} (negative — lit as dents)')
    ed.ctrl('z', frames=10)
    ed.settle(6)
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    check(face_mat(ed) == stone, f'undo puts the relief back: {face_mat(ed)}')
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
finally:
    ed.stop()

files = {f'materials/{stone}.{e}': f'{base}.{e}' for e in ('vmt', 'vtf')}
files[f'materials/{stone}_normal.vtf'] = base + '_normal.vtf'
for label, tools in (('game compilers', 'none'), ('tools++', TOOLSPP)):
    shutil.rmtree(W + '/out', ignore_errors=True)
    ed = Ed(tag + ('g' if tools == 'none' else 'p'), args=[vmf], extra_env={'WF_TOOLSPP': tools})
    try:
        ed.wait_loaded()
        st = ed.assets(op='state')
        check(not [x for x in st.get('missing', []) if 'mytex' in json.dumps(x)], f'{label}: reopened, nothing own is missing')
        want = sorted(files)
        check(all(w in [x.lower() for x in st['pack']] for w in want), f'{label}: the build would pack the picture and its relief: {st["pack"]}')
        if label == 'game compilers':
            ed.call(cmd='camera', pos=[300, 330, 120], ang=[0, 20])
            ed.settle(20)
            ed.shot('4_reopened')
        bsp = run_build(ed, label)
        ed.shot(f'5_built_{"game" if tools == "none" else "pp"}')
        bsp_checks(bsp, label, stone, files)
    finally:
        ed.stop()
finish()
