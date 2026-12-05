"""«Зеркало» from «Игровые объекты», through real input, in «Простой» (the layout a fresh install starts in):
- the catalogue has the section «Зеркала и экраны» with «Зеркало», and its limit in plain words before it is used;
- a click on a wall hangs a mirror there (one brush, func_reflective_glass, the game's mirror face out of the wall,
  the other sides not drawn); a click on the floor is refused with a word by the pointer;
- the window shows a silvery sheen where the brick was; a click on the mirror selects it and opens its card;
- «шире» / «выше» on the card: the middle stays; Ctrl+Z / Ctrl+Y;
- a pool in front of the mirror and a second mirror across the room: both cards say so in plain words, the moment
  the second mirror is hung;
- save → reopen keeps both mirrors; the card at scale 1.25 and 1.5;
- draft builds with the game's compilers and with tools++: the BSP has the mirror entity and its face.
Not checked: how the game draws the reflection (no game run).
Usage: assets_mirror.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'mirror'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
GAME_WATER = 'nature/water_canals_water_murky'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
_t = open(vmf, encoding='utf-8').read()
# a shallow pool in the middle of the room, in front of the west wall
_t = _t.replace('}\nentity', box(160, 320, 0, 352, 480, 12, GAME_WATER, 40) + '}\nentity', 1)
# a mirror made elsewhere on the north wall: all glass, no mark of the editor
_t += 'entity\n{\n\t"id" "90"\n\t"classname" "func_reflective_glass"\n' + box(226, 510, 40, 286, 512, 120, 'GLASS/REFLECTIVEGLASS001', 91) + '}\n'
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(_t)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def simple_mode(ed, where):
    p = f'{W}/lad/RustyHammer/settings.json'
    s = json.load(open(p, encoding='utf-8')) if os.path.isfile(p) else {}
    check(s.get('simple', True) is True, f'{where}: the editor is in «Простой»')


def mirrors(ed):
    return ed.call(cmd='game', op='mirrors')['mirrors']


def ours(ed):
    """The mirrors hung by this check: not the one made elsewhere on the north wall."""
    return [x for x in mirrors(ed) if x['own']]


def by_brush(ed, b):
    return next(x for x in mirrors(ed) if x['brush'] == b)


def shown(ed, name):
    r, v = ed.rect(name), ed.view()
    return r is not None and r[1] >= v[1] and r[3] <= v[3]


def centre(ed):
    v = ed.view()
    return (v[0] + v[2]) / 2, (v[1] + v[3]) / 2


def facing(ed, yaw, at=(256, 120, 72)):
    """The camera in the room, level, looking at a wall: yaw 180 the west wall, 0 the east one."""
    ed.call(cmd='camera', pos=list(at), ang=[0, yaw])
    ed.settle(12)
    time.sleep(0.4)


def take_mirror(ed):
    if not ed.rect('thing:kind:mirror'):
        ed.key('Escape', frames=3)
        ed.click('seg:Вещи', frames=4)
        ed.click('seg:Каталог', frames=6)
        ed.click('cat:game', frames=8)
    for _ in range(30):
        if ed.rect('thing:kind:mirror'):
            break
        b = ed.rect('thing:panel')
        ed.inp({'move': [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2]}, {'wheel': -2}, frames=4)
    ed.click('thing:kind:mirror', frames=6)


def screen(ed, p):
    """Window point of a Source point: the 3D view is drawn under the side panel, so its middle is not the
    middle of the view's free part."""
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


WEST, EAST, NORTH = (0, 120, 72), (512, 120, 72), (256, 510, 80)


def hang(ed, yaw, at):
    facing(ed, yaw)
    take_mirror(ed)
    cx, cy = screen(ed, at)
    ed.inp({'move': [cx, cy]}, {'move': [cx + 1, cy]}, frames=5)
    g = (ed.call(cmd='ui').get('thing') or {}).get('ghost')
    n = len(mirrors(ed))
    ed.inp({'click': 'left'}, frames=10)
    wait(lambda: len(mirrors(ed)) > n, 'a mirror hung', 20)
    return g


def click_mirror(ed, yaw, at, cam=(256, 120, 72)):
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    facing(ed, yaw, cam)
    ed.click_at(*screen(ed, at), frames=8)
    wait(lambda: ed.rect('mirror:title'), 'the mirror card opened by a click', 20)
    ed.settle(4)


def panel_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    v = ed.view()
    right = lambda r: r and r[0] >= v[2] - 1
    cut = [c for c in t.get('cut') or [] if right(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if right(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the panel is cut or lies over another: {cut[:3]} {over[:3]}')


def mean_at_centre(ed, name):
    cx, cy = screen(ed, WEST)
    return mean_rgb(ed.shot(name), (cx - 20, cy - 30, cx + 20, cy + 30), step=3)


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        simple_mode(ed, 'scale 1.0')
        facing(ed, 180)
        brick = mean_at_centre(ed, '1_wall')
        take_mirror(ed)
        check(ed.rect('thing:group:glass') is not None and ed.rect('thing:kind:mirror') is not None, 'the catalogue has «Зеркала и экраны» with «Зеркало»')
        check(ed.rect('thing:mirror:limit') is not None, 'the mirror\'s limit is said before it is hung')
        panel_fits(ed, 'scale 1.0, «Зеркало» in the catalogue')
        ed.shot('2_catalogue')
        # the floor is not a wall
        ed.call(cmd='camera', pos=[256, 256, 200], ang=[89, 0])
        ed.settle(10)
        cx, cy = centre(ed)
        ed.inp({'move': [cx + 60, cy + 60]}, {'move': [cx + 61, cy + 60]}, frames=5)
        refuse = (ed.call(cmd='ui').get('thing') or {}).get('refuse')
        check(refuse == 'Зеркало вешают на стену', f'over the floor the pointer says where a mirror goes: {refuse}')
        n0 = len(mirrors(ed))
        ed.inp({'click': 'left'}, frames=10)
        check(len(mirrors(ed)) == n0, 'a click on the floor hangs nothing')

        g = hang(ed, 180, WEST)
        m = ours(ed)
        check(len(m) == 1, f'a click on the wall hangs one mirror: {m}')
        a = m[0]
        check(a['normal'] == [1, 0, 0] and abs(a['centre'][0] - 2) < 0.01 and a['w'] == 48 and a['h'] == 80, f'flat on the west wall, facing the room, 0.9 × 1.5 m: {a}')
        check(g and abs(g[0]) < 0.5 and abs(a['centre'][1] - g[1]) < 1 and abs(a['centre'][2] - g[2]) < 1 and abs(g[1] - WEST[1]) < 2, f'its back on the wall, its middle where the ghost and the click were: {g} → {a["centre"]}')
        check(wait(lambda: ed.rect('mirror:title'), 'card', 10) and shown(ed, 'mirror:warn:0'), 'its card opens at once, with its warnings in sight')
        check(ed.rect('brush:any_class') is None, 'the card offers no «Механизм» or «Сделать объектом игры» for a mirror')
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
        body = open(vmf, encoding='utf-8').read()
        k = body.find('"rh_mirror"')
        text = body[body.rfind('entity', 0, k):body.find('\nentity', k) if body.find('\nentity', k) > 0 else len(body)]
        check(text.upper().count('GLASS/REFLECTIVEGLASS001') == 1 and text.upper().count('TOOLS/TOOLSNODRAW') == 5, 'one face is the game\'s mirror, the other five are not drawn')
        check(any('вода' in w for w in a['warnings']), f'a pool in front of it: the card says water and a mirror share one reflection: {a["warnings"]}')
        check(any('Рядом другое зеркало' in w for w in a['warnings']), f'the mirror on the north wall: seen together, said on the card: {a["warnings"]}')
        ed.key('Escape', frames=3)
        ed.key('Escape', frames=3)
        facing(ed, 180)
        sheen = mean_at_centre(ed, '3_mirror')
        check(sheen[2] > sheen[0] and brick[0] > brick[2], f'the window shows a silvery sheen where the brick was: {[round(c) for c in brick]} → {[round(c) for c in sheen]}')

        click_mirror(ed, 180, WEST)
        warn = [k for k in ed.rects() if k.startswith('mirror:warn:')]
        check(len(warn) == len(a['warnings']) and all(shown(ed, k) for k in warn), f'a click on the mirror opens its card with every warning in sight: {warn}')
        ed.shot('4_card')
        panel_fits(ed, 'scale 1.0, the mirror card')
        ed.click('mirror:w:more', frames=8)
        ed.click('mirror:h:more', frames=8)
        b = wait(lambda: (lambda x: x if x['w'] == 56 and x['h'] == 88 else None)(by_brush(ed, a['brush'])), 'resized', 20)
        check(all(abs(b['centre'][k] - a['centre'][k]) < 0.01 for k in range(3)), f'«шире», «выше»: 56 × 88, the middle stays: {b}')
        ed.ctrl('z', frames=10)
        check(wait(lambda: by_brush(ed, a['brush'])['h'] == 80, 'undo', 20), 'Ctrl+Z takes «выше» back')
        ed.ctrl('y', frames=10)
        check(wait(lambda: by_brush(ed, a['brush'])['h'] == 88, 'redo', 20), 'Ctrl+Y does it again')

        # the one made elsewhere: its card, no size buttons that would rebuild it as a plain panel
        # off the spawn's box, which stands between the camera and the north wall
        click_mirror(ed, 90, (240, 510, 90), cam=(200, 120, 72))
        check(ed.rect('mirror:foreign') is not None and ed.rect('mirror:w:more') is None, 'a mirror made elsewhere: its card says how its size changes and offers no rebuild')
        ed.shot('4b_foreign')

        # a second mirror across the room: said on its card at once
        hang(ed, 0, EAST)
        ms = ours(ed)
        check(len(ms) == 2, f'a second mirror on the east wall: {len(ms)}')
        ed.settle(6)
        across = [x for x in ms if any('Напротив' in w for w in x['warnings'])]
        check(len(across) == 2, f'both mirrors say another hangs across the room: {[x["warnings"] for x in ms]}')
        check(shown(ed, 'mirror:warn:0') and 'Напротив' in by_brush(ed, max(x['brush'] for x in ms))['warnings'][0], 'the new mirror\'s card shows it the moment it is hung')
        ed.shot('5_second')
        ed.key('Escape', frames=3)
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    body = open(vmf, encoding='utf-8').read()
    check(body.count('"func_reflective_glass"') == 3, 'the saved map has the two hung mirrors and the one made elsewhere')
    ed = Ed(tag + 'r', args=[vmf])
    try:
        ed.wait_loaded()
        ms = ours(ed)
        check(sorted((x['w'], x['h']) for x in ms) == [(48, 80), (56, 88)], f'after a restart both mirrors are there, sizes kept: {ms}')
    finally:
        ed.stop()

    for scale in (1.25, 1.5):
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            simple_mode(ed, f'scale {scale}')
            take_mirror(ed)
            check(ed.rect('thing:mirror:limit') is not None, f'scale {scale}: «Зеркало» and its limit in the catalogue')
            panel_fits(ed, f'scale {scale}, «Зеркало» in the catalogue')
            click_mirror(ed, 180, (2, 120, 72))
            panel_fits(ed, f'scale {scale}, the mirror card')
            w0 = [x for x in mirrors(ed) if x['normal'] == [1, 0, 0]][0]['w']
            ed.click('mirror:w:less', frames=8)
            check(wait(lambda: [x for x in mirrors(ed) if x['normal'] == [1, 0, 0]][0]['w'] == w0 - 8, 'narrower', 20), f'scale {scale}: «уже» takes a click')
            ed.shot(f'card_{int(scale * 100)}')
        finally:
            ed.stop()

    check(os.path.isfile(TOOLSPP + '/vbsp++.exe'), 'tools++ is there, so its build is not the game compilers again')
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
            bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhtest/rhtest.bsp'
            data = open(bsp, 'rb').read() if os.path.isfile(bsp) else b''
            ents = bsp_lump(data, 0) if data else b''
            check(ents.count(b'"func_reflective_glass"') == 3, f'{label}: the BSP has the three mirrors')
            check('glass/reflectiveglass001' in (bsp_texdata_names(bsp) if data else set()), f'{label}: faces of the BSP are drawn with the game\'s mirror')
        finally:
            ed.stop()
    finish()
