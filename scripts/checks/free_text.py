"""«Блок» → «Надпись», through real input at interface scale 1.0. Every step waits on the editor's state.

On a wall and on a slab lying on the ground, «ВХОД 24» and «Склад №3» are put down in each way:
- «Выпуклый»: the letters stand out of the face by the depth, every piece a closed convex block;
- «Вырезанный»: the letters are cut into the block, which keeps a back wall in its own place; the pieces and the
  wall together are the block less the letters' volume; at the block's full thickness the wall goes (a stencil);
  Delete takes the text away and the block is whole again, with its own face material;
- «Отдельно»: the letters stand on the slab, facing the camera.
A click picks the whole text; its card edits the words, the height and the depth (one undo step each, Ctrl+Z
back), turns it and paints it. Moving the wall with what is on it takes its texts along, and they stay texts.
Hostile characters are kept exactly through save and reopen; a character the font lacks is a box and is named.
The count of blocks is shown before the click and is what is made; typing 30 characters keeps frames short.
Saved and opened again every piece reads back byte for byte and is still a text; a draft build is clean with
every block a brush in the BSP.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_text.py
"""
import glob
import re

from free_pipe_lib import *  # noqa: F401,F403
from free_pipe_lib import type_into as lib_type_into

UPM = 52.4934


def seen(e, mark):
    """Scrolls the panel under `mark` with the wheel until it is inside the window, as a reader would."""
    for _ in range(14):
        r = e.wait_rect(mark)
        if 90 < r[1] and r[3] < 860:
            return
        x = 1400 if r[0] > 1000 else 180
        e.inp({'move': [x, 600]}, {'wait': 2}, {'wheel': -2 if r[3] >= 860 else 2}, {'wait': 4}, frames=4)
    print(e.shot('out_of_sight'))
    raise RuntimeError(f'{mark} stays out of sight: {e.rect(mark)}')


def tap(e, mark, frames=4):
    seen(e, mark)
    e.click(mark, frames=frames)


def type_into(e, mark, value):
    seen(e, mark)
    lib_type_into(e, mark, value)


def tui(e):
    return e.call(cmd='ui').get('text') or {}


def tcard(e):
    return card(e).get('text') or {}


def box_of(texts):
    lo = [min(G.bounds(t)[0][k] for t in texts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in texts) for k in range(3)]
    return lo, hi


def vol(texts):
    return sum(G.volume(t) for t in texts)


def mats(texts):
    return set(re.findall(r'"material" "([^"]+)"', ''.join(texts)))


WALL = ([-512, 0, 0], [512, 32, 256])
SLAB = ([-640, -1100, 0], [640, -500, 32])
CAM_WALL = dict(pos=[0, -1000, 150], ang=[0, 90])
CAM_SLAB = dict(pos=[0, -1700, 700], ang=[38, 90])


def hover(e, at):
    q = px(e, at)[0]
    send(e, {'move': [q[0] + 7, q[1] + 5]}, {'wait': 2})
    send(e, {'move': q}, {'wait': 4})
    until(lambda: tui(e).get('shown') is not None)
    return tui(e)


def setup(e, mode, s, h_m, d_m):
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    if block(e).get('shape') != 'text':
        tap(e, 'block:shape:text', frames=2)
        until(lambda: block(e).get('shape') == 'text')
    tap(e, f'block:text_mode:{mode}', frames=2)
    until(lambda: tui(e).get('mode') == mode)
    type_into(e, 'block:text', s)
    until(lambda: tui(e).get('s') == s)
    type_into(e, 'block:text_h', h_m)
    until(lambda: abs(tui(e).get('h', 0) - h_m * UPM) < 1)
    type_into(e, 'block:text_d', d_m)
    until(lambda: abs(tui(e).get('d', 0) - d_m * UPM) < 1)


def place(e, name, mode, s, at, cam, h_m, d_m):
    """The text set up in the panel, hovered over `at` and clicked there; returns its pieces."""
    setup(e, mode, s, h_m, d_m)
    e.call(cmd='camera', **cam)
    until(lambda: True, 0.3)
    u = hover(e, at)
    check(u.get('why') is None and u.get('pieces'), f'{name}: the ghost shows where the letters go and how many blocks: {u.get("pieces")} {u.get("why")}')
    check(e.rect('block:text_pieces') is not None, f'{name}: «Из N блоков» is in the panel')
    print(e.shot(f'{name}_ghost'))
    n0 = undo_n(e)
    send(e, {'click': 'left'})
    until(lambda: undo_n(e) == n0 + 1 and tcard(e).get('s') is not None)
    parts = sorted(picked(e))
    check(undo_n(e) == n0 + 1, f'{name}: made in one undo step')
    t = tcard(e)
    check(t.get('s') == s and t.get('mode') == mode, f'{name}: the card is the text: {card(e).get("title")} {t.get("s")!r} {t.get("mode")}')
    # a cut text's back wall keeps the block's own id and is not one of the text's pieces
    wall_kept = mode == 'cut' and t.get('host') and t['d'] < t['host']['t']
    check(len(parts) + bool(wall_kept) == t.get('pieces') == u.get('pieces'), f'{name}: as many blocks as the panel said: {len(parts)} (+ back wall {bool(wall_kept)}) {t.get("pieces")} {u.get("pieces")}')
    proper(name, [text(e, i) for i in parts])
    print(e.shot(f'{name}_made'))
    return parts, t


def move_x(e, d):
    """The move arrow dragged by `d` along X."""
    e.click('tool:Двигать', frames=6)
    until(lambda: (e.call(cmd='ui').get('handles') or {}).get('pivot') is not None)
    h = e.call(cmd='ui').get('handles') or {}
    tip = (h.get('tips') or [None])[0]
    piv = h['pivot']
    a, b = px(e, piv)[0], px(e, (piv[0] + d, piv[1], piv[2]))[0]
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
    send(e, {'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(start[0] + end[0]) / 2, (start[1] + end[1]) / 2], 'frames': 8}},
         {'drag': {'to': end, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, {'wait': 3})


exe = F.setup()
e = F.Ed(exe, 'free_text')
counts = {}
try:
    e.new_map('text', size='small')
    # the light offer in the corner would catch clicks meant for the shapes behind it
    until(lambda: e.rect('daylight:offer_no') is not None, 3)
    if e.rect('daylight:offer_no'):
        e.click('daylight:offer_no', frames=4)
    # the new map's player start stands at the middle, where the wall goes
    for s in e.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
        e.call(cmd='move', ids=[s['id']], to=[0, -300, 8])
    wall = e.call(cmd='brush', op='box', lo=WALL[0], hi=WALL[1])['created']
    slab = e.call(cmd='brush', op='box', lo=SLAB[0], hi=SLAB[1])['created']
    keys(e, 'Escape')
    wall_text0 = text(e, wall)
    wall_mat = sorted(mats([wall_text0]))
    V_wall = G.volume(wall_text0)

    # ---- raised on the wall
    A, ta = place(e, 'raised_wall', 'raised', 'ВХОД 24', (-250, 0, 128), CAM_WALL, 1.0, 0.1)
    counts['ВХОД 24 выпуклый'] = len(A)
    lo, hi = box_of([text(e, i) for i in A])
    d = ta['d']
    check(abs(lo[1] + d) < 0.6 and abs(hi[1]) < 0.6 and abs((lo[0] + hi[0]) / 2 + 250) < 40 and lo[2] > 64 and hi[2] < 200, f'raised: the letters stand {d} out of the wall round the point: {lo} {hi}')
    check(abs(vol([text(e, i) for i in A]) - ta['letters_area'] * d) < 1e-3 * ta['letters_area'] * d, f'raised: the blocks are the letters times their depth: {vol([text(e, i) for i in A]):.0f} {ta["letters_area"] * d:.0f}')
    # the card: words, height, depth, each one step; Ctrl+Z back
    keys(e, 'Escape')
    pick(e, (-250, -1, 128))
    until(lambda: tcard(e).get('s') == 'ВХОД 24')
    txt0 = tcard(e)['txt']
    n0 = undo_n(e)
    type_into(e, 'brush:text', 'ВЫХОД 25')
    until(lambda: undo_n(e) == n0 + 1 and tcard(e).get('s') == 'ВЫХОД 25')
    check(tcard(e).get('s') == 'ВЫХОД 25' and undo_n(e) == n0 + 1, f'card: the words changed in one step: {tcard(e).get("s")!r}')
    new_words = sorted(picked(e))
    proper('ВЫХОД 25', [text(e, i) for i in picked(e)])
    print(e.shot('card_words'))
    type_into(e, 'brush:text_h', 1.5)
    until(lambda: undo_n(e) == n0 + 2 and abs(tcard(e).get('h', 0) - round(1.5 * UPM)) < 1)
    lo2, hi2 = box_of([text(e, i) for i in picked(e)])
    check(abs(tcard(e)['h'] - round(1.5 * UPM)) < 1 and (hi2[2] - lo2[2]) > (hi[2] - lo[2]) * 1.3, f'card: «Высота букв» 1.5 m: taller letters: {hi2[2] - lo2[2]:.0f} after {hi[2] - lo[2]:.0f}')
    type_into(e, 'brush:text_d', 0.2)
    until(lambda: undo_n(e) == n0 + 3 and abs(tcard(e).get('d', 0) - round(0.2 * UPM)) < 1)
    lo3, hi3 = box_of([text(e, i) for i in picked(e)])
    check(abs(lo3[1] + round(0.2 * UPM)) < 0.6, f'card: «Выступ» 0.2 m: the letters stand {round(0.2 * UPM)} out: {lo3}')
    for k in range(3):
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0 + 2 - k)
    pick(e, (-250, -1, 128))
    until(lambda: tcard(e).get('txt') == txt0)
    check(tcard(e).get('txt') == txt0, 'card: three Ctrl+Z give the first text back exactly')
    keys(e, 'y', ctrl=True)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: tcard(e).get('s') is not None)
    check(tcard(e).get('s') == 'ВЫХОД 25' and sorted(picked(e)) == new_words, f'card: Ctrl+Y brings the new words back, the whole text picked: {tcard(e).get("s")!r} {len(picked(e))} of {len(new_words)}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    pick(e, (-250, -1, 128))
    until(lambda: tcard(e).get('txt') == txt0)
    n0 = undo_n(e)
    type_into(e, 'brush:text_turn', 30)
    until(lambda: undo_n(e) == n0 + 1 and tcard(e).get('turn') == 30)
    check(tcard(e).get('turn') == 30, 'card: «Поворот» 30°: the line turns in the wall')
    proper('turned', [text(e, i) for i in picked(e)])
    print(e.shot('card_turned'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    pick(e, (-250, -1, 128))
    until(lambda: tcard(e).get('txt') == txt0)
    n0 = undo_n(e)
    tap(e, 'brush:text_mat:cvet_krasnyi')
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: 'cvet_krasnyi' in (tcard(e).get('mat') or ''))
    red = mats([text(e, i) for i in picked(e)])
    check(all('cvet_krasnyi' in m for m in red), f'card: red paint on all the letters: {red}')
    print(e.shot('card_red'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    # «фон»: a plate under the letters, its margin and thickness of its own
    pick(e, (-250, -1, 128))
    until(lambda: tcard(e).get('txt') == txt0)
    n0 = undo_n(e)
    tap(e, 'brush:text_back:cvet_seryi')
    until(lambda: undo_n(e) == n0 + 1 and tcard(e).get('back'))
    check('cvet_seryi' in (tcard(e).get('back') or ''), f'card: «Фон» grey: a plate under the letters: {tcard(e).get("back")}')
    type_into(e, 'brush:text_pad', 0.5)
    until(lambda: undo_n(e) == n0 + 2)
    type_into(e, 'brush:text_plate', 0.1)
    until(lambda: undo_n(e) == n0 + 3)
    tp = tcard(e)
    pad, plate = tp.get('pad'), tp.get('plate')
    check(pad == round(0.5 * UPM) and plate == round(0.1 * UPM), f'card: «Поля таблички» 0.5 m and «Толщина таблички» 0.1 m, one step each: {pad} {plate}')
    pts = [text(e, i) for i in picked(e)]
    grey = [x for x in pts if 'cvet_seryi' in x]
    letters = [x for x in pts if 'cvet_seryi' not in x]
    check(len(grey) == 1 and len(letters) == tp['pieces'] - 1, f'the plate is one block, the letters the rest: {len(grey)} {len(letters)}')
    plo, phi = G.bounds(grey[0])
    llo, lhi = box_of(letters)
    check(abs(plo[1] + plate) < 0.6 and abs(phi[1]) < 0.6 and abs(llo[1] + plate + tp['d']) < 0.6 and abs(lhi[1] + plate) < 0.6,
          f'the plate stands {plate} out of the wall, the letters stand on it: plate {plo[1]}..{phi[1]}, letters {llo[1]}..{lhi[1]}')
    check(abs((llo[0] - plo[0]) - pad) < 1.5 and abs((phi[0] - lhi[0]) - pad) < 1.5, f'the plate reaches {pad} past the letters: {llo[0] - plo[0]:.1f} {phi[0] - lhi[0]:.1f}')
    print(e.shot('card_plate'))
    # a colour of one's own: picked in the picker and taken
    m0 = undo_n(e)
    tap(e, 'brush:text_mat:own')
    seen(e, 'brush:text_mat:take')
    r = e.wait_rect('brush:text_mat:picker')
    send(e, {'move': [r[0] + (r[2] - r[0]) * 0.8, r[1] + (r[3] - r[1]) * 0.25]}, {'wait': 2}, {'click': 'left'}, {'wait': 3})
    print(e.shot('own_colour'))
    tap(e, 'brush:text_mat:take')
    until(lambda: undo_n(e) == m0 + 1)
    own = mats([text(e, i) for i in picked(e) if 'cvet_seryi' not in text(e, i)])
    hexed = all(re.search(r'/cvet_[0-9a-f]{6}$', m) for m in own)
    vmt_ok = hexed and all(glob.glob(F.SB + '/lad/**/materials/' + m.lower() + '.vmt', recursive=True) for m in own)
    check(len(own) == 1 and hexed and vmt_ok, f'own colour: the letters get a flat colour of their own, made into «Мои текстуры»: {own}')
    for k in range(4):
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == m0 - k)
    until(lambda: undo_n(e) == n0)

    # ---- cut into the wall
    keys(e, 'Escape')
    B, tb = place(e, 'cut_wall', 'cut', 'Склад №3', (250, 0, 128), CAM_WALL, 0.9, 0.15)
    counts['Склад №3 вырезанный'] = len(B)
    db = tb['d']
    wt = text(e, wall)
    check(wt is not None, 'cut: the wall keeps its own block (its back wall)')
    wlo, whi = G.bounds(wt)
    check(abs(wlo[1] - db) < 0.6 and abs(whi[1] - 32) < 0.6 and abs(wlo[0] + 512) < 0.6 and abs(whi[0] - 512) < 0.6, f'cut: the back wall stands from {db} to 32 across the whole wall: {wlo} {whi}')
    lo, hi = box_of([text(e, i) for i in B])
    check(abs(lo[1]) < 0.6 and abs(hi[1] - db) < 0.6, f'cut: the layer with the letters left out is {db} deep: {lo} {hi}')
    got = vol([text(e, i) for i in B]) + G.volume(wt)
    want = V_wall - tb['letters_area'] * db
    check(abs(got - want) <= 0.02 * tb['letters_area'] * db, f'cut: the pieces and the wall are the wall less the letters: {got:.0f} of {want:.0f}')
    check(tb['host']['t'] == 32 and tb['host']['mat'] in [m.upper() for m in wall_mat] + wall_mat, f'cut: the text knows its block: {tb["host"]["t"]} {tb["host"]["mat"]}')
    # right through: a stencil
    keys(e, 'Escape')
    pick(e, (250, 4, 200))
    until(lambda: tcard(e).get('s') == 'Склад №3')
    n0 = undo_n(e)
    type_into(e, 'brush:text_d', round(32 / UPM, 2))
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: tcard(e).get('d') == 32)
    check(text(e, wall) is None and tcard(e).get('d') == 32, f'cut: depth = the wall\'s thickness: right through, no back wall: {tcard(e).get("d")}')
    st = [text(e, i) for i in picked(e)]
    check(abs(vol(st) - (V_wall - tb['letters_area'] * 32)) <= 0.02 * tb['letters_area'] * 32, 'cut through: the pieces are the wall less the letters')
    print(e.shot('cut_through'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0 and text(e, wall) is not None)
    check(text(e, wall) == wt, 'cut through, Ctrl+Z: the back wall is back byte for byte')

    # ---- the wall moved with what is on it: both texts go along
    keys(e, 'Escape')
    # the cut layer covers the wall's whole face, so the wall behind it is picked by id
    e.call(cmd='brush', op='select', ids=[wall])
    until(lambda: sorted(picked(e)) == [wall])
    a_before = [text(e, i) for i in A]
    n0 = undo_n(e)
    move_x(e, 128)
    until(lambda: undo_n(e) == n0 + 1)
    moved = G.bounds(text(e, wall))[0][0] - wlo[0]
    a_after = [text(e, i) for i in A]
    shift = box_of(a_after)[0][0] - box_of(a_before)[0][0]
    check(abs(moved - 128) < 0.6 and abs(shift - 128) < 0.6, f'moved 128 along the wall with what is on it: wall {moved}, raised text {shift}')
    keys(e, 'Escape')
    e.call(cmd='tool', name='select')
    pick(e, (-250 + 128, -1, 128))
    until(lambda: tcard(e).get('s') is not None)
    check(tcard(e).get('s') == 'ВХОД 24', 'the raised text moved along is still a text')
    pick(e, (250 + 128, 4, 200))
    until(lambda: tcard(e).get('s') is not None)
    check(tcard(e).get('s') == 'Склад №3', f'the cut text moved along is still a text: {tcard(e).get("s")}')
    n1 = undo_n(e)
    type_into(e, 'brush:text_d', 0.1)
    until(lambda: undo_n(e) == n1 + 1)
    check(undo_n(e) == n1 + 1 and abs(G.bounds(text(e, wall))[0][1] - round(0.1 * UPM)) < 0.6, 'the cut text moved along still edits its wall: a shallower cut')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n1)
    keys(e, 'Escape')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)

    # ---- Delete gives the face back
    e.call(cmd='tool', name='select')
    pick(e, (250, 4, 200))
    until(lambda: tcard(e).get('s') == 'Склад №3')
    n0 = undo_n(e)
    keys(e, 'Delete')
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: all(text(e, i) is None for i in B))
    back = text(e, wall)
    check(back is not None and G.bounds(back) == G.bounds(wall_text0) and abs(G.volume(back) - V_wall) < 1e-6, f'Delete: the text goes and the wall is whole again: {back and G.bounds(back)}')
    check(back is not None and mats([back]) == set(wall_mat), f'Delete: the face has its own material again: {back and mats([back])}')
    print(e.shot('cut_deleted'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    check(all(text(e, i) for i in B) and text(e, wall) == wt, 'Delete, Ctrl+Z: the cut text and its back wall are back')

    # ---- the wall deleted together with the text cut into it: both go, nothing comes back
    e.call(cmd='brush', op='select', ids=sorted(B) + [wall])
    until(lambda: sorted(picked(e)) == sorted(B + [wall]))
    n0 = undo_n(e)
    keys(e, 'Delete')
    until(lambda: undo_n(e) == n0 + 1 or e.rect('ask:blocks') is not None)
    if e.rect('ask:blocks'):
        e.click('ask:blocks', frames=4)
    until(lambda: undo_n(e) == n0 + 1)
    check(text(e, wall) is None and all(text(e, i) is None for i in B), f'the wall and its cut text deleted together: both gone, no block put back: {text(e, wall) is None}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    check(text(e, wall) == wt and all(text(e, i) for i in B), 'Ctrl+Z: the wall and the cut text are back')

    # ---- a text on another block standing against the wall stays when the wall moves
    box = e.call(cmd='brush', op='box', lo=[-480, -64, 0], hi=[-416, 0, 64])['created']
    keys(e, 'Escape')
    T, tt = place(e, 'on_box_top', 'raised', 'Б', (-448, -32, 64), CAM_SLAB, 0.5, 0.05)
    keys(e, 'Escape')
    e.call(cmd='brush', op='select', ids=[wall])
    until(lambda: sorted(picked(e)) == [wall])
    t_before = [text(e, i) for i in T]
    n0 = undo_n(e)
    e.call(cmd='camera', **CAM_WALL)
    move_x(e, 128)
    until(lambda: undo_n(e) == n0 + 1)
    check([text(e, i) for i in T] == t_before and abs(G.bounds(text(e, wall))[0][0] - wlo[0] - 128) < 0.6,
          'the wall moved: the text lying on the top of a block in front of it stays where it is')
    keys(e, 'Escape')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    e.call(cmd='brush', op='select', ids=sorted(T) + [box])
    until(lambda: len(picked(e)) == len(T) + 1)
    n0 = undo_n(e)
    keys(e, 'Delete')
    until(lambda: undo_n(e) == n0 + 1 or e.rect('ask:blocks') is not None)
    if e.rect('ask:blocks'):
        e.click('ask:blocks', frames=4)
    until(lambda: undo_n(e) == n0 + 1)

    # ---- on the slab lying on the ground
    keys(e, 'Escape')
    C, tc = place(e, 'raised_ground', 'raised', 'ВХОД 24', (-350, -800, 32), CAM_SLAB, 1.0, 0.1)
    lo, hi = box_of([text(e, i) for i in C])
    check(abs(lo[2] - 32) < 0.6 and abs(hi[2] - 32 - tc['d']) < 0.6, f'raised on the slab: the letters lie on it, {tc["d"]} high: {lo} {hi}')
    keys(e, 'Escape')
    D, td = place(e, 'cut_ground', 'cut', 'Склад №3', (350, -800, 32), CAM_SLAB, 0.9, 0.15)
    counts['Склад №3 вырезанный, на полу'] = len(D)
    lo, hi = box_of([text(e, i) for i in D])
    st = text(e, slab)
    check(abs(lo[2] - 32 + td['d']) < 0.6 and abs(hi[2] - 32) < 0.6 and st is not None and abs(G.bounds(st)[1][2] - (32 - td['d'])) < 0.6, f'cut into the slab: the layer {td["d"]} deep, the slab under it: {lo} {hi}')
    keys(e, 'Escape')
    E, te = place(e, 'apart_ground', 'apart', 'ВХОД 24', (0, -620, 32), CAM_SLAB, 1.0, 0.15)
    counts['ВХОД 24 отдельно'] = len(E)
    lo, hi = box_of([text(e, i) for i in E])
    check(abs(lo[2] - 32) < 0.6 and hi[2] > 32 + 40 and abs(te['normal'][1] + 1) < 1e-6 and (hi[1] - lo[1]) <= te['d'] + 0.6, f'apart: the letters stand on the slab facing the camera: {lo} {hi} {te["normal"]}')

    # ---- hostile characters, a missing one, typing speed
    keys(e, 'Escape')
    hostile = '«"}{\\» ёй 0-9 №%;='
    H, th = place(e, 'hostile', 'raised', hostile, (-250, 0, 210), CAM_WALL, 0.5, 0.05)
    check(th['s'] == hostile, f'hostile characters kept exactly: {th["s"]!r}')
    keys(e, 'Escape')
    setup(e, 'raised', 'A☃B', 0.6, 0.05)
    e.call(cmd='camera', **CAM_WALL)
    hover(e, (250, 0, 220))
    check(e.rect('block:text_pieces_missing') is not None, 'a character the font lacks is named in the panel')
    print(e.shot('missing'))
    type_into(e, 'block:text', '')
    e.call(cmd='perf', reset=True)
    seen(e, 'block:text')
    e.click('block:text', frames=2)
    line = 'Склад номер 3, вход со двора!'
    for c in (line + 'Ё')[:30]:
        send(e, {'text': c}, {'wait': 2})
    p = e.call(cmd='perf')
    send(e, {'key': 'Enter'})
    check(p.get('ms_p99') is not None and p['ms_p99'] < 100 and p.get('hitches_50ms', 99) <= 3, f'typing 30 characters: frames p50 {p.get("ms_p50")} ms, p99 {p.get("ms_p99")} ms, max {p.get("ms_max")} ms, over 50 ms: {p.get("hitches_50ms")}')

    # ---- saved, opened again, built
    keys(e, 'Escape')
    e.call(cmd='tool', name='select')
    keep = {i: text(e, i) for i in A + B + C + D + E + H}
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = open(path, encoding='utf-8').read()
    check('rh_text' in saved and '\\"' not in saved, 'the file keeps the texts, nothing in it unescaped')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    check(all(text(e, i) == t for i, t in keep.items()), f'opened again: every piece reads back byte for byte ({len(keep)})')
    for name, ids, s in (('raised', A, 'ВХОД 24'), ('cut', B, 'Склад №3'), ('hostile', H, hostile), ('apart', E, 'ВХОД 24')):
        e.call(cmd='brush', op='select', ids=ids)
        until(lambda: sorted(picked(e)) == sorted(ids))
        until(lambda: tcard(e).get('s') is not None)
        check(tcard(e).get('s') == s, f'{name}: opened again it is still the text {s!r}, editable')
    e.call(cmd='brush', op='select', ids=B)
    until(lambda: tcard(e).get('s') == 'Склад №3')
    n0 = undo_n(e)
    type_into(e, 'brush:text', 'Склад №4')
    until(lambda: undo_n(e) == n0 + 1)
    check(tcard(e).get('s') == 'Склад №4', 'opened again, the cut text takes new words')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    e.call(cmd='save')
    again = open(path, encoding='utf-8').read()
    e.call(cmd='open', path=path)
    e.wait_loaded()
    e.call(cmd='save')
    check(open(path, encoding='utf-8').read() == again, 'saved again without changes: the file is byte for byte the same')
    e.call(cmd='camera', **CAM_SLAB)
    print(e.shot('all'))
    bsp = G.draft_build(e, F, check)
    if bsp:
        solids = sum(1 for s in G.solids_of(open(path, encoding='utf-8', errors='replace').read()).values() if 'dispinfo' not in s)
        nb = G.bsp_brushes(bsp)
        check(nb == solids, f'every block, every letter, is a brush in the BSP: {nb} brushes for {solids} blocks')
    print('blocks per text:', counts)
finally:
    e.stop()
F.finish()
