"""«Движется» on the card of an own texture, through real input:
- a dark picture with one white spot, «Одна картинка на всю грань» on the +x wall, «Течёт» → «вправо»: the VMT
  scrolls it (TextureScroll, angle 180), and in the view the spot is seen going right between two frames;
- its card opened again: «Течёт» kept; «Крутится» → «по часовой», «Сохранить»: the spot turns clockwise about the
  middle of the wall in the view;
- save → reopen: the card remembers «Крутится», the wall still moves;
- the card at interface scale 1.25: the choices take clicks, nothing cut;
- draft builds with the game's compilers and with tools++ pack the material byte for byte.
Not checked: how the game itself plays it (no game run).
Usage: assets_motion.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import math, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'motion'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
# a big spot near the top, a small one to its right (the picture's +u) and a middle one below it (+v): from them a
# frame tells which way the picture lies on the wall (a wall may show it mirrored, as the game does too)
# all three within a third of the picture: the same spot of the next repeat is always farther
MARKS = ((64, 30, 13), (100, 30, 6), (64, 64, 9))
spot_png = png(f'{FILES}/Пятно.png', 128, 128, lambda x, y: (250, 250, 250) if any((x - a) ** 2 + (y - b) ** 2 < r * r for a, b, r in MARKS) else (35, 40, 45))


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


def card_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    box = ed.rect('card:window')
    inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
    cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')


def spots(path, box):
    """Bright blobs inside `box` of a frame (step 2 grid, 4-connected): (x, y, size)."""
    rows = png_rows(path)
    x0, y0, x1, y1 = [int(v) for v in box]
    vals = [rows[y][x] for y in range(y0, y1, 2) for x in range(x0, x1, 2)]
    cut = (min(vals) + max(vals)) / 2
    on = {(x, y) for y in range(y0, y1, 2) for x in range(x0, x1, 2) if rows[y][x] > cut}
    out = []
    while on:
        stack, xs, ys = [on.pop()], [], []
        while stack:
            x, y = stack.pop()
            xs.append(x)
            ys.append(y)
            for n in ((x + 2, y), (x - 2, y), (x, y + 2), (x, y - 2)):
                if n in on:
                    on.remove(n)
                    stack.append(n)
        if len(xs) > 4:
            out.append((sum(xs) / len(xs), sum(ys) / len(ys), len(xs)))
    return out


def marks(found, centre):
    """The big spot nearest the middle, and the small and middle ones of the same picture beside it."""
    if not found:
        return None
    top = max(s[2] for s in found)
    big = [s for s in found if s[2] > 0.7 * top]
    mid = [s for s in found if 0.3 * top < s[2] <= 0.7 * top]
    small = [s for s in found if s[2] <= 0.3 * top]
    if not (big and mid and small):
        return None
    b = min(big, key=lambda s: math.dist(s[:2], centre))
    u = min(small, key=lambda s: math.dist(s[:2], b[:2]))
    v = min(mid, key=lambda s: math.dist(s[:2], b[:2]))
    return b[:2], (u[0] - b[0], u[1] - b[1]), (v[0] - b[0], v[1] - b[1])


def follow(ed, name, box, centre):
    """The big spot and the picture's axes in one frame, where that spot is a moment later, and the axes then."""
    for attempt in range(6):
        pa = ed.shot(f'{name}_a{attempt}')
        t0 = time.time()
        time.sleep(0.4)
        pb = ed.shot(f'{name}_b{attempt}')
        dt = time.time() - t0
        a = marks(spots(pa, box), centre)
        b = spots(pb, box)
        if not a or not b:
            continue
        top = max(s[2] for s in b)
        nb = min((s[:2] for s in b if s[2] > 0.7 * top), key=lambda p: math.dist(p, a[0]))
        # a spot that wrapped round the wall between the frames is a different one: look again
        if 1.5 < math.dist(a[0], nb) < (box[2] - box[0]) / 4:
            return a, nb, dt, marks(b, centre)
    return None

def drawn_box(ed):
    v = ed.view()
    # the wall fills the view at this camera; the key hints and messages lie over its lower part
    return (v[0] + 20, v[1] + 60, v[2] - 20, v[1] + 480), ((v[0] + v[2]) / 2, v[1] + 270)


def head(ed):
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    # the message about the made texture fades
    time.sleep(4)
    # nearest place from which the picture's three spots are seen whole: how large the picture lies on the wall
    # is the face's business, not this check's
    # the build tool's bar lies over the top of the view: back to «Двигать»
    ed.key('q', frames=6)
    # near enough that the dark wall fills the view (bricks around would read as spots), far enough for all three
    for x in (430, 400, 370, 340, 300):
        ed.call(cmd='camera', pos=[x, 256, 128], ang=[0, 0])
        ed.settle(12)
        box, centre = drawn_box(ed)
        found = spots(ed.shot(f'head_{x}'), box)
        if marks(found, centre):
            print(f'  the camera stands at x={x}')
            return
    print('  the picture\'s spots were not found from any place')


def open_edit(ed):
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    ed.click('face:browse', frames=8)
    ed.click('mat:edit_own', frames=8)
    ed.wait_rect('card:create')
    return ed.assets(op='state')['cards'][0]


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        ed.key('g', frames=6)
        fi = pick_face(ed, [120, 256, 128], [0, 0])
        check(fi.get('selected') == 1, f'the +x wall face is picked: {fi.get("material")}')
        ed.drop(spot_png)
        ed.wait_rect('card:create')
        card_click(ed, 'card:motion:flow')
        card_click(ed, 'card:motion:right')
        ed.settle(4)
        ed.shot('1_card_flow')
        c = ed.assets(op='state')['cards'][0]
        check(c['motion'].get('kind') == 'flow' and c['motion'].get('angle') == 180.0 and abs(c['motion'].get('speed', 0) - 0.2) < 1e-6, f'the card flows to the right: {c["motion"]}')
        ed.click('card:create', frames=6)
        m = wait(lambda: face_mat(ed).startswith('mytex_') and face_mat(ed), 'the spot on the wall')
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/{m}'
        vmt = open(base + '.vmt', encoding='utf-8').read()
        check('"texturescrollvar" "$basetexturetransform"' in vmt and '"texturescrollangle" "180.0"' in vmt, f'the material scrolls: {vmt}')
        head(ed)
        box, centre = drawn_box(ed)
        f = follow(ed, '2_flow', box, centre)
        check(f is not None, 'the spot moves between two frames')
        if f:
            ((ax, ay), u, _), (bx, by), dt, _ = f
            # «вправо» is towards the picture's right edge, wherever the wall shows that edge
            along = ((bx - ax) * u[0] + (by - ay) * u[1]) / max(math.hypot(*u), 1e-6)
            check(along > 0.8 * math.dist((ax, ay), (bx, by)), f"the spot goes towards the picture's right edge: ({ax:.0f},{ay:.0f}) → ({bx:.0f},{by:.0f}) in {dt:.2f} s, its +u on screen {u[0]:+.0f},{u[1]:+.0f}")

        card = open_edit(ed)
        check(card['motion'].get('kind') == 'flow', f'the card opened again flows: {card["motion"]}')
        card_click(ed, 'card:motion:spin')
        card_click(ed, 'card:motion:cw')
        ed.settle(4)
        ed.shot('3_card_spin')
        ed.click('card:create', frames=6)
        wait(lambda: '"LinearRamp"' in open(base + '.vmt', encoding='utf-8').read(), 'the material turns')
        vmt = open(base + '.vmt', encoding='utf-8').read()
        check('TextureScroll' not in vmt and '"rotateVar" "$rh_angle"' in vmt and '"rate" "-60.00"' in vmt, f'the scroll gave way to a turn: {vmt}')
        head(ed)
        box, centre = drawn_box(ed)
        f = follow(ed, '4_spin', box, centre)
        check(f is not None, 'the turning spot moves between two frames')
        if f:
            ((ax, ay), u, v), (bx, by), dt, later = f
            # the picture's own +u arrow, not one spot: a plain flow moves a spot round any point but never turns
            # the arrow. Screen y runs down, so a clockwise turn grows atan2. A wall that shows the picture mirrored
            # turns it the other way on screen, as the game does: clockwise is as the picture is seen on the card
            mirrored = u[0] * v[1] - u[1] * v[0] < 0
            check(later is not None, "the picture's axes are found again a moment later")
            if later:
                u2 = later[1]
                turn = math.degrees(math.atan2(u2[1], u2[0]) - math.atan2(u[1], u[0]))
                turn = (turn + 180) % 360 - 180
                check((-turn if mirrored else turn) > 2, f'the picture turns clockwise as it lies: its +u arrow {turn:+.1f}° on screen in {dt:.2f} s, mirrored on this wall: {mirrored}')
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    ed = Ed(tag + 'r', args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        card = open_edit(ed)
        check(card['motion'] == {'kind': 'spin', 'speed': -60.0}, f'after a restart the card remembers the turn: {card["motion"]}')
        ed.click('card:cancel', frames=4)
        head(ed)
        box, centre = drawn_box(ed)
        check(follow(ed, '5_reopened', box, centre) is not None, 'after a restart the wall still turns')
    finally:
        ed.stop()

    for scale in SCALES:
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
            ed.drop(spot_png)
            ed.wait_rect('card:create')
            card_click(ed, 'card:motion:flow')
            card_click(ed, 'card:motion:up')
            check(ed.assets(op='state')['cards'][0]['motion'].get('angle') == 90.0, f'scale {scale}: «вверх» takes a click')
            card_fits(ed, f'scale {scale}, flow')
            ed.shot(f'card_flow_{int(scale * 100)}')
            card_click(ed, 'card:motion:spin')
            card_click(ed, 'card:motion:ccw')
            check(ed.assets(op='state')['cards'][0]['motion'].get('speed', 0) > 0, f'scale {scale}: «против часовой» takes a click')
            card_fits(ed, f'scale {scale}, spin')
            ed.shot(f'card_spin_{int(scale * 100)}')
            ed.click('card:cancel', frames=4)
        finally:
            ed.stop()

    for label, tools in (('game compilers', 'none'), ('tools++', TOOLSPP)):
        shutil.rmtree(W + '/out', ignore_errors=True)
        ed = Ed(tag + ('g' if tools == 'none' else 'p'), args=[vmf], extra_env={'WF_TOOLSPP': tools})
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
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
            bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhtest/rhtest.bsp'
            pak = bsp_pak_names(bsp) if os.path.isfile(bsp) else {}
            for e in ('vmt', 'vtf'):
                check(pak.get(f'materials/{m}.{e}') == open(f'{base}.{e}', 'rb').read(), f'{label}: {m}.{e} packed byte for byte')
            check(m in bsp_texdata_names(bsp), f'{label}: the wall keeps the moving material in the BSP')
        finally:
            ed.stop()
    finish()
