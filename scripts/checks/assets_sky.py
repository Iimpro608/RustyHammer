"""«Небо» on the card of an own texture, through real input:
- a panorama twice as wide as high dropped on the window: its card starts as «Небо»; «Создать» makes six faces under
  materials/skybox and makes them the map's sky (undo takes it back);
- in the view the sky shows the panorama the right way round: east the middle of the picture, then south, north,
  west and straight up each their own colour;
- the own sky is in «Мир» → «Сменить небо…» and takes a click there;
- six pictures named by their sides dropped at once make one card and one sky; a picture that is not a panorama
  says so on the card;
- save → reopen: the map keeps the sky; the card at scale 1.25;
- draft builds with the game's compilers and with tools++ pack the twelve sky files byte for byte, and the BSP
  names the sky.
Not checked: how the game itself shows it (no game run).
Usage: assets_sky.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'sky'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
# the roof is sky, as on a real map: open to the sky and closed for the compilers
_t = open(vmf, encoding='utf-8').read()
_roof = box(-16, -16, 256, 512 + 16, 512 + 16, 256 + 16, WALL, 3)
assert _roof in _t
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(_t.replace(_roof, box(-16, -16, 256, 512 + 16, 512 + 16, 256 + 16, 'TOOLS/TOOLSSKYBOX', 3)))
COLOURS = {'east': (220, 40, 40), 'south': (40, 200, 40), 'north': (40, 60, 220), 'west': (220, 200, 40), 'up': (240, 240, 240), 'down': (30, 30, 30)}


def pano_pixel(x, y, w=1024, h=512):
    u, v = x / w, y / h
    if v < 0.2:
        return COLOURS['up']
    if v > 0.8:
        return COLOURS['down']
    if 0.375 <= u < 0.625:
        return COLOURS['east']
    if 0.625 <= u < 0.875:
        return COLOURS['south']
    if 0.125 <= u < 0.375:
        return COLOURS['north']
    return COLOURS['west']


pano = png(f'{FILES}/Закат 360.png', 1024, 512, pano_pixel)
SIDES = {'rt': 'east', 'ft': 'south', 'lf': 'west', 'bk': 'north', 'up': 'up', 'dn': 'down'}
six = [png(f'{FILES}/Ясно_{s}.png', 64, 64, lambda x, y, c=COLOURS[n]: c) for s, n in SIDES.items()]
square = png(f'{FILES}/Облака.png', 256, 256, lambda x, y: (120, 160, 220))


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def sky_name(ed):
    return ed.call(cmd='world', op='info').get('sky')


def colour_of(rgb):
    best, dist = None, 1e9
    for k, c in COLOURS.items():
        d = sum((rgb[i] - c[i]) ** 2 for i in range(3))
        if d < dist:
            best, dist = k, d
    return best, dist ** 0.5


def look(ed, name, ang):
    """The colour of the sky straight ahead, from high above the open room."""
    ed.call(cmd='camera', pos=[256, 256, 900], ang=list(ang))
    ed.settle(12)
    time.sleep(0.5)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    rgb = mean_rgb(ed.shot(name), (cx - 60, cy - 60, cx + 60, cy + 60), step=4)
    return colour_of(rgb), rgb


def directions(ed, prefix):
    out = {}
    for want, ang in (('east', (0, 0)), ('south', (0, -90)), ('north', (0, 90)), ('west', (0, 180)), ('up', (-89, 0))):
        (got, d), rgb = look(ed, f'{prefix}_{want}', ang)
        out[want] = got
        check(got == want and d < 90, f'{prefix}: looking {want} the sky is {got} ({[round(c) for c in rgb]})')
    return out


def card_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    box = ed.rect('card:window')
    inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
    cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')


def scrolled_click(ed, name, over):
    """Clicks a mark inside a scrolling panel, wheeling it into sight first."""
    for _ in range(40):
        r = ed.rect(name)
        if r and r[1] > 60 and r[3] < 740:
            break
        ed.inp({'move': over}, {'wheel': -1 if (r is None or r[3] >= 740) else 1}, frames=4)
    ed.click(name, frames=6)


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        stock = sky_name(ed)
        ed.drop(pano)
        ed.wait_rect('card:create')
        c = ed.assets(op='state')['cards'][0]
        check(c['usage'] == 'sky', f'a panorama starts as «Небо»: {c["usage"]}')
        check(ed.rect('card:sky:warn') is None, 'a panorama gets no warning')
        ed.settle(4)
        ed.shot('1_card_pano')
        card_fits(ed, 'scale 1.0, panorama')
        ed.click('card:create', frames=6)
        name = wait(lambda: (lambda s: s if s and s != stock else None)(sky_name(ed)), 'the sky of the map changed')
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/skybox/{name}'
        files = {s: (os.path.isfile(base + s + '.vmt'), os.path.isfile(base + s + '.vtf')) for s in SIDES}
        check(all(a and b for a, b in files.values()), f'six faces made for {name}: {files}')
        ed.key('Escape', frames=4)
        directions(ed, '2_pano')
        ed.ctrl('z', frames=10)
        check(wait(lambda: sky_name(ed) == stock, 'undo', 20), f'undo brings the old sky back: {sky_name(ed)}')

        # the own sky in «Мир»
        ed.click('tab:world', frames=8)
        panel = ed.rect('tab:world')
        over = [panel[0] + 40, 400]
        scrolled_click(ed, 'world:sky_pick', over)
        scrolled_click(ed, f'world:sky:{name}', over)
        check(wait(lambda: sky_name(ed) == name, 'picked in «Мир»', 20), f'the own sky takes a click in «Мир»: {sky_name(ed)}')
        ed.settle(6)
        ed.shot('3_world_pick')

        # six pictures by their sides
        ed.drop(*six)
        ed.wait_rect('card:create')
        st = ed.assets(op='state')['cards']
        check(len(st) == 1 and st[0]['usage'] == 'sky' and st[0]['sides'] == 6 and st[0]['title'] == 'Ясно', f'six sides make one sky card: {[(c["title"], c["usage"], c["sides"]) for c in st]}')
        ed.settle(4)
        ed.shot('4_card_six')
        ed.click('card:create', frames=6)
        name6 = wait(lambda: (lambda s: s if s and s not in (stock, name) else None)(sky_name(ed)), 'the six-sided sky')
        ed.key('Escape', frames=4)
        directions(ed, '5_six')

        # a picture that is not a panorama says so where it is chosen
        ed.drop(square)
        ed.wait_rect('card:create')
        ed.click('card:use:sky', frames=6)
        check(ed.rect('card:sky:warn') is not None, 'a square picture as «Небо»: the card warns it is not a panorama')
        ed.shot('6_card_square')
        ed.click('card:cancel', frames=4)

        # back to the panorama sky for the builds
        ed.call(cmd='world', op='sky', sky=name)
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    ed = Ed(tag + 'r', args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        check(sky_name(ed) == name, f'after a restart the map keeps its own sky: {sky_name(ed)}')
        # a map without light of its own opens in even light with the sky off
        ed.call(cmd='env', sky=True)
        directions(ed, '7_reopened')
    finally:
        ed.stop()

    for scale in SCALES:
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
            ed.drop(square)
            ed.wait_rect('card:create')
            ed.click('card:use:sky', frames=6)
            check(ed.assets(op='state')['cards'][0]['usage'] == 'sky', f'scale {scale}: «Небо» takes a click')
            check(ed.rect('card:sky:warn') is not None, f'scale {scale}: the warning shows')
            card_fits(ed, f'scale {scale}, sky')
            ed.shot(f'card_sky_{int(scale * 100)}')
            ed.click('card:cancel', frames=4)
        finally:
            ed.stop()

    check(os.path.isfile(TOOLSPP + '/vbsp++.exe'), 'tools++ is there, so its build is not the game compilers again')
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
            for s in SIDES:
                for e in ('vmt', 'vtf'):
                    check(pak.get(f'materials/skybox/{name}{s}.{e}') == open(f'{base}{s}.{e}', 'rb').read(), f'{label}: skybox/{name}{s}.{e} packed byte for byte')
            ents = bsp_lump(open(bsp, 'rb').read(), 0).decode('latin-1') if os.path.isfile(bsp) else ''
            check(f'"skyname" "{name}"' in ents, f'{label}: the BSP names the sky {name}')
        finally:
            ed.stop()
    finish()
