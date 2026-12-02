"""«Своя текстура из картинки» and «Окно-картинка» through real input:
- a wall face picked, a 300×200 picture dropped: the card says it becomes 256×256, «Создать» makes it in the
  library pack «Мои текстуры» and lays it on the picked face (one undo step); the VTF read back by an independent
  reader matches the picture;
- «Одна картинка на всю грань» on another face: the material lies stretched once over that face;
- «Окно-картинка» in the face card: the editor's window pictures, a dark one and a lit one laid on a wall with a drag;
- a picture with transparent places made «Наклейка или окно» with «Светится в темноте», laid the same way;
- the material browser's pack filter lists only «Мои текстуры»;
- save writes <map>.packs.json, reopen keeps everything, a draft build packs every picture into the BSP and the
  overlays carry their materials. Usage: assets_owntex.py"""
import json, os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa
import vtfread

tag = 'owntex'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
brick_png = png(f'{FILES}/Старый кирпич.png', 300, 200, brick)


def gate(x, y):
    # a gate picture 200×100: a dark frame and green boards, a red stripe on top to tell up from down
    if y < 10:
        return (200, 30, 30)
    if x < 8 or x > 191 or y > 91:
        return (40, 40, 40)
    return (40, 120 + (x // 20) % 2 * 30, 50)


gate_png = png(f'{FILES}/Ворота.png', 200, 100, gate)


def sign(x, y):
    # a round sign on a transparent field
    inside = (x - 64) ** 2 + (y - 64) ** 2 < 56 ** 2
    return (250, 200, 60, 255) if inside else (0, 0, 0, 0)


sign_png = png(f'{FILES}/Вывеска.png', 128, 128, sign)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def px(ed, *pts):
    return ed.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def drag(ed, a, b, frames=14):
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=10)
    ed.settle(6)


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


def decal_tool(ed):
    return ed.call(cmd='ui').get('decal') or {}


def overlays(ed):
    return ed.call(cmd='decal', op='info')['overlays']


def make(ed, picture, steps, wanted):
    """Drops a picture, sets the card by clicks, presses «Создать», waits for the material whose name ends with `wanted`."""
    ed.drop(picture)
    ed.wait_rect('card:create')
    for s in steps:
        ed.click(s, frames=4)
    ed.settle(6)
    shot = ed.shot('card_' + wanted)
    ed.click('card:create', frames=6)

    def found():
        p = mine(ed)
        if not p:
            return None
        hits = [f for f in glob.glob(p['dir'] + '/materials/**/*.vmt', recursive=True) if f.replace('\\', '/').endswith(f'/{wanted}.vmt')]
        return hits[0] if hits else None
    vmt = wait(found, f'material {wanted}')
    m = vmt.replace('\\', '/').split('/materials/', 1)[1][:-4]
    ed.settle(8)
    return m, vmt, shot


ed = Ed(tag, args=[vmf])
try:
    ed.wait_loaded()
    st = ed.assets(op='packs')
    check(st['root'].replace('\\', '/').lower() == (W + '/packs').lower(), f'the library sits beside the test settings: {st["root"]}')
    check(st['packs'] == [], f'no packs to start with: {st["packs"]}')

    # A. a wall face, then the picture: made and laid on that face
    ed.key('g', frames=6)
    fi = pick_face(ed, [120, 256, 128], [0, 0])
    check(fi.get('selected') == 1, f'the +x wall face is picked: {fi.get("material")}')
    undo0 = ed.call(cmd='status')['undo']
    ed.drop(brick_png)
    ed.wait_rect('card:create')
    card = ed.assets(op='state')['cards'][0]
    check(card['size'] == [300, 200] and card['usage'] == 'wall' and not card['alpha'], f'the card knows the picture: {card}')
    check(ed.rect('card:fit:tile') is not None and ed.rect('card:fit:fit') is not None and ed.rect('card:glow') is not None, 'the card offers tiling or one picture, and the glow')
    check(ed.rect('card:clear:cut') is None, 'no transparency choice for a picture without transparent places')
    ed.settle(6)
    ed.shot('1_card_brick')
    ed.click('card:create', frames=6)
    brick_mat = wait(lambda: face_mat(ed).startswith('mytex_') and face_mat(ed), 'the face takes the new material')
    check(brick_mat.endswith('/staryy_kirpich'), f'the picked face has the own texture at once: {brick_mat}')
    check(ed.call(cmd='status')['undo'] == undo0 + 1, 'laying it is one undo step')
    p = mine(ed)
    check(p and p['materials'] >= 1 and p['on'], f'«Мои текстуры» is in the library: {p}')
    vtf = f'{p["dir"]}/materials/{brick_mat}.vtf'
    hd, rows = vtfread.read(vtf)
    check(hd['version'] == (7, 2) and (hd['w'], hd['h']) == (256, 256) and hd['format_name'] == 'DXT1', f'VTF 7.2 DXT1 256×256 by the independent reader: {hd}')
    want = vtfread.grid([[brick(x * 300 // 256, y * 200 // 256) for x in range(256)] for y in range(256)])
    got = vtfread.grid(rows)
    err = max(abs(a[c] - b[c]) for a, b in zip(want, got) for c in range(3))
    check(err < 24, f'the decoded texture is the picture (8×8 cells, worst channel off by {err:.1f})')
    ed.key('Escape', frames=4)
    ed.settle(8)
    ed.shot('2_brick_on_wall')

    # B. «Одна картинка на всю грань» on the -x wall
    ed.key('g', frames=6)
    fi = pick_face(ed, [400, 256, 128], [0, 180])
    check(fi.get('selected') == 1, f'the -x wall face is picked: {fi.get("material")}')
    gate_mat, gate_vmt, _ = make(ed, gate_png, ['card:use:wall', 'card:fit:fit'], 'vorota')
    wait(lambda: face_mat(ed) == gate_mat, 'the gate on the face')
    ghd, _ = vtfread.read(gate_vmt[:-4] + '.vtf')
    check((ghd['w'], ghd['h']) == (256, 128), f'200×100 became 256×128: {ghd["w"]}×{ghd["h"]}')
    ed.key('Escape', frames=4)

    # C. «Окно-картинка» from the face card: the shelf, a dark and a lit window laid by a drag on the +y wall
    ed.key('g', frames=6)
    pick_face(ed, [256, 120, 128], [0, 90])
    ed.click('face:window', frames=8)
    t = wait(lambda: (lambda d: d if d.get('material', '').startswith('overlays/mytex_') else None)(decal_tool(ed)), 'the window in the hand')
    dark = t['material']
    check(dark.endswith('/okno_temnoe'), f'«Окно-картинка» takes the dark window into «Наклейка»: {dark}')
    lit = dark.replace('okno_temnoe', 'okno_svet')
    ed.wait_rect(f'decal:shelf:{lit}')
    ed.settle(10)
    ed.shot('3_window_shelf')
    a, b = px(ed, (180, 511.5, 128), (210, 511.5, 128))
    drag(ed, a, b)
    # the laid window stays chosen, and a shelf click would change its picture: let go of it first
    ed.call(cmd='select', ids=[])
    ed.settle(4)
    ed.click(f'decal:shelf:{lit}', frames=6)
    check(decal_tool(ed).get('material') == lit, f'a click on the lit window on the shelf chooses it: {decal_tool(ed).get("material")}')
    a, b = px(ed, (330, 511.5, 128), (360, 511.5, 128))
    drag(ed, a, b)
    ov = overlays(ed)
    check(sorted(o['material'].lower() for o in ov) == sorted([dark, lit]) and all(o['sides'] and not o['lost'] for o in ov), f'two windows on the wall: {[(o["material"], o["sides"]) for o in ov]}')
    lit_vmt = open(f'{p["dir"]}/materials/{lit}.vmt', encoding='utf-8').read()
    check('"$selfillum" "1"' in lit_vmt and '"$decal" "1"' in lit_vmt and 'LightmappedGeneric' in lit_vmt, 'the lit window glows: LightmappedGeneric, $decal, $selfillum')
    lhd, lrows = vtfread.read(f'{p["dir"]}/materials/{lit}.vtf')
    glass = lrows[60][40]
    frame = lrows[2][2]
    check(lhd['format_name'] == 'DXT5' and glass[3] > 200 and frame[3] < 60, f'its glow mask: glass {glass}, frame {frame}')
    ed.settle(8)
    ed.shot('4_windows')

    # D. an own picture with transparent places, as a glowing sticker
    sign_mat, sign_vmt, _ = make(ed, sign_png, ['card:use:sticker', 'card:clear:cut', 'card:glow'], 'vyveska')
    check(sign_mat.startswith('overlays/mytex_'), f'a sticker goes among the overlays: {sign_mat}')
    t = decal_tool(ed)
    check(t.get('material') == sign_mat, f'«Наклейка» takes it at once: {t.get("material")}')
    text = open(sign_vmt, encoding='utf-8').read()
    check(all(k in text for k in ('"$alphatest" "1"', '"$selfillum" "1"', '"$decal" "1"', '"$decalscale"')), f'sticker keys: {text}')
    a, b = px(ed, (256, 511.5, 200), (280, 511.5, 200))
    drag(ed, a, b)
    check(any(o['material'].lower() == sign_mat for o in overlays(ed)), 'the sign is on the wall')
    ed.settle(8)
    ed.shot('5_sign')

    # E. the browser's pack filter
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    ed.click('face:browse', frames=8)
    ed.click('mat:pack', frames=4)
    ed.click(f'mat:pack:{p["id"]}', frames=8)
    ed.settle(8)
    tiles = [k for k in ed.rects() if k.startswith('mat:') and '/' in k and not k.startswith('mat:pack')]
    check(tiles and all(k[4:].startswith(('mytex_', 'overlays/mytex_')) for k in tiles), f'«Мои текстуры» in the filter shows only them: {tiles[:6]}')
    ed.shot('6_browser_mine')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)

    # save: the map remembers which packs it takes things from
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    side = vmf[:-4] + '.packs.json'
    sc = json.load(open(side, encoding='utf-8')) if os.path.isfile(side) else {}
    used = sc.get('packs') or []
    check(len(used) == 1 and used[0].get('name') == 'Мои текстуры' and used[0].get('uid') and used[0].get('things', 0) >= 4, f'{os.path.basename(side)}: {sc}')
    text = open(vmf, encoding='utf-8', errors='replace').read()
    # the fit face: the -x wall brush runs y -16..528, so its face is 544×256; the picture 256×128 once over it
    m = re.search(r'"material" "' + re.escape(gate_mat.upper()) + r'"\s*"uaxis" "\[([^\]]*)\] ([\d.]+)"\s*"vaxis" "\[([^\]]*)\] ([\d.]+)"', text, re.I)
    scales = sorted([float(m.group(2)), float(m.group(4))]) if m else []
    check(scales and abs(scales[0] - 2.0) < 0.01 and abs(scales[1] - 2.125) < 0.01, f'«Одна картинка на всю грань»: scale {scales} (256/128 and 544/256)')
finally:
    ed.stop()

ed = Ed(tag + 'r', args=[vmf])
try:
    ed.wait_loaded()
    st = ed.assets(op='state')
    check(not [x for x in st.get('missing', []) if 'mytex' in json.dumps(x)], f'reopened: nothing of «Мои текстуры» missing: {st.get("missing")}')
    ov = overlays(ed)
    check(len(ov) == 3 and all(o['sides'] and not o['lost'] for o in ov), f'reopened: three pictures on the wall: {[(o["material"], o["sides"]) for o in ov]}')
    ed.call(cmd='camera', pos=[256, 120, 128], ang=[0, 90])
    ed.settle(12)
    ed.shot('7_reopened')
    want = sorted({f'materials/{m}.{e}' for m in (brick_mat, gate_mat, dark, lit, sign_mat) for e in ('vmt', 'vtf')})
    check(sorted(x.lower() for x in st['pack']) == want, f'the build would pack exactly these: {st["pack"]}')

    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
    ed.wait_rect('build:go')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    job = {}
    while time.time() - t0 < 900:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running'):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'draft build: exit {job.get("exit")} {job.get("error")}')
    ed.settle(6)
    ed.shot('8_built')
    bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhtest/rhtest.bsp'
    if os.path.isfile(bsp):
        pak = bsp_pak_names(bsp)
        check(all(w in pak for w in want), f'the BSP pak has every picture: {[w for w in want if w not in pak]} missing')
        check(pak.get(f'materials/{brick_mat}.vtf') == open(vtf, 'rb').read(), 'the packed brick is the library file byte for byte')
        td = bsp_texdata_names(bsp)
        check(brick_mat in td and gate_mat in td, f'compiled faces use the own textures: {sorted(x for x in td if "mytex" in x)}')
        b = open(bsp, 'rb').read()
        o, n = struct.unpack_from('<ii', b, 8 + 45 * 16)
        tio = struct.unpack_from('<i', b, 8 + 6 * 16)[0]
        tdo = struct.unpack_from('<i', b, 8 + 2 * 16)[0]
        sto = struct.unpack_from('<i', b, 8 + 44 * 16)[0]
        sdo = struct.unpack_from('<i', b, 8 + 43 * 16)[0]
        names = []
        for k in range(n // 352):
            _id, ti, fc = struct.unpack_from('<ihH', b, o + k * 352)
            td_i = struct.unpack_from('<i', b, tio + ti * 72 + 68)[0]
            sid = struct.unpack_from('<i', b, tdo + td_i * 32 + 12)[0]
            so = struct.unpack_from('<i', b, sto + sid * 4)[0]
            names.append((b[sdo + so:b.index(b'\0', sdo + so)].decode('ascii', 'replace').lower(), fc & 0x3FFF))
        check(sorted(x for x, _ in names) == sorted([dark, lit, sign_mat]) and all(fc >= 1 for _, fc in names), f'BSP overlays with their materials and faces: {names}')
        # what the compilers said about the materials
        logs = ''
        for f in glob.glob(W + '/out/**/*.log', recursive=True):
            logs += open(f, encoding='utf-8', errors='replace').read()
        logs += log_text()
        bad = [ln for ln in logs.splitlines() if 'mytex' in ln.lower() and re.search(r'not found|missing|bad|error|can\'t', ln, re.I)]
        check(not bad, f'no compiler complaint about the own materials: {bad[:4]}')
    else:
        check(False, f'no BSP at {bsp}')
finally:
    ed.stop()
finish()
