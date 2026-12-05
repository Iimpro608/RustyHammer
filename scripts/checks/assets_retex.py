"""«Изменить свою текстуру»: the card of a texture made earlier opens again with what was chosen, through real input:
- a plain own texture laid on a wall; the face picked, the browser's «Изменить свою текстуру…» opens its card with
  the old title and choices, «Объёмная поверхность» and «Светится в темноте» switched on, «Сохранить»;
- the same material name: the wall keeps it, its VMT now names the relief map and $selfillum, the relief map is
  there, the view draws the new look without a reopen (frames for the eye);
- the card again: relief off — the relief map file is gone and the VMT no longer names it;
- after a restart the card still remembers the choices; the picture it started from is kept beside the pack;
- a draft build packs the current files byte for byte.
Usage: assets_retex.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'retex'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
stone_png = png(f'{FILES}/Плитка.png', 128, 128, brick)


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
    # right of the middle: in «Полный» at 1.25 the open tool column reaches past the view's middle
    c = [v[0] + (v[2] - v[0]) * 0.75, (v[1] + v[3]) / 2]
    ed.inp({'move': c}, frames=3)
    ed.inp({'click_at': c}, frames=4)
    return ed.call(cmd='face', op='info')


def card_click(ed, name, frames=4):
    """A choice of the card, wheeled into sight first: at a larger interface the choices scroll."""
    for _ in range(40):
        r, body = ed.wait_rect(name), ed.rect('card:body')
        if body is None or (r[1] >= body[1] - 1 and r[3] <= body[3] + 1):
            break
        ed.inp({'move': [(body[0] + body[2]) / 2, (body[1] + body[3]) / 2]}, {'wheel': 1 if r[1] < body[1] else -1}, frames=4)
    ed.click(name, frames=frames)


def mine(ed):
    return next((p for p in ed.assets(op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)


def open_edit(ed):
    # a pointer left over the tool column opens its group's menu over the view
    v = ed.view()
    ed.inp({'move': [v[2] - 30, (v[1] + v[3]) / 2]}, frames=4)
    ed.key('g', frames=6)
    fi = pick_face(ed, [120, 256, 128], [0, 0])
    if fi.get('selected') != 1:
        ed.shot('pick_missed')
    check(fi.get('selected') == 1, f'the wall face is picked: {fi.get("material")}')
    ed.click('face:browse', frames=8)
    ed.click('mat:edit_own', frames=8)
    ed.wait_rect('card:create')
    return ed.assets(op='state')['cards'][0]


ed = Ed(tag, args=[vmf])
try:
    ed.wait_loaded()
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    ed.drop(stone_png)
    ed.wait_rect('card:create')
    ed.click('card:create', frames=6)
    m = wait(lambda: face_mat(ed).endswith('/plitka') and face_mat(ed), 'the tile on the wall')
    p = mine(ed)
    base = f'{p["dir"]}/materials/{m}'
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    ed.call(cmd='camera', pos=[300, 330, 120], ang=[0, 20])
    ed.settle(16)
    ed.shot('1_plain')

    card = open_edit(ed)
    check(card.get('editing') == m and card['title'] == 'Плитка' and not card['relief'] and not card['glow'], f'the card of the made texture: {card}')
    check(ed.rect('card:use:sticker') is None, 'what it is for stays as it was made')
    ed.settle(6)
    ed.shot('2_card_again')
    card_click(ed, 'card:relief')
    card_click(ed, 'card:glow')
    ed.click('card:create', frames=6)
    wait(lambda: os.path.isfile(base + '_normal.vtf'), 'the relief map written')
    wait(lambda: '$selfillum' in open(base + '.vmt', encoding='utf-8').read(), 'the VMT rewritten')
    vmt = open(base + '.vmt', encoding='utf-8').read()
    check(f'"$bumpmap" "{m}_normal"' in vmt and '"$selfillum" "1"' in vmt, f'the same material, new look: {vmt}')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    check(face_mat(ed) in ('', m), 'the wall keeps its material name')
    ed.call(cmd='camera', pos=[300, 330, 120], ang=[0, 20])
    ed.settle(16)
    ed.shot('3_relief_in_view')

    card = open_edit(ed)
    check(card['relief'] and card['glow'], f'the card shows what was saved: {card}')
    card_click(ed, 'card:relief')
    ed.click('card:create', frames=6)
    wait(lambda: not os.path.isfile(base + '_normal.vtf'), 'the relief map removed')
    vmt = open(base + '.vmt', encoding='utf-8').read()
    check('$bumpmap' not in vmt and '"$selfillum" "1"' in vmt, f'relief off, glow kept: {vmt}')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
finally:
    ed.stop()

ed = Ed(tag + 'r', args=[vmf])
try:
    ed.wait_loaded()
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
    card = open_edit(ed)
    check(card['glow'] and not card['relief'] and card.get('editing') == m, f'after a restart the card remembers: {card}')
    src = card['image'].replace('\\', '/')
    kept = src.lower().startswith((p['dir'].replace('\\', '/') + '/sources/').lower()) and os.path.isfile(src)
    check(kept and open(src, 'rb').read() == open(stone_png, 'rb').read(), f'the picture it started from is kept with the pack as it was: {src}')
    ed.click('card:cancel', frames=4)
    ed.key('Escape', frames=4)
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
    bsp = ((job.get('finished') or {}).get('out')) or W + '/out/rhtest/rhtest.bsp'
    pak = bsp_pak_names(bsp) if os.path.isfile(bsp) else {}
    for e in ('vmt', 'vtf'):
        check(pak.get(f'materials/{m}.{e}') == open(f'{base}.{e}', 'rb').read(), f'packed {m}.{e} is the current file')
    check(f'materials/{m}_normal.vtf' not in pak, 'the removed relief map is not packed')
finally:
    ed.stop()

# the card opened again at the larger interface scales: everything in it reachable, no text cut
for scale in SCALES:
    ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        card = open_edit(ed)
        check(card.get('editing') == m, f'scale {scale}: the card of the made texture')
        t = ed.call(cmd='ui').get('texts') or {}
        box = ed.rect('card:window')
        inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
        cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
        over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
        check(not cut and not over, f'scale {scale}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')
        card_click(ed, 'card:relief')
        check(ed.assets(op='state')['cards'][0]['relief'], f'scale {scale}: the relief choice takes a click')
        ed.settle(6)
        ed.shot(f'card_{int(scale * 100)}')
        ed.click('card:cancel', frames=4)
    finally:
        ed.stop()
finish()
