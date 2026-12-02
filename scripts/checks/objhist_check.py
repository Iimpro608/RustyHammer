"""Each thing's own history («История» in the card), through real input on a map from «Новая карта».

1. A block drawn with «Блок», moved with the arrow, one face painted with «Кисть», cut in two with «Разрезать»,
   one half moved: each half's card lists what happened to it, newest first, the cut on both.
2. Hovering an entry draws what the half was like; «Вернуть к этому виду» on «before the move» puts back only
   that half (every other block and entity of the map byte-identical); one Ctrl+Z takes the restore back.
3. Delete → the entry «удалён»; Ctrl+Z → the history is back.
4. A prop moved twice by the arrow, put back to the first place from its card.
5. Saved, the editor closed, opened again: the histories are the same. The VMF carries nothing of them.
6. Another move, the editor killed (own PID) after the history was written, opened again with the recovered
   work: the history ends with that move.
7. The history file overwritten with rubbish: the map opens, one plain line says the history was dropped.
8. A draft build of the map with histories is clean.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python objhist_check.py
"""
import glob, os, re, time

import fixlib as F
import freegeo as G
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def hist(e, key):
    return e.call(cmd='objhist', key=key)['entries']


def said(e, key):
    return [x['said'] for x in hist(e, key)]


def drag_x(e, d):
    """The move arrow dragged by `d` along X."""
    e.key('w', frames=6)
    e.settle(6)
    h = e.call(cmd='ui').get('handles') or {}
    tip = (h.get('tips') or [None])[0]
    if not (tip and h.get('pivot')):
        return False
    piv = h['pivot']
    a, b = px(e, piv, (piv[0] + d, piv[1], piv[2]))
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
    e.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(start[0] + end[0]) / 2, (start[1] + end[1]) / 2], 'frames': 8}},
          {'drag': {'to': end, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)
    e.settle(6)
    return True


def card_show(e, name):
    """The card scrolled until the control is wholly in sight; its rect."""
    e.wait_rect(name)
    r = None
    for _ in range(30):
        rs = e.rects()
        r, w = rs.get(name), rs.get('card:view')
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            break
        up = r is not None and r[1] < w[1] + 2
        e.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': 2 if up else -2}, frames=6)
    return e.rect(name)


def card_click(e, name, frames=8):
    card_show(e, name)
    e.click(name, frames)
    e.settle(6)


def open_history(e):
    if not any(k.startswith('hist:row:') for k in e.rects()):
        card_click(e, 'hist:header')


def snapshot(e):
    """The whole document as it would be written: a numbered version beside the map."""
    p = e.call(cmd='save_version')['version']
    t = open(p, encoding='utf-8', errors='replace').read()
    os.remove(p)
    return t


def pick_tile(e, word, skip=()):
    e.click('mat:search', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    e.settle(10)
    names = [t for t in F.until(lambda: [k for k in e.rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map')], 10) or [] if t[4:] not in skip]
    if not names:
        return None
    e.click(names[0], frames=8)
    e.settle(6)
    return names[0][4:]


def main():
    exe = F.setup()
    e = F.Ed(exe, 'objhist')
    path = None
    try:
        d = e.new_map('hist', size='small')
        path = e.status().get('map')
        ctrl(e, 's')
        g = 0
        for s in e.call(cmd='list', **{'class': 'info_player_start'}, limit=4)['entities']:
            e.call(cmd='move', ids=[s['id']], to=[-700, -700, 64])
        r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
        g = round(r['point'][2]) if r.get('hit') else 0
        e.call(cmd='camera', pos=[200, -900, g + 520], ang=[30, 90])
        e.settle(8)

        # 1. drawn with «Блок»
        e.call(cmd='tool', name='block')
        e.settle(6)
        a, b = px(e, (0, -64, g), (256, 64, g))
        e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
        e.settle(10)
        made = picked(e)
        check(len(made) == 1, f'«Блок» drew one block: {made}')
        A = made[0]
        e.key('Escape')
        e.call(cmd='tool', name='select')
        top = G.bounds(text(e, A))[1][2]
        click3(e, (128, 0, top))
        check(picked(e) == [A], f'a click picks it: {picked(e)}')
        check(len(hist(e, f's{A}')) == 1 and said(e, f's{A}')[0].startswith('создан'), f'its history starts with «создан»: {said(e, f"s{A}")}')
        moved = drag_x(e, 128)
        lo = G.bounds(text(e, A))[0]
        check(moved and abs(lo[0] - 128) < 1, f'the arrow moved it by 128: x {lo[0]}')
        e.key('Escape')
        # one face painted
        e.call(cmd='tool', name='faces')
        e.settle(8)
        e.click('face:paint', frames=8)
        # the brush starts with the picked block's own material: another one from the catalogue
        if not F.until(lambda: e.rect('mat:search'), 3):
            e.click('face:browse', frames=8)
        m1 = pick_tile(e, 'concrete')
        check(bool(m1) and (e.call(cmd='face', op='info').get('paint') or '').lower() == m1.lower(), f'the brush holds {m1}')
        q = px(e, (256, 0, top))[0]
        e.inp({'move': q}, {'wait': 3}, {'click': 'left'}, frames=10)
        e.settle(8)
        e.key('Escape')
        e.key('Escape')
        e.call(cmd='tool', name='select')
        e.settle(4)
        s = said(e, f's{A}')
        check(len(s) == 3 and 'материал' in s[2], f'move and paint are two entries: {s}')
        # cut in two across X 256
        click3(e, (256, 0, top))
        e.click('brush:clip', frames=8)
        click3(e, (256, -48, top))
        click3(e, (256, 48, top))
        e.key('Enter', frames=10)
        e.settle(8)
        parts = picked(e)
        check(len(parts) == 2 and A in parts, f'cut in two, the old number kept by one part: {parts}')
        B = next(p for p in parts if p != A)
        sa, sb = said(e, f's{A}'), said(e, f's{B}')
        check(len(sa) == 4 and len(sb) == 4 and 'разрезан' in sa[3] and 'разрезан' in sb[3], f'both halves: made, moved, painted, cut: {sa} / {sb}')
        cut_b = text(e, B)
        e.key('Escape')
        e.key('Escape')
        # one half moved
        xb = G.bounds(cut_b)
        click3(e, ((xb[0][0] + xb[1][0]) / 2, 0, top))
        check(picked(e) == [B], f'the half picked: {picked(e)}')
        drag_x(e, 64)
        check(abs(G.bounds(text(e, B))[0][0] - xb[0][0] - 64) < 1, 'the half moved by 64')
        sa, sb = said(e, f's{A}'), said(e, f's{B}')
        check(len(sa) == 4 and len(sb) == 5 and 'двинут' in sb[4], f'only the moved half has the move: {sa} / {sb}')
        e.call(cmd='camera', pos=[300, -700, top + 360], ang=[28, 90])
        e.settle(6)

        # 2. the card list, the ghost, «Вернуть к этому виду»
        open_history(e)
        rows = sorted(k for k in e.rects() if k.startswith('hist:row:'))
        check(len(rows) == 5, f'the card lists five entries: {rows}')
        print(e.shot('2_card'))
        r = card_show(e, 'hist:row:3')
        e.inp({'move': [(r[0] + r[2]) / 2, r[1] + 6]}, {'wait': 6}, frames=6)
        print(e.shot('2_ghost'))
        before = snapshot(e)
        u0 = e.status()['undo']
        card_click(e, 'hist:back:3', frames=10)
        check(text(e, B) == cut_b, 'the half is back where it was after the cut')
        after = snapshot(e)
        others_b = before.replace(G.solids_of(before)[B], '')
        others_a = after.replace(G.solids_of(after)[B], '')
        check(others_a == others_b, 'every other block and entity of the map is byte-identical')
        check(e.status()['undo'] == u0 + 1, 'the restore is one undo step')
        sb = said(e, f's{B}')
        check(len(sb) == 6 and sb[5].startswith('возвращён'), f'its history says it was put back: {sb[-1]}')
        print(e.shot('2_restored'))
        ctrl(e, 'z')
        check(text(e, B) != cut_b and len(said(e, f's{B}')) == 5, 'one Ctrl+Z takes the restore back, and its entry')
        moved_b = text(e, B)

        # 2b. back to before the cut: the other half is as the cut left it, so the two are one block again
        before = snapshot(e)
        whole_a = text(e, A)
        u0 = e.status()['undo']
        open_history(e)
        card_click(e, 'hist:back:2', frames=10)
        lo, hi = G.bounds(text(e, B))
        check(text(e, A) is None and abs(lo[0] - 128) < 1 and abs(hi[0] - 384) < 1, f'before the cut: one block again, the other half gone: x {lo[0]}..{hi[0]}, A {text(e, A) is not None}')
        after = snapshot(e)
        sol_b, sol_a = G.solids_of(before), G.solids_of(after)
        # two blocks taken out leave two empty lines where one leaves one: lines with text compared
        bare = lambda t: [x for x in t.splitlines() if x.strip()]
        rest_b = bare(before.replace(sol_b[B], '').replace(sol_b[A], ''))
        rest_a = bare(after.replace(sol_a[B], ''))
        check(rest_a == rest_b, 'every other block and entity of the map is byte-identical')
        check(e.status()['undo'] == u0 + 1, 'the two halves made one block in one undo step')
        sb = said(e, f's{B}')
        check(sb[-1].endswith('части снова одна'), f'its history says so: {sb[-1]}')
        print(e.shot('2b_whole'))
        ctrl(e, 'z')
        check(text(e, A) == whole_a and text(e, B) == moved_b, 'one Ctrl+Z: both halves back as they were')
        # the other half moved: before the cut can be shown, not put back
        e.key('Escape')
        click3(e, (128 + 64, 0, top))
        check(picked(e) == [A], f'the other half picked: {picked(e)}')
        drag_x(e, -32)
        e.key('Escape')
        click3(e, ((xb[0][0] + xb[1][0]) / 2 + 64, 0, top))
        check(picked(e) == [B], f'the moved half picked again: {picked(e)}')
        rows = hist(e, f's{B}')
        why = rows[2].get('why') or ''
        open_history(e)
        card_show(e, 'hist:row:2')
        check('уже меняли' in why and not e.rect('hist:back:2') and e.rect('hist:show:2'), f'the entry before the cut says why it cannot go back: {why!r}')
        print(e.shot('2c_why'))
        e.key('Escape')
        ctrl(e, 'z')
        check(abs(G.bounds(text(e, A))[0][0] - 128) < 1, 'Ctrl+Z: the other half back in place')

        # 3. delete, undo
        e.key('Escape')
        click3(e, ((xb[0][0] + xb[1][0]) / 2 + 64, 0, top))
        e.key('Delete', frames=8)
        e.settle(6)
        check(text(e, B) is None and said(e, f's{B}')[-1] == 'удалён', f'deleted: «удалён» {said(e, f"s{B}")[-1:]}')
        ctrl(e, 'z')
        check(text(e, B) == moved_b and len(said(e, f's{B}')) == 5, 'Ctrl+Z brings the block and its history back')

        # 4. a prop, moved twice by the arrow, put back to the first place from its card
        e.key('Escape')
        P = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[-300, 0, g])['id']
        e.settle(6)
        e.call(cmd='select', ids=[P])
        e.settle(6)
        org = lambda: e.call(cmd='list', selected=True)['entities'][0]['origin']
        o0 = org()
        drag_x(e, 96)
        drag_x(e, 96)
        sp = said(e, f'e{P}')
        check(len(sp) >= 3, f'the prop: placed and moved twice: {sp}')
        open_history(e)
        first = hist(e, f'e{P}')[0]['at']
        card_click(e, f'hist:back:{first}', frames=10)
        o1 = org()
        check(o1 == o0, f'put back to where it was placed: {o1} vs {o0}')
        print(e.shot('4_prop'))
        e.key('Escape')

        # 4b. a road: its point dragged; the road is one thing however many pieces it is rebuilt from
        e.call(cmd='shape', op='make', what='road', pts=[[-900, 700, g], [-300, 900, g], [300, 900, g], [900, 700, g]], width=192)
        e.call(cmd='brush', op='clear')
        e.call(cmd='camera', pos=[0, -200, g + 1500], ang=[55, 90])
        e.settle(10)
        click3(e, (0, 900, g + 4))
        ri = e.call(cmd='shape', op='info')
        road = e.call(cmd='objhist')
        check(ri.get('sel') is not None and road['key'].startswith('e'), f'a click picks the road; its history is its record\'s: {road["key"]}')
        n0 = len(road['entries'])
        q = (ri.get('pts_px') or [None, None])[1]
        pt = ri['sel']['pts'][1]
        to = px(e, (pt[0], pt[1] + 256, pt[2]))[0]
        e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': to, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
        e.settle(10)
        rk = road['key']
        sr = said(e, rk)
        check(len(sr) == n0 + 1 and 'точкам' in sr[-1] and e.call(cmd='objhist')['key'] == rk, f'the dragged point is one entry of the same road: {sr}')
        open_history(e)
        print(e.shot('4b_road'))
        e.key('Escape')

        # 5. saved, closed, opened again
        keep = {k: said(e, k) for k in (f's{A}', f's{B}', f'e{P}', rk)}
        ctrl(e, 's')
        F.until(lambda: not e.status().get('unsaved'), 30)
        # saving writes the map anew and reads it back: every entry still leads back to its state
        cans = {k: [x['can'] for x in hist(e, k)] for k in keep}
        check(all(all(c) for c in cans.values()) and {k: said(e, k) for k in keep} == keep, f'after a save the same things, every entry reachable: {cans}')
        vmf = open(path, encoding='utf-8', errors='replace').read()
        check('rh_hist' not in vmf and 'rhhist' not in vmf, 'the VMF has nothing of the history')
        st = e.call(cmd='objhist', op='flush')
        print('size after the session:', st)
        hfile = st['file']
        e.stop()
        beside = [f for f in os.listdir(os.path.dirname(path)) if 'rhhist' in f]
        check(os.path.exists(hfile) and 'RustyHammer' in hfile and not beside, f'the history is in the editor own folder, nothing beside the map: {hfile} {beside}')
        e = F.Ed(exe, 'objhist2', args=[path])
        e.wait_loaded()
        again = {k: said(e, k) for k in keep}
        check(again == keep, f'opened again, the same histories: {again}')
        check(not e.status().get('unsaved'), 'reading the history changes nothing in the map')

        # 6. killed after a move: the recovered work keeps it
        e.call(cmd='camera', pos=[300, -700, top + 360], ang=[28, 90])
        e.settle(6)
        e.call(cmd='tool', name='select')
        click3(e, (64 + 64, 0, top))
        check(picked(e) == [A], f'the other half picked: {picked(e)}')
        drag_x(e, -64)
        n = len(said(e, f's{A}'))
        time.sleep(4)
        pid = e.proc.pid
        e.proc.kill()
        e.proc.wait(30)
        print('killed own editor', pid)
        e = F.Ed(exe, 'objhist3', args=[path])
        e.wait_loaded()
        offer = F.until(lambda: e.status().get('restore_offer'), 20)
        check(bool(offer), f'the unsaved work is offered back: {offer}')
        e.call(cmd='restore', apply=True)
        e.settle(10)
        sa = said(e, f's{A}')
        check(len(sa) == n and 'двинут' in sa[-1], f'the recovered block keeps its history to the last move: {sa}')
        ctrl(e, 's')
        F.until(lambda: not e.status().get('unsaved'), 30)

        # 8. a draft build of the map with histories
        G.draft_build(e, F, check)
        e.stop()

        # 7. a broken history file
        open(hfile, 'wb').write(b'\x1f\x8bthis is not a history')
        e = F.Ed(exe, 'objhist4', args=[path])
        e.wait_loaded()
        note = e.call(cmd='objhist', op='stats').get('note') or ''
        check('История вещей не прочитана' in note, f'one plain line: {note}')
        check(e.call(cmd='list', limit=1) is not None, 'the map is open')
    finally:
        e.stop()
    F.finish()


if __name__ == '__main__':
    main()
