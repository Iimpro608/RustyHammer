"""«Одна анимация» on the card of an own texture, through real input:
- four pictures of one size dropped at once: the first card offers them as frames; ticked, the other three cards
  leave the list, the pace slider takes a click; the texture is one VTF of four frames with an AnimatedTexture proxy,
  the other pictures kept in the pack in order;
- in the view the wall steps through the four colours in their order;
- the card opened again keeps the animation and its pace; save → reopen: the same, the wall still steps;
- a GIF dropped alone is an animation at its own pace, its frames in the texture;
- pictures of different sizes: «Создать» says so on the card and makes nothing;
- the card at interface scale 1.25: the choice and the slider take clicks, nothing cut;
- draft builds with the game's compilers and with tools++ pack the material byte for byte and none of the kept
  pictures.
Not checked: how the game itself plays it (no game run).
Usage: assets_anim.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import os, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'anim'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
COLOURS = {'red': (220, 40, 40), 'green': (40, 200, 40), 'blue': (40, 60, 220), 'yellow': (220, 200, 40)}
ORDER = list(COLOURS)
frames = [png(f'{FILES}/Огонь {k + 1}.png', 128, 128, lambda x, y, c=c: c) for k, c in enumerate(COLOURS.values())]
odd = [png(f'{FILES}/Разные 1.png', 128, 128, lambda x, y: (200, 50, 50)), png(f'{FILES}/Разные 2.png', 64, 128, lambda x, y: (50, 200, 50))]


def gif(path, size, colours, delay_cs):
    """An animated GIF written by hand: one solid colour per frame, LZW kept at 3-bit codes by a clear code every
    two pixels."""
    pal = b''.join(bytes(c) for c in colours) + bytes(3 * (4 - len(colours)))
    out = bytearray(b'GIF89a' + struct.pack('<HHBBB', size, size, 0xF1, 0, 0) + pal)
    out += b'\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00'
    for k in range(len(colours)):
        out += b'\x21\xf9\x04\x00' + struct.pack('<H', delay_cs) + b'\x00\x00'
        out += b'\x2c' + struct.pack('<HHHHB', 0, 0, size, size, 0)
        codes = []
        for _ in range(0, size * size, 2):
            codes += [4, k, k]
        codes.append(5)
        bits, n, data = 0, 0, bytearray()
        for c in codes:
            bits |= c << n
            n += 3
            while n >= 8:
                data.append(bits & 255)
                bits >>= 8
                n -= 8
        if n:
            data.append(bits & 255)
        out += b'\x02'
        for i in range(0, len(data), 255):
            part = data[i:i + 255]
            out += bytes([len(part)]) + part
        out += b'\x00'
    out += b'\x3b'
    with open(path, 'wb') as f:
        f.write(out)
    return path


gif_path = gif(f'{FILES}/Мигалка.gif', 32, [(230, 30, 30), (30, 30, 230), (30, 230, 30)], 100)


def wait(pred, what, timeout=60):
    """The first true value of pred(), polled until timeout."""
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


def card_scroll(ed, name):
    for _ in range(40):
        r, body = ed.wait_rect(name), ed.rect('card:body')
        if body is None or (r[1] >= body[1] - 1 and r[3] <= body[3] + 1):
            return r
        ed.inp({'move': [(body[0] + body[2]) / 2, (body[1] + body[3]) / 2]}, {'wheel': 1 if r[1] < body[1] else -1}, frames=4)
    return ed.rect(name)


def card_click(ed, name, frames=4):
    card_scroll(ed, name)
    ed.click(name, frames=frames)


def set_pace(ed, frac):
    """A click on the pace slider at `frac` of its length."""
    before = ed.assets(op='state')['cards'][0]['anim']['fps']
    for _ in range(3):
        card_scroll(ed, 'card:anim:fps')
        # the card may still be settling after a scroll: the rect of the frame the click lands in
        ed.settle(4)
        r = ed.rect('card:anim:fps')
        ed.click_at(r[0] + 6 + (r[2] - r[0] - 12) * frac, (r[1] + r[3]) / 2, frames=4)
        v = ed.assets(op='state')['cards'][0]['anim']['fps']
        if v != before:
            return v
    return v


def card_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    box = ed.rect('card:window')
    inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
    cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')


def colour_of(rgb):
    """The frame colour a lit sample is nearest to, by direction (light only scales it)."""
    s = sum(rgb) or 1
    n = [v / s for v in rgb]
    best = min(COLOURS, key=lambda k: sum((n[i] - COLOURS[k][i] / sum(COLOURS[k])) ** 2 for i in range(3)))
    return best


def watch(ed, name, seconds=6.0, pos=(330, 256, 128), ang=(0, 0)):
    """Colours the middle of the view shows, in the order they come."""
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    ed.key('q', frames=6)
    ed.call(cmd='camera', pos=list(pos), ang=list(ang))
    ed.settle(12)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, v[1] + 250
    box = (cx - 120, cy - 90, cx + 120, cy + 90)
    seen, t0, k = [], time.time(), 0
    while time.time() - t0 < seconds:
        c = colour_of(mean_rgb(ed.shot(f'{name}_{k % 12}'), box, step=6))
        if not seen or seen[-1] != c:
            seen.append(c)
        k += 1
    return seen


def in_order(seen, order=ORDER):
    """Every step goes to the next frame (frames may be missed between two looks, never go back)."""
    if any(c not in order for c in seen):
        return False
    k = len(order)
    steps = [(order.index(b) - order.index(a)) % k for a, b in zip(seen, seen[1:])]
    if k == 3:
        return all(s == 1 for s in steps)
    return all(s in (1, 2) for s in steps) and steps.count(1) >= len(steps) // 2


def open_edit(ed):
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    ed.click('face:browse', frames=8)
    ed.click('mat:edit_own', frames=8)
    ed.wait_rect('card:create')
    return ed.assets(op='state')['cards'][0]


def vtf_frames(path):
    with open(path, 'rb') as f:
        h = f.read(64)
    return struct.unpack_from('<H', h, 24)[0]


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        ed.key('g', frames=6)
        fi = pick_face(ed, [120, 256, 128], [0, 0])
        check(fi.get('selected') == 1, f'the +x wall face is picked: {fi.get("material")}')
        ed.drop(*frames)
        ed.wait_rect('card:create')
        st = ed.assets(op='state')['cards']
        check(len(st) == 4 and st[0]['anim']['offered'] and st[0]['anim']['more'] == 3 and not st[0]['anim']['on'], f'four cards, the first offers the other three as frames: {[c["anim"] for c in st]}')
        ed.shot('1_card_offered')
        card_click(ed, 'card:anim')
        st = ed.assets(op='state')['cards']
        check(len(st) == 1 and st[0]['anim']['on'] and st[0]['anim']['frames'] == 4, f'ticked: one card of four frames: {[c["anim"] for c in st]}')
        # slow enough that the looks at the view (a few a second) never skip round a whole loop
        fps = set_pace(ed, 0.0)
        check(1.0 <= fps <= 2.0 and fps == int(fps), f'the pace slider took a click at its slow end: {fps}')
        ed.settle(4)
        ed.shot('2_card_anim')
        card_fits(ed, 'scale 1.0, animation')
        ed.click('card:create', frames=6)
        m = wait(lambda: face_mat(ed).startswith('mytex_') and face_mat(ed), 'the animation on the wall', 60)
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/{m}'
        vmt = open(base + '.vmt', encoding='utf-8').read()
        check(vtf_frames(base + '.vtf') == 4, f'the texture holds four frames: {vtf_frames(base + ".vtf")}')
        check('"AnimatedTexture"' in vmt and '"animatedtexturevar" "$basetexture"' in vmt and f'"animatedtextureframerate" "{fps:.2f}"' in vmt, f'the material steps its frames at {fps}: {vmt}')
        kept = sorted(os.listdir(f'{p["dir"]}/sources/{m}.frames'))
        check(len(kept) == 3 and [open(f'{p["dir"]}/sources/{m}.frames/{k}', 'rb').read() for k in kept] == [open(f, 'rb').read() for f in frames[1:]], f'the other pictures are kept in order: {kept}')
        seen = watch(ed, '3_view')
        check(set(seen) == set(ORDER) and in_order(seen), f'the wall steps through all four colours in their order: {seen}')

        card = open_edit(ed)
        check(card['anim']['on'] and card['anim']['frames'] == 4 and card['anim']['fps'] == fps, f'the card opened again keeps the animation: {card["anim"]}')
        ed.settle(4)
        ed.shot('4_card_again')
        ed.click('card:cancel', frames=4)

        # a GIF on the -x wall: its frames and its own pace
        ed.key('Escape', frames=4)
        ed.key('Escape', frames=4)
        ed.call(cmd='select', ids=[])
        ed.key('g', frames=6)
        fi = pick_face(ed, [400, 256, 128], [0, 180])
        check(fi.get('selected') == 1 and (fi.get('material') or '').lower() == 'brick/brickwall001a', f'the -x wall face alone is picked: {fi.get("selected")} {fi.get("material")}')
        ed.drop(gif_path)
        ed.wait_rect('card:create')
        g = wait(lambda: (lambda c: c if c['anim']['in_file'] > 1 else None)(ed.assets(op='state')['cards'][0]), 'the GIF read', 20)
        check(g['anim']['on'] and g['anim']['frames'] == 3 and g['anim']['fps'] == 1.0, f'a GIF is an animation at its own pace: {g["anim"]}')
        ed.settle(4)
        ed.shot('5_card_gif')
        ed.click('card:create', frames=6)
        gm = wait(lambda: (lambda x: x if x.startswith('mytex_') and x != m else None)(face_mat(ed)), 'the GIF on the wall', 60)
        gbase = f'{p["dir"]}/materials/{gm}'
        gv = open(gbase + '.vmt', encoding='utf-8').read()
        check(vtf_frames(gbase + '.vtf') == 3 and '"animatedtextureframerate" "1.00"' in gv, f'the GIF texture: {vtf_frames(gbase + ".vtf")} frames, {gv}')
        gseen = watch(ed, '5_gif_view', pos=(182, 256, 128), ang=(0, 180))
        check(set(gseen) == {'red', 'blue', 'green'} and in_order(gseen, ['red', 'blue', 'green']), f'the GIF wall steps red, blue, green: {gseen}')
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    ed = Ed(tag + 'r', args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        card = open_edit(ed)
        check(card['anim']['on'] and card['anim']['frames'] == 4 and card['anim']['fps'] == fps, f'after a restart the card remembers the animation: {card["anim"]}')
        ed.click('card:cancel', frames=4)
        seen = watch(ed, '6_reopened')
        check(set(seen) == set(ORDER) and in_order(seen), f'after a restart the wall still steps through all four: {seen}')
    finally:
        ed.stop()

    for scale in SCALES:
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
            ed.drop(*frames)
            ed.wait_rect('card:create')
            card_click(ed, 'card:anim')
            check(len(ed.assets(op='state')['cards']) == 1, f'scale {scale}: «Одна анимация» takes a click')
            # the middle of the widget: its right end is the number field
            v = set_pace(ed, 0.5)
            check(v >= 12, f'scale {scale}: the pace slider takes a click: {v}')
            card_fits(ed, f'scale {scale}, animation')
            ed.shot(f'card_anim_{int(scale * 100)}')
            card_click(ed, 'card:anim')
            check(len(ed.assets(op='state')['cards']) == 4, f'scale {scale}: unticked, the three pictures are cards again')
            for _ in range(4):
                ed.click('card:cancel', frames=4)
            if scale == 1.25:
                ed.drop(*odd)
                ed.wait_rect('card:create')
                card_click(ed, 'card:anim')
                ed.click('card:create', frames=6)
                c = wait(lambda: (lambda s: s[0] if s and s[0].get('error') else None)(ed.assets(op='state')['cards']), 'the size refusal', 30)
                check('одного размера' in c['error'] and '64×128' in c['error'], f'frames of two sizes are refused on the card: {c["error"]}')
                ed.settle(4)
                ed.shot('card_sizes_125')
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
            for mat, b in ((m, base), (gm, gbase)):
                for e in ('vmt', 'vtf'):
                    check(pak.get(f'materials/{mat}.{e}') == open(f'{b}.{e}', 'rb').read(), f'{label}: {mat}.{e} packed byte for byte')
                check(mat in bsp_texdata_names(bsp), f'{label}: the wall keeps {mat} in the BSP')
            check(not [k for k in pak if 'sources/' in k or k.endswith(('.png', '.gif'))], f'{label}: no kept picture is packed')
        finally:
            ed.stop()
    finish()
