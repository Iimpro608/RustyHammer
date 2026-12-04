"""«Свой вид воды» on the water card, through real input, in «Простой» (the layout a fresh install starts in):
- a click on the water selects it and opens its card;
- the card of a water of the game opens «Свой вид воды»: a ready colour, how far one sees in, «течёт» «на север»
  with its note in plain words, ripples from an own picture (the system dialog is asked for; its answer is given
  through the control port, as a person picking a file would);
- «Применить» makes an own water in «Мои текстуры» (surface, underside, ripple map, the picture kept) and makes it
  the map's water as one step of undo; the window shows the new colour; Ctrl+Z / Ctrl+Y;
- «Применить» again on an own water rewrites it in place; save → reopen: the card opens with the same look;
- water standing above its bank says on its card, in plain words, that water in the game is always level;
- the card at scale 1.25 and 1.5;
- draft builds with the game's compilers and with tools++ pack the own water byte for byte and the BSP names it.
Not checked: how the game draws the water (no game run).
Usage: assets_water.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'water'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
GAME_WATER = 'nature/water_canals_water_murky'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
_t = open(vmf, encoding='utf-8').read()
# a pool over the whole floor, and outside the room a slab of water standing in the air (nothing under it)
_water = box(0, 0, 0, 512, 512, 48, GAME_WATER, 40) + box(640, 64, 120, 736, 160, 150, GAME_WATER, 41)
_t = _t.replace('}\nentity', _water + '}\nentity', 1)
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(_t)
ripples = png(f'{FILES}/Рябь.png', 128, 128, lambda x, y: (128 + int(100 * ((x // 16 + y // 16) % 2 * 2 - 1)),) * 3)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def look(ed):
    return ed.call(cmd='water', op='info').get('look') or {}


def from_above(ed, name, at=(120, 120), z=180):
    ed.call(cmd='camera', pos=[at[0], at[1], z], ang=[89, 0])
    ed.settle(12)
    time.sleep(0.5)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    return mean_rgb(ed.shot(name), (cx - 40, cy - 40, cx + 40, cy + 40), step=4), (cx, cy)


def simple_mode(ed, where):
    """Checks run in «Простой», the layout a fresh install starts in."""
    p = f'{W}/lad/RustyHammer/settings.json'
    s = json.load(open(p, encoding='utf-8')) if os.path.isfile(p) else {}
    check(s.get('simple', True) is True, f'{where}: the editor is in «Простой»')


def pick_water(ed, at=(120, 120), z=180):
    """Selects the water by a click in the middle of the view, from above, away from the light and the spawn: a
    marker in front takes the click (a camera right over the light sees its box across half the view)."""
    ed.key('Escape', frames=4)
    _, (cx, cy) = from_above(ed, 'pick', at, z)
    ed.click_at(cx, cy, frames=8)
    wait(lambda: (ed.call(cmd='water', op='info').get('water') or None), 'water selected by a click', 20)
    ed.settle(6)


def panel_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    v = ed.view()
    right = lambda r: r and r[0] >= v[2] - 1
    cut = [c for c in t.get('cut') or [] if right(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if right(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the water card is cut or lies over another: {cut[:3]} {over[:3]}')


def scrolled_click(ed, name):
    v = ed.view()
    over = [v[2] + 150, (v[1] + v[3]) / 2]
    for _ in range(40):
        r = ed.rect(name)
        if r and r[1] > 60 and r[3] < v[3] - 10:
            break
        ed.inp({'move': over}, {'wheel': -1 if (r is None or r[3] >= v[3] - 10) else 1}, frames=4)
    ed.click(name, frames=6)


def open_own(ed):
    if not ed.rect('water:own:apply'):
        scrolled_click(ed, 'water:own')
        ed.settle(4)


def slider_at(ed, name, frac):
    r = ed.rect(name)
    ed.click_at(r[0] + (r[2] - r[0]) * frac, (r[1] + r[3]) / 2, frames=6)


def vmt(path):
    t = open(path, encoding='utf-8', errors='replace').read()
    return t, {k.lower(): v for k, v in re.findall(r'^\s*"([^"]+)"\s+"([^"]*)"', t, re.M)}


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf], extra_env={'WF_PICK_DRY': '1'})
    try:
        ed.wait_loaded()
        simple_mode(ed, 'scale 1.0')
        pick_water(ed)
        lk = look(ed)
        check(lk.get('material') == GAME_WATER and lk.get('own') is False, f'the map starts with the game water: {lk}')
        before, _ = from_above(ed, '1_before')
        open_own(ed)
        ed.shot('2_own_open')
        panel_fits(ed, 'scale 1.0, «Свой вид воды»')
        scrolled_click(ed, 'water:own:colour:1')
        slider_at(ed, 'water:own:see', 0.45)
        scrolled_click(ed, 'water:own:flow')
        check(ed.rect('water:own:flow_note') is not None, '«течёт»: the card says in plain words that only the ripples run')
        scrolled_click(ed, 'water:own:to:n')
        scrolled_click(ed, 'water:own:ripples:own')
        asked = ed.call(cmd='water', op='info')['asked_picture']
        scrolled_click(ed, 'water:own:pick')
        check(wait(lambda: ed.call(cmd='water', op='info')['asked_picture'] > asked, 'dialog', 10), '«Выбрать картинку…» asks the system for a picture')
        ed.call(cmd='water', op='picture', picture=ripples)
        ed.settle(6)
        ed.shot('3_own_set')
        scrolled_click(ed, 'water:own:apply')
        lk = wait(lambda: (lambda l: l if l.get('own') else None)(look(ed)), 'own water made')
        name = lk['material']
        check(name.endswith('/water_svoya') and lk['colour'] == [40, 92, 160] and lk['toward'] == 90 and lk['ripples'], f'«Применить» makes the map\'s water an own water: {lk}')
        check(lk['see'] > 250, f'«Видно вглубь» moved to the right: {lk["see"]}')
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/{name}'
        files = {s: os.path.isfile(base + s) for s in ('.vmt', '_beneath.vmt', '_normal.vtf')}
        check(all(files.values()), f'surface, underside and ripple map in «Мои текстуры»: {files}')
        check(os.path.isfile(f'{p["dir"]}/sources/{name}_normal.png'), 'the ripple picture is kept beside them')
        t, kv = vmt(base + '.vmt')
        check(kv.get('$fogcolor') == '{10 23 40}' and kv.get('$bottommaterial') == f'{name}_beneath' and kv.get('$normalmap') == f'{name}_normal', f'the surface: colour, underside, ripples: {kv}')
        check('"texturescrollangle" "90.0"' in t and 'animatedtexture' not in t.lower(), 'ripples run north, one picture without frames')
        _, kb = vmt(base + '_beneath.vmt')
        check(kb.get('$fogcolor') == '{10 23 40}' and kb.get('$abovewater') == '0', f'the underside has the same colour: {kb}')
        ed.key('Escape', frames=4)
        after, _ = from_above(ed, '4_after')
        check(before[0] > before[2] and after[2] > after[0] + 20, f'the window shows the new colour: murky {[round(c) for c in before]} → blue {[round(c) for c in after]}')
        ed.ctrl('z', frames=10)
        check(wait(lambda: look(ed).get('material') == GAME_WATER, 'undo', 20), 'Ctrl+Z gives the game water back')
        ed.ctrl('y', frames=10)
        check(wait(lambda: look(ed).get('material') == name, 'redo', 20), 'Ctrl+Y the own water again')

        # an own water changes in place
        pick_water(ed)
        open_own(ed)
        check(ed.rect('water:own:apply') is not None, 'the card of an own water opens «Свой вид воды» again')
        scrolled_click(ed, 'water:own:colour:0')
        scrolled_click(ed, 'water:own:apply')
        lk = wait(lambda: (lambda l: l if l.get('colour') == [60, 112, 92] else None)(look(ed)), 'own water changed', 20)
        check(lk['material'] == name and lk['toward'] == 90 and lk['ripples'], f'«Применить» on an own water keeps its name and the rest of its look: {lk}')
        ed.shot('5_changed')

        # water standing in the air says why it looks wrong where it is chosen
        pick_water(ed, at=(688, 112), z=300)
        warn = ' '.join((ed.call(cmd='water', op='info').get('water') or {}).get('warnings') or [])
        check('всегда ровная' in warn and 'не стекает' in warn, f'water above its bank: the card says water is always level: {warn[:160]}')
        ed.shot('6_slab_warning')
        ed.key('Escape', frames=4)
        ed.ctrl('s', frames=10)
        wait(lambda: ed.unsaved() is False, 'saved')
    finally:
        ed.stop()

    ed = Ed(tag + 'r', args=[vmf])
    try:
        ed.wait_loaded()
        lk = look(ed)
        check(lk.get('material') == name and lk.get('own') and lk.get('colour') == [60, 112, 92] and lk.get('toward') == 90, f'after a restart the map keeps its own water and its look: {lk}')
    finally:
        ed.stop()

    for scale in (1.25, 1.5):
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale, extra_env={'WF_PICK_DRY': '1'})
        try:
            ed.wait_loaded()
            simple_mode(ed, f'scale {scale}')
            pick_water(ed)
            open_own(ed)
            scrolled_click(ed, 'water:own:still')
            scrolled_click(ed, 'water:own:flow')
            scrolled_click(ed, 'water:own:to:e')
            check(ed.rect('water:own:flow_note') is not None, f'scale {scale}: «течёт» and its note take a click')
            ed.settle(4)
            panel_fits(ed, f'scale {scale}, «Свой вид воды»')
            ed.shot(f'own_{int(scale * 100)}')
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
            pak = bsp_pak_names(bsp) if os.path.isfile(bsp) else {}
            for s in ('.vmt', '_beneath.vmt', '_normal.vtf'):
                check(pak.get(f'materials/{name}{s}') == open(base + s, 'rb').read(), f'{label}: {name}{s} packed byte for byte')
            check(not any(k.startswith('sources/') or '/sources/' in k for k in pak), f'{label}: the kept picture is not packed')
            # the faces' own material names, not the packed files
            names = bsp_lump(open(bsp, 'rb').read(), 43).lower().split(b'\0') if os.path.isfile(bsp) else []
            # vbsp may name a patched copy (maps/<map>/<name>_x_y_z for the reflection point): it holds the name
            check(any(name.lower().encode() in n for n in names), f'{label}: faces of the BSP are drawn with the own water')
        finally:
            ed.stop()
    finish()
