"""«Светится в темноте» that really lights, through real input:
- a blue picture made into a wall texture of the +x wall, plain; then its card opened again («Изменить свою
  текстуру…»), «Светится в темноте» clicked, «Сохранить»: the wall in the view is brighter by its own picture;
- the card with the choice at interface scale 1.25 and 1.5: nothing cut, the tip shown;
- save → a draft build with the game's own compilers and one with tools++: the material and picture packed byte
  for byte, the VMT says $selfillum, vrad made the wall a light (emit_surface lights of that material in the BSP),
  and the floor's lightmap near the wall is bluer than across the room — the wall lit its surroundings.
Usage: assets_glow.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import os, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'glow'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
blue_png = png(f'{FILES}/Синяя панель.png', 128, 128, lambda x, y: (40, 90 + (x + y) % 20, 235))


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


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
    for _ in range(40):
        r, body = ed.wait_rect(name), ed.rect('card:body')
        if body is None or (r[1] >= body[1] - 1 and r[3] <= body[3] + 1):
            break
        ed.inp({'move': [(body[0] + body[2]) / 2, (body[1] + body[3]) / 2]}, {'wheel': 1 if r[1] < body[1] else -1}, frames=4)
    ed.click(name, frames=frames)


def mean_lum(path, box):
    rows = png_rows(path)
    x0, y0, x1, y1 = [int(v) for v in box]
    vals = [rows[y][x] for y in range(y0, y1, 3) for x in range(x0, x1, 3)]
    return sum(vals) / max(len(vals), 1)


def card_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    box = ed.rect('card:window')
    inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
    cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')


# ---------------------------------------------------------------- BSP readers
def lumps(b):
    return lambda i: bsp_lump(b, i)


def floor_colour(bsp, split_x):
    """Mean blue/red of the floor's first lightmap, luxels with x > split_x against x < 512 - split_x."""
    b = open(bsp, 'rb').read()
    L = lumps(b)
    light, faces = (L(8), L(7)) if len(L(8)) else (L(53), L(58))
    planes, texinfo = L(1), L(6)
    near, far = [0.0, 0.0], [0.0, 0.0]
    for k in range(len(faces) // 56):
        pn, side = struct.unpack_from('<HB', faces, k * 56)
        ti = struct.unpack_from('<h', faces, k * 56 + 10)[0]
        ofs = struct.unpack_from('<i', faces, k * 56 + 20)[0]
        ms, mt, sx, sy = struct.unpack_from('<4i', faces, k * 56 + 28)
        nx, ny, nz, dist = struct.unpack_from('<4f', planes, pn * 20)
        up = (nz > 0.99 and side == 0) or (nz < -0.99 and side == 1)
        if not up or abs(dist * (1 if nz > 0 else -1)) > 1 or ofs < 0 or ti < 0:
            continue
        ls = struct.unpack_from('<4f', texinfo, ti * 72 + 32)
        lt = struct.unpack_from('<4f', texinfo, ti * 72 + 48)
        det = ls[0] * lt[1] - ls[1] * lt[0]
        if abs(det) < 1e-9:
            continue
        for j in range(sy + 1):
            for i in range(sx + 1):
                s, t = ms + i + 0.5 - ls[3], mt + j + 0.5 - lt[3]
                x = (s * lt[1] - t * ls[1]) / det
                r, g, bl, e = struct.unpack_from('<BBBb', light, ofs + 4 * (j * (sx + 1) + i))
                m = 2.0 ** e
                acc = near if x > split_x else far if x < 512 - split_x else None
                if acc is not None:
                    acc[0] += r * m
                    acc[1] += bl * m
    return near[1] / max(near[0], 1e-6), far[1] / max(far[0], 1e-6)


def surface_lights(bsp, material):
    """emit_surface world lights vrad made from faces of `material` (or a vbsp patch of it)."""
    b = open(bsp, 'rb').read()
    L = lumps(b)
    wl = L(15) if len(L(15)) else L(54)
    ti, td, table, strings = L(6), L(2), L(44), L(43)
    out = []
    for k in range(len(wl) // 88):
        ix, iy, iz = struct.unpack_from('<3f', wl, k * 88 + 12)
        typ = struct.unpack_from('<i', wl, k * 88 + 40)[0]
        tinfo = struct.unpack_from('<i', wl, k * 88 + 80)[0]
        if typ != 0 or tinfo < 0:
            continue
        tdi = struct.unpack_from('<i', ti, tinfo * 72 + 68)[0]
        sid = struct.unpack_from('<i', td, tdi * 32 + 12)[0]
        o = struct.unpack_from('<i', table, sid * 4)[0]
        name = strings[o:strings.index(b'\0', o)].decode('latin1').lower()
        if material in name:
            out.append((ix, iy, iz))
    return out


if __name__ == '__main__':
    # ------------------------------------------------------------ made plain, then made to glow through its card
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        ed.key('g', frames=6)
        fi = pick_face(ed, [120, 256, 128], [0, 0])
        check(fi.get('selected') == 1, f'the +x wall face is picked: {fi.get("material")}')
        ed.drop(blue_png)
        ed.wait_rect('card:create')
        ed.click('card:create', frames=6)
        m = wait(lambda: face_mat(ed).startswith('mytex_') and face_mat(ed), 'the blue panel on the wall')
        head = dict(pos=[300, 256, 128], ang=[0, 0])
        ed.key('Escape', frames=4)
        ed.call(cmd='select', ids=[])
        ed.call(cmd='camera', **head)
        ed.settle(20)
        ed.shot('1_plain')
        ed.key('g', frames=6)
        pick_face(ed, [120, 256, 128], [0, 0])
        ed.click('face:browse', frames=8)
        ed.click('mat:edit_own', frames=8)
        ed.wait_rect('card:create')
        ed.inp({'move': [(lambda r: (r[0] + r[2]) / 2)(ed.wait_rect('card:glow')), (lambda r: (r[1] + r[3]) / 2)(ed.wait_rect('card:glow'))]}, frames=30)
        ed.shot('2_card_tip')
        card_click(ed, 'card:glow')
        ed.click('card:create', frames=6)
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/{m}'
        wait(lambda: '"$selfillum" "1"' in open(base + '.vmt', encoding='utf-8').read(), 'the material glows')
        ed.key('Escape', frames=4)
        ed.key('Escape', frames=4)
        ed.call(cmd='select', ids=[])
        ed.call(cmd='camera', **head)
        ed.settle(20)
        ed.shot('3_glow')
        v = ed.view()
        cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
        box = (cx - 150, cy - 100, cx + 150, cy + 100)
        a, b2 = mean_lum(f'{SHOTS}/{tag}_1_plain.png', box), mean_lum(f'{SHOTS}/{tag}_3_glow.png', box)
        check(b2 > a * 1.15, f'the wall lights itself in the view: {a:.0f} → {b2:.0f}')
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    for scale in (1.25, 1.5):
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            ed.drop(blue_png)
            ed.wait_rect('card:create')
            card_click(ed, 'card:glow')
            check(ed.assets(op='state')['cards'][0]['glow'], f'scale {scale}: the glow choice takes a click')
            r = ed.rect('card:glow')
            ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, frames=30)
            card_fits(ed, f'scale {scale}')
            ed.shot(f'card_{int(scale * 100)}')
            ed.click('card:cancel', frames=4)
        finally:
            ed.stop()

    for label, tools in (('game compilers', 'none'), ('tools++', TOOLSPP)):
        shutil.rmtree(W + '/out', ignore_errors=True)
        ed = Ed(tag + ('g' if tools == 'none' else 'p'), args=[vmf], extra_env={'WF_TOOLSPP': tools})
        try:
            ed.wait_loaded()
            tiles = [k for k in ed.rects() if 'Собрать' in k]
            ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
            ed.wait_rect('build:go')
            if ed.rect('build:mode:draft'):
                ed.click('build:mode:draft')
            ed.click('build:go', frames=6)
            t0, job = time.time(), {}
            while time.time() - t0 < 1200:
                job = ed.call(cmd='compile', op='status').get('job') or {}
                if job and not job.get('running'):
                    break
                time.sleep(1)
            check(job.get('exit') == 0, f'{label}: draft build: exit {job.get("exit")} {job.get("error")}')
            ed.shot(f'4_built_{"game" if tools == "none" else "pp"}')
            bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhtest/rhtest.bsp'
            pak = bsp_pak_names(bsp)
            for e in ('vmt', 'vtf'):
                check(pak.get(f'materials/{m}.{e}') == open(f'{base}.{e}', 'rb').read(), f'{label}: {m}.{e} packed byte for byte')
            sl = surface_lights(bsp, m)
            check(len(sl) > 0, f'{label}: vrad made the wall a light: {len(sl)} surface lights of {m}')
            if sl:
                check(all(i[2] > i[0] for i in sl), f'{label}: they shine blue like the picture: {sl[:2]}')
            near, far = floor_colour(bsp, 400)
            check(near > far * 1.15, f'{label}: the floor by the wall is bluer than across the room: blue/red {near:.2f} against {far:.2f}')
        finally:
            ed.stop()
    finish()
