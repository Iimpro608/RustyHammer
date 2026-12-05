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
# a reflection point: vbsp renames a shiny material per point, and the light must still be found under that name
vmf = make_map(extra='entity\n{\n\t"id" "102"\n\t"classname" "env_cubemap"\n\t"origin" "256 256 128"\n}\n')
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


def surface_lights(bsp):
    """emit_surface world lights vrad made: (origin, intensity). The game's vrad leaves their texinfo at 0, so they are
    told apart by where they stand."""
    b = open(bsp, 'rb').read()
    wl = bsp_lump(b, 15) if len(bsp_lump(b, 15)) else bsp_lump(b, 54)
    out = []
    for k in range(len(wl) // 88):
        if struct.unpack_from('<i', wl, k * 88 + 40)[0] == 0:
            out.append((struct.unpack_from('<3f', wl, k * 88), struct.unpack_from('<3f', wl, k * 88 + 12)))
    return out

if __name__ == '__main__':
    # ------------------------------------------------------------ made plain, then made to glow through its card
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is True, 'the editor is in «Простой»')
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
        card_click(ed, 'card:shiny')
        ed.click('card:create', frames=6)
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/{m}'
        wait(lambda: '"$selfillum" "1"' in open(base + '.vmt', encoding='utf-8').read(), 'the material glows')
        check('"$envmap"' in open(base + '.vmt', encoding='utf-8').read(), 'and shines')
        vtf = open(base + '.vtf', 'rb').read()
        check(struct.unpack_from('<i', vtf, 52)[0] == 15, 'the glowing picture carries an alpha mask (DXT5): the game glows only by it')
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
        # the glowing part shows the picture as it is, unlit (0.3 R + 0.59 G + 0.11 B of the panel is about 97);
        # the shine adds a little on top
        check(abs(b2 - 97) < 25 and abs(b2 - a) > 5, f'the wall shows its own picture in the view: {a:.0f} → {b2:.0f}')
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    for scale in (1.25, 1.5):
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is True, 'the editor is in «Простой»')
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

    check(os.path.isfile(TOOLSPP + '/vrad.exe') or os.path.isfile(TOOLSPP + '/bin/vrad.exe') or any(f.lower().startswith('vrad') for f in os.listdir(TOOLSPP)), f'tools++ is there: {TOOLSPP}')
    for label, tools in (('game compilers', 'none'), ('tools++', TOOLSPP)):
        shutil.rmtree(W + '/out', ignore_errors=True)
        ed = Ed(tag + ('g' if tools == 'none' else 'p'), args=[vmf], extra_env={'WF_TOOLSPP': tools})
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is True, 'the editor is in «Простой»')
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
            # what vrad was given and made, kept for a look when a check fails
            keep = f'{W}/keep_glow_{"game" if tools == "none" else "pp"}'
            shutil.rmtree(keep, ignore_errors=True)
            os.makedirs(keep)
            shutil.copy(bsp, keep)
            for d in {os.path.dirname(bsp), os.path.dirname(vmf)}:
                for f in os.listdir(d):
                    if f.lower().endswith(('.rad', '.log')):
                        shutil.copy(os.path.join(d, f), keep)
            print('  kept in', keep, os.listdir(keep), 'job:', {k: v for k, v in job.items() if k != 'lines'})
            pak = bsp_pak_names(bsp)
            for e in ('vmt', 'vtf'):
                check(pak.get(f'materials/{m}.{e}') == open(f'{base}.{e}', 'rb').read(), f'{label}: {m}.{e} packed byte for byte')
            patched = {n for n in bsp_texdata_names(bsp) if n.startswith('maps/') and m in n}
            check(patched, f'{label}: vbsp renamed the shiny wall for its reflection point: {sorted(patched)[:2]}')
            # the glowing wall is the room's only emitting face: its lights stand on the +x wall (x = 512)
            sl = surface_lights(bsp)
            on_wall = [s for s in sl if s[0][0] > 500]
            check(on_wall and len(on_wall) == len(sl), f'{label}: vrad made the renamed shiny wall a light: {len(on_wall)} of {len(sl)} surface lights on it')
            if on_wall:
                check(all(i[2] > i[0] for _, i in on_wall), f'{label}: it shines blue like the picture: {[tuple(round(v) for v in i) for _, i in on_wall[:2]]}')
            near, far = floor_colour(bsp, 400)
            check(near > far * 1.15, f'{label}: the floor by the wall is bluer than across the room: blue/red {near:.2f} against {far:.2f}')
        finally:
            ed.stop()
    finish()
