"""«Экран с камеры» from «Игровые объекты», through real input, in «Простой» (the layout a fresh install starts in):
- the catalogue has «Экран с камеры» in «Зеркала и экраны», and its limit in plain words before it is used;
- a click on a wall hangs a screen (one brush, func_monitor, the game's camera screen face out of the wall, the
  other sides not drawn); the floor is refused with a word by the pointer; the tool then asks for the camera, and
  a click on the opposite wall puts it there looking into the room, the screen aimed at it, its card open;
- the window shows the game's stand-in picture where the brick was; a click on the screen opens its card;
- «Посмотреть глазами камеры» moves the view to the camera; «Камера — отсюда» moves the camera to the view, Ctrl+Z
  / Ctrl+Y; «шире» field of view; «Старый телевизор»; «больше» keeps 16:9 and the middle;
- a second screen left without a camera says so; «Поставить камеру» and a click on the floor gives it one; two
  screens with two cameras both say the screens share one picture; «Все экраны — с этой камеры» aims both at
  one and the warning goes;
- a click on the camera opens its card; «Выбрать её экран» goes back to the screen;
- save → reopen keeps screens and cameras; the cards at scale 1.25 and 1.5;
- draft builds with the game's compilers and with tools++: the BSP has the screens aimed at a camera that is in it,
  and each screen face shows the camera picture once across, texture coordinates 0..1.
Not checked: how the game draws the picture (no game run).
Usage: assets_screen.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import json, os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'screen'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def simple_mode(ed, where):
    check(ed.call(cmd='ui').get('simple') is True, f'{where}: the editor is in «Простой»')


def info(ed):
    return ed.call(cmd='game', op='screens')


def screens(ed):
    return info(ed)['screens']


def by_brush(ed, b):
    return next(x for x in screens(ed) if x['brush'] == b)


def shown(ed, name):
    r, v = ed.rect(name), ed.view()
    return r is not None and r[1] >= v[1] and r[3] <= v[3]


def facing(ed, yaw, at=(256, 120, 72), pitch=0):
    ed.call(cmd='camera', pos=list(at), ang=[pitch, yaw])
    ed.settle(12)
    time.sleep(0.4)


def take_screen(ed):
    if not ed.rect('thing:kind:camera_screen'):
        ed.key('Escape', frames=3)
        ed.click('seg:Вещи', frames=4)
        ed.click('seg:Каталог', frames=6)
        ed.click('cat:game', frames=8)
    for _ in range(30):
        if ed.rect('thing:kind:camera_screen'):
            break
        b = ed.rect('thing:panel')
        ed.inp({'move': [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2]}, {'wheel': -2}, frames=4)
    ed.click('thing:kind:camera_screen', frames=6)


def px(ed, p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def click_world(ed, p, frames=10):
    cx, cy = px(ed, p)
    ed.inp({'move': [cx, cy]}, {'move': [cx + 1, cy]}, frames=5)
    ed.inp({'click': 'left'}, frames=frames)


WEST, EAST, NORTH = (0, 120, 72), (512, 120, 80), (300, 512, 90)


def open_card(ed, yaw, at, cam=(256, 120, 72)):
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    facing(ed, yaw, cam)
    ed.click_at(*px(ed, at), frames=8)
    wait(lambda: ed.rect('screen:title'), 'the screen card opened by a click', 20)
    ed.settle(4)


def panel_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    v = ed.view()
    right = lambda r: r and r[0] >= v[2] - 1
    cut = [c for c in t.get('cut') or [] if right(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if right(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the panel is cut or lies over another: {cut[:3]} {over[:3]}')


def view_cam(ed):
    return ed.call(cmd='status')['camera']


def near(a, b, tol=0.6):
    return all(abs(x - y) <= tol for x, y in zip(a, b))


PICTURE = 256


def screen_uv(bsp):
    """Per face drawn with a camera screen material: (material, u range, v range, texdata size), u and v in the
    camera picture's 0..1. The game divides by the picture's own size when it loads the map (Source 2013:
    _rt_Camera, 256 × 256), not by the size the compiler wrote: tools++ writes 0 × 0 for a picture it cannot open."""
    data = open(bsp, 'rb').read()
    names = []
    table, strings = bsp_lump(data, 44), bsp_lump(data, 43)
    for k in range(len(table) // 4):
        o = struct.unpack_from('<i', table, k * 4)[0]
        names.append(strings[o:strings.index(b'\0', o)].decode('latin1').lower())
    texdata = bsp_lump(data, 2)
    texinfo = bsp_lump(data, 6)
    faces = bsp_lump(data, 7)
    verts = bsp_lump(data, 3)
    edges = bsp_lump(data, 12)
    surf = bsp_lump(data, 13)
    planes = bsp_lump(data, 1)
    out = []
    for f in range(len(faces) // 56):
        pn = struct.unpack_from('<H', faces, f * 56)[0]
        first, num, ti = struct.unpack_from('<ihh', faces, f * 56 + 4)
        if ti < 0:
            continue
        vec = struct.unpack_from('<8f', texinfo, ti * 72)
        td = struct.unpack_from('<i', texinfo, ti * 72 + 68)[0]
        _r, _g, _b, nid, w, h = struct.unpack_from('<3fiii', texdata, td * 32)
        name = names[nid]
        if 'monitor' not in name:
            continue
        # the face's own plane, facing out of the face (its side flag is about the BSP node's plane)
        n = struct.unpack_from('<3f', planes, pn * 20)
        # to the right of one standing in front of the face and looking at it
        right = (-n[1], n[0], 0.0)
        us, vs, rs, zs = [], [], [], []
        for e in range(first, first + num):
            se = struct.unpack_from('<i', surf, e * 4)[0]
            a, b = struct.unpack_from('<HH', edges, abs(se) * 4)
            p = struct.unpack_from('<3f', verts, (a if se >= 0 else b) * 12)
            us.append((p[0] * vec[0] + p[1] * vec[1] + p[2] * vec[2] + vec[3]) / PICTURE)
            vs.append((p[0] * vec[4] + p[1] * vec[5] + p[2] * vec[6] + vec[7]) / PICTURE)
            rs.append(p[0] * right[0] + p[1] * right[1])
            zs.append(p[2])
        # upright and not mirrored: u grows to the viewer's right, v grows downwards
        # and not sheared: u follows only the viewer's right, v only the height
        pairs = [(i, j) for i in range(len(us)) for j in range(len(us))]
        upright = all((us[i] - us[j]) * (rs[i] - rs[j]) >= -1e-6 and (vs[i] - vs[j]) * (zs[i] - zs[j]) <= 1e-6 for i, j in pairs) and all(
            (abs(rs[i] - rs[j]) > 0.01 or abs(us[i] - us[j]) < 1e-3) and (abs(zs[i] - zs[j]) > 0.01 or abs(vs[i] - vs[j]) < 1e-3) for i, j in pairs)
        out.append((name, (round(min(us), 4), round(max(us), 4)), (round(min(vs), 4), round(max(vs), 4)), (w, h), upright))
    return out


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        simple_mode(ed, 'scale 1.0')
        facing(ed, 180)
        cx, cy = px(ed, WEST)
        brick = mean_rgb(ed.shot('1_wall'), (cx - 20, cy - 12, cx + 20, cy + 12), step=3)
        take_screen(ed)
        check(ed.rect('thing:group:glass') is not None and ed.rect('thing:kind:camera_screen') is not None, 'the catalogue has «Экран с камеры» in «Зеркала и экраны»')
        check(ed.rect('thing:screen:limit') is not None, 'the screen\'s limit is said before it is hung')
        panel_fits(ed, 'scale 1.0, «Экран с камеры» in the catalogue')
        ed.shot('2_catalogue')
        # the floor is not a wall
        ed.call(cmd='camera', pos=[256, 256, 200], ang=[89, 0])
        ed.settle(10)
        v = ed.view()
        mx, my = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
        ed.inp({'move': [mx + 60, my + 60]}, {'move': [mx + 61, my + 60]}, frames=5)
        refuse = (ed.call(cmd='ui').get('thing') or {}).get('refuse')
        check(refuse == 'Экран вешают на стену', f'over the floor the pointer says where a screen goes: {refuse}')
        ed.inp({'click': 'left'}, frames=10)
        check(len(screens(ed)) == 0, 'a click on the floor hangs nothing')

        # the screen on the west wall, then its camera on the east one
        facing(ed, 180)
        click_world(ed, WEST)
        s = wait(lambda: screens(ed), 'a screen hung', 20)
        a = s[0]
        check(len(s) == 1 and a['own'] and a['normal'] == [1, 0, 0] and abs(a['centre'][0] - 2) < 0.01 and (a['w'], a['h']) == (64, 36), f'a click on the wall hangs one screen, flat, facing the room, 1.2 × 0.7 m: {s}')
        check(abs(a['centre'][1] - WEST[1]) < 1 and abs(a['centre'][2] - WEST[2]) < 1, f'its middle where the click was: {a["centre"]}')
        check(a['camera'] is None and wait(lambda: ed.rect('thing:screen:camera_step'), 'asks for the camera', 10), 'no camera yet: the tool says to click where the camera goes')
        ed.inp({'move': list(px(ed, (2, 60, 40)))}, frames=4)
        check(wait(lambda: shown(ed, 'thing:camera_hint'), 'hint', 10), 'by the pointer, in the view: now the camera, where it will look from')
        ed.shot('3_camera_step')
        facing(ed, 0)
        click_world(ed, EAST)
        a = wait(lambda: (lambda x: x if x['camera'] else None)(by_brush(ed, a['brush'])), 'the camera put', 20)
        c = a['camera']
        check(near(c['origin'], [500, 120, 80]) and near(c['angles'], [10, 180, 0]), f'the camera stands out of the east wall, looking into the room: {c}')
        check(a['target'] == c['name'] and c['name'], f'the screen is aimed at it by name: {a["target"]} → {c["name"]}')
        check(wait(lambda: ed.rect('screen:title'), 'card', 10) and not a['warnings'], f'the screen\'s card opens at once, nothing to warn of: {a["warnings"]}')
        check(ed.rect('brush:any_class') is None, 'the card offers no «Механизм» or «Сделать объектом игры» for a screen')
        ed.shot('4_card')
        panel_fits(ed, 'scale 1.0, the screen card')
        # the camera and the aim are one step: one Ctrl+Z takes both, the screen stays
        ed.ctrl('z', frames=10)
        un = wait(lambda: (lambda x: x if not x['camera'] else None)(by_brush(ed, a['brush'])), 'undo the camera', 20)
        check(un['target'] == '' and not [k for k in info(ed)['cameras'] if k['name'] == c['name']], f'one Ctrl+Z takes the camera and the aim back, the screen stays: {un["target"]!r}')
        ed.ctrl('y', frames=10)
        a = wait(lambda: (lambda x: x if x['camera'] else None)(by_brush(ed, a['brush'])), 'redo the camera', 20)
        check(a['target'] == c['name'] and near(a['camera']['origin'], c['origin']), 'one Ctrl+Y brings both again')
        open_card(ed, 180, WEST)
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
        body = open(vmf, encoding='utf-8').read()
        k = body.find('"rh_screen"')
        text = body[body.rfind('entity', 0, k):body.find('\nentity', k) if body.find('\nentity', k) > 0 else len(body)]
        check(text.upper().count('DEV/DEV_TVMONITORNONOISE') == 1 and text.upper().count('TOOLS/TOOLSNODRAW') == 5, 'one face shows the camera, the other five are not drawn')
        check(f'"target" "{c["name"]}"' in text, 'the saved map has the screen aimed at its camera')
        cam_ent = next((e for e in re.findall(r'entity\s*\{[^{}]*?(?:\{[^{}]*\}[^{}]*?)*\}', body) if f'"targetname" "{c["name"]}"' in e), '')
        keys = dict(re.findall(r'"(FOV|UseScreenAspectRatio|fogEnable|spawnflags|classname)" "([^"]*)"', cam_ent))
        check(keys == {'classname': 'point_camera', 'FOV': '90', 'UseScreenAspectRatio': '0', 'fogEnable': '0', 'spawnflags': '0'}, f'the camera it is aimed at: point_camera, on, 90°, a square picture, no fog: {keys}')

        ed.key('Escape', frames=3)
        ed.key('Escape', frames=3)
        facing(ed, 180)
        cx, cy = px(ed, WEST)
        pic = mean_rgb(ed.shot('5_screen'), (cx - 20, cy - 12, cx + 20, cy + 12), step=3)
        check(sum(abs(p - b) for p, b in zip(pic, brick)) > 40, f'the window shows the screen\'s picture where the brick was: {[round(x) for x in brick]} → {[round(x) for x in pic]}')

        open_card(ed, 180, WEST)
        ed.click('screen:look', frames=10)
        v = wait(lambda: (lambda c2: c2 if near(c2['pos'], c['origin'], 1) else None)(view_cam(ed)), 'the view at the camera', 10)
        check(near(v['ang'], c['angles'][:2], 0.6), f'«Посмотреть глазами камеры»: the view stands at the camera and looks its way: {v}')
        ed.shot('6_through_camera')
        facing(ed, 200, at=(400, 300, 100), pitch=5)
        ed.click('screen:here', frames=10)
        c2 = wait(lambda: (lambda x: x if x['camera'] and near(x['camera']['origin'], [400, 300, 100], 1) else None)(by_brush(ed, a['brush'])), 'camera moved', 20)['camera']
        check(near(c2['angles'], [5, -160, 0], 0.6) or near(c2['angles'], [5, 200, 0], 0.6), f'«Камера — отсюда»: the camera stands where the view was and looks the same way: {c2}')
        ed.ctrl('z', frames=10)
        check(wait(lambda: near(by_brush(ed, a['brush'])['camera']['origin'], [500, 120, 80]), 'undo', 20), 'Ctrl+Z puts the camera back')
        ed.ctrl('y', frames=10)
        check(wait(lambda: near(by_brush(ed, a['brush'])['camera']['origin'], [400, 300, 100], 1), 'redo', 20), 'Ctrl+Y moves it again')
        ed.click('screen:fov:more', frames=10)
        check(wait(lambda: by_brush(ed, a['brush'])['camera']['fov'] == 100, 'fov', 20), '«шире»: the camera sees 100°')
        ed.click('screen:look:1', frames=10)
        check(wait(lambda: by_brush(ed, a['brush'])['material'].upper() == 'DEV/DEV_TVMONITOR1A', 'look', 20), '«Старый телевизор»: the screen shows the camera with the game\'s noise')
        ed.click('screen:size:more', frames=10)
        b = wait(lambda: (lambda x: x if x['w'] == 80 else None)(by_brush(ed, a['brush'])), 'bigger', 20)
        check(b['h'] == 45 and near(b['centre'], a['centre'], 0.01), f'«больше»: 1.5 × 0.8 m, 16:9, the middle stays: {b}')

        # a second screen, left without its camera, then given one on the floor
        facing(ed, 90, at=(300, 300, 90))
        take_screen(ed)
        click_world(ed, NORTH)
        two = wait(lambda: [x for x in screens(ed) if x['brush'] != a['brush']], 'a second screen', 20)[0]
        ed.key('Escape', frames=4)
        check(wait(lambda: ed.rect('thing:screen:camera_step') is None, 'tool left', 10) and by_brush(ed, two['brush'])['camera'] is None, 'Esc: the second screen stays without a camera')
        open_card(ed, 90, (NORTH[0], 510, NORTH[2]), cam=(300, 300, 90))
        w = by_brush(ed, two['brush'])['warnings']
        check(len(w) == 1 and 'не подключена камера' in w[0] and shown(ed, 'screen:warn:0'), f'its card says no camera is connected: {w}')
        ed.shot('7_no_camera')
        ed.click('screen:ask', frames=8)
        check(wait(lambda: ed.rect('thing:screen:camera_step'), 'asks', 10), '«Поставить камеру»: the tool asks where it goes')
        facing(ed, 270, at=(300, 400, 120), pitch=60)
        click_world(ed, (300, 330, 0))
        t2 = wait(lambda: (lambda x: x if x['camera'] else None)(by_brush(ed, two['brush'])), 'second camera', 20)
        check(near(t2['camera']['origin'], [300, 330, 48], 1.5) and near(t2['camera']['angles'], [0, -90, 0], 1) , f'a click on the floor: the camera on a stand, looking the way the view does: {t2["camera"]}')
        both = [by_brush(ed, a['brush']), by_brush(ed, two['brush'])]
        check(all(len(x['warnings']) == 1 and 'одна общая картинка' in x['warnings'][0] and x['split'] == 1 for x in both), f'two screens, two cameras: both cards say the screens share one picture: {[x["warnings"] for x in both]}')
        check(wait(lambda: shown(ed, 'screen:warn:0') and ed.rect('screen:one'), 'card', 10), 'the second screen\'s card shows it at once, with the way out')
        ed.shot('8_two_cameras')
        ed.click('screen:one', frames=10)
        wait(lambda: by_brush(ed, a['brush'])['target'] == by_brush(ed, two['brush'])['target'], 'one camera', 20)
        both = [by_brush(ed, a['brush']), by_brush(ed, two['brush'])]
        check(all(not x['warnings'] for x in both), f'«Все экраны — с этой камеры»: both show one camera, nothing to warn of: {[x["target"] for x in both]}')
        ed.ctrl('z', frames=10)
        check(wait(lambda: by_brush(ed, a['brush'])['target'] != by_brush(ed, two['brush'])['target'], 'undo', 20), 'Ctrl+Z aims them apart again')
        ed.ctrl('y', frames=10)
        wait(lambda: by_brush(ed, a['brush'])['target'] == by_brush(ed, two['brush'])['target'], 'redo', 20)

        # the camera's own card
        cam = by_brush(ed, two['brush'])['camera']
        ed.key('Escape', frames=3)
        ed.key('Escape', frames=3)
        facing(ed, 270, at=(300, 460, 80))
        ed.click_at(*px(ed, cam['origin']), frames=8)
        check(wait(lambda: ed.rect('camera:title'), 'camera card', 10) is not None, 'a click on the camera opens its card')
        ed.shot('9_camera_card')
        panel_fits(ed, 'scale 1.0, the camera card')
        ed.click('camera:screen', frames=8)
        check(wait(lambda: ed.rect('screen:title'), 'screen card', 10) is not None, '«Выбрать её экран» opens the screen\'s card')
        ed.key('Escape', frames=3)
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
        kept = sorted((x['w'], x['h'], x['target']) for x in screens(ed))
    finally:
        ed.stop()

    body = open(vmf, encoding='utf-8').read()
    check(body.count('"func_monitor"') == 2 and body.count('"point_camera"') == 2, 'the saved map has the two screens and their two cameras')
    ed = Ed(tag + 'r', args=[vmf])
    try:
        ed.wait_loaded()
        again = sorted((x['w'], x['h'], x['target']) for x in screens(ed))
        check(again == kept and all(x['camera'] for x in screens(ed)), f'after a restart the screens, sizes and cameras are kept: {again}')
    finally:
        ed.stop()

    for scale in (1.25, 1.5):
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            simple_mode(ed, f'scale {scale}')
            take_screen(ed)
            check(ed.rect('thing:screen:limit') is not None, f'scale {scale}: «Экран с камеры» and its limit in the catalogue')
            panel_fits(ed, f'scale {scale}, «Экран с камеры» in the catalogue')
            open_card(ed, 180, (2, 120, 72))
            panel_fits(ed, f'scale {scale}, the screen card')
            w0 = [x for x in screens(ed) if x['normal'] == [1, 0, 0]][0]['w']
            ed.click('screen:size:less', frames=8)
            check(wait(lambda: [x for x in screens(ed) if x['normal'] == [1, 0, 0]][0]['w'] == w0 - 16, 'smaller', 20), f'scale {scale}: «меньше» takes a click')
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
            ents = bsp_lump(data, 0).decode('latin1') if data else ''
            targets = re.findall(r'"classname" "func_monitor"[^}]*?"target" "([^"]+)"|"target" "([^"]+)"[^}]*?"classname" "func_monitor"', ents)
            targets = [x or y for x, y in targets]
            cams = re.findall(r'"targetname" "([^"]+)"[^}]*?"classname" "point_camera"|"classname" "point_camera"[^}]*?"targetname" "([^"]+)"', ents)
            cams = [x or y for x, y in cams]
            check(len(targets) == 2 and all(t in cams for t in targets), f'{label}: the BSP has both screens aimed at a camera in it: {targets} {cams}')
            uv = screen_uv(bsp) if data else []
            # 16:9 face, square picture: its whole width and the middle 9/16 of its height
            band = ((1 - 9 / 16) / 2, (1 + 9 / 16) / 2)
            check(len(uv) == 2 and all(abs(u[0]) < 0.01 and abs(u[1] - 1) < 0.01 and abs(v[0] - band[0]) < 0.01 and abs(v[1] - band[1]) < 0.01 for _, u, v, _, _ in uv), f'{label}: each screen face shows the camera picture across its width, the middle band of its height, not stretched: {uv}')
            check(all(up for *_, up in uv), f'{label}: the picture stands upright and is not mirrored for one looking at the screen')
            check(all(s in ((PICTURE, PICTURE), (0, 0)) for _, _, _, s, _ in uv), f'{label}: the size written for the picture is its own or none: {[s for _, _, _, s, _ in uv]}')
        finally:
            ed.stop()
    finish()
