"""«Новая карта» with a size and a ground of one's own, through input.
1) The card: «Свой размер», width and length typed in metres (Enter in a number does not make the map), the
   tile shows the size rounded to whole ground squares and the ground count says the same; «Свой…» opens the
   material window inside the card, a search and a click on a picture choose the ground, the tile shows its name.
2) «Создать»: the saved VMF has every ground square of that material, the ground and the sky shell have exactly
   the rounded non-square bounds, the editor's «Границы мира» sees the same box, the first view looks along the
   map from its corner.
3) Save → open again → save: the file is the same byte for byte; a draft build has no leak, every ground square,
   the sky, the material in the BSP and the world as wide and long as the VMF.
4) The card at interface scale 1.0, 1.25 and 1.5 in a 1280×800 window: no text cut or overlapping in the card, the
   heavy-size warning and the material window; «Создать» and «Назад» stay on screen.
Usage: newmap_custom.py [part]   (part 1-3 or 4; default all)"""
import os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

PART = sys.argv[1] if len(sys.argv) > 1 else 'all'
UPM = 52.4934
TILE = 512
WALL = 16


def snap(m):
    return min(max(round(m * UPM / TILE), 2), 62) * TILE


def until(f, timeout):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(0.2)
    return None


def fresh():
    shutil.rmtree(MAPS, ignore_errors=True)
    shutil.rmtree(W + '/lad', ignore_errors=True)
    shutil.rmtree(W + '/out', ignore_errors=True)
    for f in ('settings.json', 'prefs.json'):
        if os.path.exists(f'{W}/{f}'):
            os.remove(f'{W}/{f}')
    open(W + '/settings.json', 'w').write('{"tour_done": true}')
    os.makedirs(W + '/lad/RustyHammer', exist_ok=True)
    open(W + '/lad/RustyHammer/help_seen', 'w').write('1')


def type_number(e, mark, value):
    """A number field of the card: a click opens it for typing, Enter takes the value."""
    e.click(mark, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'}, frames=6)


def plane_box(text, only_disp=False):
    """min and max over the plane points of the world's solids (only those with a displacement when asked)."""
    lo, hi = [1e9] * 3, [-1e9] * 3
    t = text.replace('\r\n', '\n')
    world = t[t.index('\nworld\n'):t.index('\nentity\n')] if '\nentity\n' in t else t
    for solid in world.split('\tsolid\n')[1:]:
        if only_disp and 'dispinfo' not in solid:
            continue
        for m in re.finditer(r'"plane" "\(([^)]*)\) \(([^)]*)\) \(([^)]*)\)"', solid):
            for g in m.groups():
                p = [float(x) for x in g.split()]
                lo = [min(a, b) for a, b in zip(lo, p)]
                hi = [max(a, b) for a, b in zip(hi, p)]
    return lo, hi


def bsp_extra(path):
    data = open(path, 'rb').read()
    strings = B.lump(data, 43).split(b'\0')
    mats = {s.decode('latin1').lower() for s in strings if s}
    mins = struct.unpack_from('<3f', B.lump(data, 14), 0)
    maxs = struct.unpack_from('<3f', B.lump(data, 14), 12)
    return mats, mins, maxs


def texts_ok(e, where):
    e.settle(4)
    time.sleep(0.2)
    t = e.ui().get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    check(not cut and not over, f'{where}: no text cut ({[c["text"] for c in cut]}) or over another ({[(o["a"], o["b"]) for o in over]}), {t.get("texts", 0)} texts read')


def on_screen(e, name, vw=1280, vh=800):
    """Marks are in window pixels."""
    r = e.rect(name)
    return r, r is not None and r[0] >= 0 and r[1] >= 0 and r[2] <= vw + 1 and r[3] <= vh + 1


install_copy()

if PART in ('all', '1', '1-3'):
    fresh()
    e = Ed('nmcu', scale=1.0)
    try:
        e.settle(10)
        e.click('start:new', frames=6)
        e.wait_rect('newmap:create')
        print(e.shot('card'))
        e.click('newmap:name')
        e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Свой край'}, frames=4)
        e.click('newmap:size:custom', frames=6)
        e.wait_rect('newmap:width')
        W_M, L_M = 150, 60
        type_number(e, 'newmap:width', W_M)
        check(e.app().get('new_map') is True and e.rect('newmap:create') is not None, 'Enter in the width field leaves the card open')
        type_number(e, 'newmap:length', L_M)
        check(e.app().get('new_map') is True, 'Enter in the length field leaves the card open')
        WX, LY = snap(W_M), snap(L_M)
        # squares lie on the 512 grid: an odd count leaves the centre half a square east or north of 0
        LO = [-(WX // TILE // 2) * TILE, -(LY // TILE // 2) * TILE]
        HI = [LO[0] + WX, LO[1] + LY]
        print(e.shot('custom_size'))

        e.click('newmap:ground:custom', frames=8)
        e.wait_rect('mat:search', 30)
        check(e.rect('newmap:create') is None and e.rect('newmap:pick:back') is not None, 'the material window is shown in the card, with «Назад»')
        check(e.rect('mat:only_map') is None and e.rect('mat:own_picture') is None, 'no map-only switch and no import in a card without a map')
        e.click('mat:search')
        e.inp({'text': 'grassfloor'}, frames=8)
        tiles = until(lambda: sorted(k for k in e.rects() if k.startswith('mat:') and '/' in k), 60)
        check(bool(tiles), f'the search finds pictures: {tiles[:5] if tiles else tiles}')
        time.sleep(2)
        print(e.shot('picker'))
        MAT = tiles[0][4:]
        e.click(tiles[0], frames=8)
        e.wait_rect('newmap:create')
        check(e.rect('mat:search') is None, 'a click on a picture brings the card back')
        print(e.shot('custom_ground'))

        # what the card shows: a dry run of the same request is what «Создать» will make
        dry = e.call(cmd='new_map', name='Свой край', size='custom', width=W_M * UPM, length=L_M * UPM, ground='custom', material=MAT, time='dusk', dir=MAPS, dry=True)
        check(dry['width'] == WX and dry['length'] == LY and dry['tiles'] == (WX // TILE) * (LY // TILE), f'rounded to whole squares: {dry["width"]} × {dry["length"]}, {dry["tiles"]} squares')

        e.click('newmap:create', frames=6)
        e.wait_loaded()
        e.settle(20)
        a = e.app()
        path = a.get('map') or ''
        print(e.shot('opened'))
        check(path.replace('\\', '/').endswith('svoy_kray/svoy_kray.vmf'), f'opened the new file: {path}')
        t = open(path, encoding='utf-8').read()
        n = (WX // TILE) * (LY // TILE)
        ga = ground_alphas(path)
        check(t.count('dispinfo') == n, f'{n} ground squares: {t.count("dispinfo")}')
        check(set(ga) == {MAT.upper()}, f'every ground square is {MAT}: {sorted(ga)}')
        glo, ghi = plane_box(t, only_disp=True)
        check(glo[:2] == LO and ghi[:2] == HI, f'the ground spans {WX} × {LY} on the square grid, {LO} .. {HI}: {glo} .. {ghi}')
        slo, shi = plane_box(t)
        check(slo[:2] == [LO[0] - WALL, LO[1] - WALL] and shi[:2] == [HI[0] + WALL, HI[1] + WALL], f'the sky shell closes it: {slo} .. {shi}')
        # the window counts the ground squares while it is open
        b = e.call(cmd='bounds', show=True)
        e.settle(4)
        b = e.call(cmd='bounds')
        e.call(cmd='bounds', show=False)
        check(b['box']['lo'][:2] == LO and b['box']['hi'][:2] == HI and b['movable'] and b['tiles'] == n, f'«Границы мира» sees the same box: {b["box"]}, {b["tiles"]} squares')
        cam = e.call(cmd='status')['camera']
        import math
        want_yaw = math.degrees(math.atan2(LY, WX))
        cx, cy = (LO[0] + HI[0]) / 2, (LO[1] + HI[1]) / 2
        check(abs(cam['pos'][0] - (cx - WX / 2 * 0.62)) < 2 and abs(cam['pos'][1] - (cy - LY / 2 * 0.62)) < 2 and abs(((cam['ang'][1] - want_yaw + 180) % 360) - 180) < 1,
              f'the first view stands over the south-west corner and looks along the map: {cam}')

        # save, open again, save: nothing changes
        e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
        until(lambda: not e.call(cmd='status').get('dirty'), 20)
        first = open(path, 'rb').read()
        e.call(cmd='app', op='open', path=path, force=True)
        until(lambda: e.call(cmd='status').get('loaded'), 120)
        e.wait_loaded()
        e.settle(10)
        e.call(cmd='save')
        until(lambda: not e.call(cmd='status').get('dirty'), 20)
        second = open(path, 'rb').read()
        check(first == second, f'save → open → save gives the same file ({len(first)} / {len(second)} bytes)')
        e.call(cmd='bounds', show=True)
        e.settle(4)
        b2 = e.call(cmd='bounds')
        e.call(cmd='bounds', show=False)
        check(b2['box'] == b['box'] and b2['tiles'] == n, f'and the same box after opening again: {b2["box"]}')

        e.call(cmd='compile', op='start', mode='draft')
        job = until(lambda: (lambda j: j if j and not j['running'] else None)(e.call(cmd='compile', op='status')['job']), 600)
        check(job and job['exit'] == 0 and not job['error'], f'draft built: {job and (job["exit"], job["error"])}')
        out = job and (job.get('finished') or {}).get('out')
        if out:
            log = os.path.join(os.path.dirname(out), 'vbsp.log')
            text = open(log, encoding='utf-8', errors='replace').read() if os.path.exists(log) else ''
            check(bool(text) and 'leaked' not in text.lower(), 'no leak in vbsp.log')
            r = B.read(out)
            check(r['dispinfo'] == n, f'every ground square built: {r["dispinfo"]} of {n}')
            check(r['sky_faces'] >= 5, f'sky faces: {r["sky_faces"]}')
            mats, mins, maxs = bsp_extra(out)
            check(MAT.lower() in mats, f'the ground material is in the BSP: {MAT}')
            check(all(abs(mins[k] - (LO[k] - WALL)) <= 1 and abs(maxs[k] - (HI[k] + WALL)) <= 1 for k in (0, 1)),
                  f'the built world is {WX} × {LY} inside its walls: {mins} .. {maxs}')
        print(e.shot('built'))
    finally:
        e.stop()

if PART in ('all', '4'):
    for scale in (1.0, 1.25, 1.5):
        fresh()
        e = Ed(f'nmcu_fit{int(scale * 100)}', scale=scale, size='1280x800')
        try:
            # the text audit runs over an open map: the card is opened from «Файл» there
            e.settle(5)
            e.call(cmd='new_map', name='под карточкой', size='small', ground='grass', time='day', dir=MAPS, force=True)
            e.wait_loaded()
            e.settle(20)
            e.key('Escape', frames=6)
            e.click('menu:Файл', frames=6)
            e.click('file:new', frames=8)
            e.wait_rect('newmap:create')
            check(e.ui().get('texts', {}).get('texts', 0) > 20, f'{scale}: the text audit reads the screen ({e.ui().get("texts", {}).get("texts")} texts)')
            texts_ok(e, f'{scale}: the card')
            e.click('newmap:size:custom', frames=6)
            e.wait_rect('newmap:width')
            type_number(e, 'newmap:width', 600)
            type_number(e, 'newmap:length', 500)
            check(e.rect('newmap:heavy') is not None, f'{scale}: a heavy size is warned about')
            texts_ok(e, f'{scale}: the card with a heavy size of its own')
            r, ok = on_screen(e, 'newmap:create')
            check(ok, f'{scale}: «Создать» is on screen: {r}')
            print(e.shot('card_heavy'))
            e.click('newmap:ground:custom', frames=8)
            e.wait_rect('mat:search', 30)
            until(lambda: any(k.startswith('mat:') and '/' in k for k in e.rects()), 60)
            time.sleep(2)
            texts_ok(e, f'{scale}: the material window in the card')
            r, ok = on_screen(e, 'newmap:pick:back')
            check(ok, f'{scale}: «Назад» is on screen: {r}')
            print(e.shot('picker'))
            e.key('Escape', frames=6)
            check(e.rect('newmap:create') is not None and e.app().get('new_map') is True, f'{scale}: Esc in the material window goes back to the card')
            e.key('Escape', frames=6)
            check(not e.app().get('new_map'), f'{scale}: Esc on the card closes it')
        finally:
            e.stop()
finish()
