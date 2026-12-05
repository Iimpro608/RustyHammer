"""«Сделать свою копию» of a game texture, through real input:
- the +x wall in the game's brick picked, the material browser's «Сделать свою копию…»: a card with the game's
  picture; the hue slider clicked a third of the way round: the sample on the card turns from red to green;
- «Создать»: a texture of «Мои текстуры» whose VMT keeps every line of the game's material but its picture, the
  wall wears it, and the wall in the view is green;
- «Изменить свою текстуру…» opens the copy's card with its colour; «Как было» → «Сохранить»: the wall is brick-red
  again under the same name;
- save → reopen: the card remembers it is a copy and its colour;
- the copy card at interface scale 1.25: the sliders take clicks, nothing cut;
- draft builds with the game's compilers and with tools++ pack the copy byte for byte and the wall uses it.
Not checked: how the game itself shows it (no game run).
Usage: assets_copy.py   (WF_EXE: the editor; RH_ASSETS_SB: the sandbox)"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'copy'
TOOLSPP = 'C:/Users/user/Desktop/RustyHammer/toolsplusplus/tools++_windows'
STOCK = 'brick/brickwall001a'
install_copy()
for d in (W + '/packs', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
vmf = make_map()
HEAD = dict(pos=[300, 256, 128], ang=[0, 0])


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


def card_click(ed, name, frames=4, at=None):
    """A part of the card wheeled into sight, clicked in its middle or at a share `at` of its width."""
    for _ in range(40):
        r, body = ed.wait_rect(name), ed.rect('card:body')
        if body is None or (r[1] >= body[1] - 1 and r[3] <= body[3] + 1):
            break
        ed.inp({'move': [(body[0] + body[2]) / 2, (body[1] + body[3]) / 2]}, {'wheel': 1 if r[1] < body[1] else -1}, frames=4)
    r = ed.rect(name)
    if at is None:
        ed.click(name, frames=frames)
    else:
        x, y = r[0] + (r[2] - r[0]) * at, (r[1] + r[3]) / 2
        ed.inp({'move': [x, y]}, frames=2)
        ed.inp({'click_at': [x, y]}, frames=frames)


def card_fits(ed, where):
    t = ed.call(cmd='ui').get('texts') or {}
    box = ed.rect('card:window')
    inside = lambda r: box and r and r[0] >= box[0] - 1 and r[2] <= box[2] + 1
    cut = [c for c in t.get('cut') or [] if inside(c.get('box'))]
    over = [o for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(not cut and not over, f'{where}: no text of the card is cut or lies over another: {cut[:3]} {over[:3]}')


def sample_box(ed):
    """The picture at the top left of the card."""
    w = ed.rect('card:window')
    return (w[0] + 20, w[1] + 50, w[0] + 120, w[1] + 150)


def wall_colour(ed, name):
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    ed.call(cmd='camera', **HEAD)
    ed.settle(16)
    time.sleep(3)
    ed.shot(name)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    return mean_rgb(f'{SHOTS}/{tag}_{name}.png', (cx - 150, cy - 60, cx + 150, cy + 100))


def open_card(ed, mark):
    ed.key('g', frames=6)
    pick_face(ed, [120, 256, 128], [0, 0])
    ed.click('face:browse', frames=8)
    ed.click(mark, frames=8)
    ed.wait_rect('card:create')
    return ed.assets(op='state')['cards'][0]


def vmt_tree(text):
    """A material as nested lists of (key, value or list), keys and values lower case; bare words and quoted
    strings alike, comments dropped."""
    import re
    stack, cur, key = [], [], None
    for t in re.finditer(r'"(?P<q>[^"]*)"|(?P<op>\{)|(?P<cl>\})|//[^\n]*|(?P<bare>[^\s{}"]+)', text):
        if t.group('op'):
            node = []
            cur.append((key, node))
            stack.append(cur)
            cur, key = node, None
        elif t.group('cl'):
            cur, key = stack.pop(), None
        elif t.group('q') is not None or t.group('bare'):
            w = (t.group('q') if t.group('q') is not None else t.group('bare')).lower().replace('\\', '/')
            if key is None:
                key = w
            else:
                cur.append((key, w))
                key = None
    return cur


def same_but_picture(mine, theirs, base):
    """Their material with every $basetexture made `base` is the copy, line for line and block for block."""
    def swap(t):
        return sorted((k, base if k == '$basetexture' else (swap(v) if isinstance(v, list) else v)) for k, v in t)
    return swap(theirs) == sorted((k, swap(v) if isinstance(v, list) else v) for k, v in mine)


if __name__ == '__main__':
    ed = Ed(tag, args=[vmf])
    try:
        ed.wait_loaded()
        check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
        card = open_card(ed, 'mat:copy_stock')
        check(card.get('copy_of') == STOCK and card['tone'] == {'hue': 0.0, 'saturation': 1.0, 'light': 1.0}, f'a copy card of the game brick: {card.get("copy_of")} {card.get("tone")}')
        ed.settle(10)
        ed.shot('1_card')
        before = mean_rgb(f'{SHOTS}/{tag}_1_card.png', sample_box(ed))
        # -180 … 180: five sixths of the way is +120, red turned to green
        card_click(ed, 'card:tone:hue', at=5 / 6)
        hue = ed.assets(op='state')['cards'][0]['tone']['hue']
        # the slider's number box shares its row: the click lands a little past the share of the whole row
        check(90 < hue < 170, f'the hue slider takes the click: {hue:.0f}')
        ed.settle(10)
        ed.shot('2_card_green')
        after = mean_rgb(f'{SHOTS}/{tag}_2_card_green.png', sample_box(ed))
        check(before[0] > before[1] and after[1] > after[0], f'the sample on the card turns from red to green: {[round(c) for c in before]} → {[round(c) for c in after]}')
        ed.click('card:create', frames=6)
        m = wait(lambda: face_mat(ed).startswith('mytex_') and face_mat(ed), 'the copy on the wall')
        p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
        base = f'{p["dir"]}/materials/{m}'
        vmt = open(base + '.vmt', encoding='utf-8').read()
        game = hl2_file(f'materials/{STOCK}.vmt').decode('latin1')
        theirs = vmt_tree(game)
        check(theirs and same_but_picture(vmt_tree(vmt), theirs, m), f'the copy is the game material line for line but its picture:\n{game}\n---\n{vmt}')
        green = wall_colour(ed, '3_wall_green')
        check(green[1] > green[0] * 1.1, f'the wall is green in the view: {[round(c) for c in green]}')

        card = open_card(ed, 'mat:edit_own')
        check(card.get('copy_of') == STOCK and abs(card['tone']['hue'] - hue) < 0.01 and card.get('editing') == m, f'the copy opens again with its colour: {card.get("tone")}')
        old = open(base + '.vtf', 'rb').read()
        card_click(ed, 'card:tone:reset')
        ed.click('card:create', frames=6)
        wait(lambda: open(base + '.vtf', 'rb').read() != old, 'the picture made again')
        time.sleep(1)
        red = wall_colour(ed, '4_wall_red')
        check(red[0] > red[1] * 1.1 and face_mat(ed) in ('', m), f'«Как было»: the wall is brick-red again under the same name: {[round(c) for c in red]}')
        # green again for the restart and the builds
        old = open(base + '.vtf', 'rb').read()
        card = open_card(ed, 'mat:edit_own')
        card_click(ed, 'card:tone:hue', at=5 / 6)
        ed.click('card:create', frames=6)
        wait(lambda: open(base + '.vtf', 'rb').read() != old, 'green again')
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
        card = open_card(ed, 'mat:edit_own')
        check(card.get('copy_of') == STOCK and abs(card['tone']['hue'] - hue) < 1, f'after a restart the card remembers the copy and its colour: {card.get("tone")}')
        ed.click('card:cancel', frames=4)
    finally:
        ed.stop()

    for scale in SCALES:
        ed = Ed(f'{tag}{int(scale * 100)}', args=[vmf], scale=scale)
        try:
            ed.wait_loaded()
            check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
            ed.call(cmd='assets', op='copy_stock', material=STOCK)
            ed.wait_rect('card:create')
            card_click(ed, 'card:tone:light', at=0.9)
            check(ed.assets(op='state')['cards'][0]['tone']['light'] > 1.3, f'scale {scale}: «светлее» takes a click')
            card_fits(ed, f'scale {scale}')
            ed.settle(6)
            ed.shot(f'card_{int(scale * 100)}')
            ed.click('card:cancel', frames=4)
        finally:
            ed.stop()

    check(os.path.isdir(TOOLSPP), f'tools++ is there: {TOOLSPP}')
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
            names = bsp_texdata_names(bsp) if os.path.isfile(bsp) else set()
            check(m in names or any(n.startswith('maps/') and m in n for n in names), f'{label}: the wall uses the copy in the BSP')
        finally:
            ed.stop()
    finish()
