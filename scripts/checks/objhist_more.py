"""Each thing's own history, the rest of it, on a map from «Новая карта» (real input unless said otherwise).

1. Copies: a prop copied with Ctrl+D, copied and pasted with Ctrl+C / Ctrl+V, a block copied with Ctrl+D:
   each copy's first entry says what it was copied from.
2. A prop moved with the arrow; hovering its older entry shows its own model, see-through, where it stood.
3. Things built from a recipe put back from the card: a road after one of its points was dragged, an outline
   block after it was moved; each in one undo step, Ctrl+Z takes it back.
4. A house wall (made and moved by port commands) written again five times: one history across its new
   numbers; put back from the card to where it was first drawn.
5. «Сохранить как» (port command): the old map's history stays as it was at that moment, the new map's goes
   on; each opens with its own.
6. The map file moved to another folder: its history follows it.
7. Another map put at that path: it gets no history of the first one.
8. A map opened from a read-only folder: everything works, the history is kept, nothing is written beside
   the map. A history folder that cannot be written: one plain line, the map saves as usual.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python objhist_more.py
"""
import os, shutil, subprocess, time

import fixlib as F
import freegeo as G
from fixlib import check
from objhist_check import px, click3, ctrl, text, picked, hist, said, drag_x, card_show, card_click, open_history

USER = os.environ.get('USERNAME', '')


def stats(e, flush=False):
    return e.call(cmd='objhist', op='flush' if flush else 'stats')


def deny(d):
    # not (W): its generic write holds SYNCHRONIZE, and a deny of that stops even reading
    subprocess.run(['icacls', d, '/deny', f'{USER}:(OI)(CI)(WD,AD,WEA,WA,DC)'], capture_output=True)


def allow(d):
    subprocess.run(['icacls', d, '/remove:d', USER], capture_output=True)


def ground(e):
    r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
    return round(r['point'][2]) if r.get('hit') else 0


exe = F.setup()
ro = f'{F.MAPS}/ro'
lad_ro = f'{F.SB}/lad_ro'
e = F.Ed(exe, 'objmore')
try:
    e.new_map('more', size='small')
    path = e.status().get('map')
    for s in e.call(cmd='list', **{'class': 'info_player_start'}, limit=4)['entities']:
        e.call(cmd='move', ids=[s['id']], to=[-1400, -1400, 64])
    g = ground(e)
    e.call(cmd='camera', pos=[0, -900, g + 520], ang=[30, 90])
    e.settle(8)

    # 1. copies
    P = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[-300, 0, g])['id']
    e.settle(6)
    e.call(cmd='tool', name='select')
    click3(e, (-300, 0, g + 24))
    check(e.call(cmd='list', selected=True)['entities'][0]['id'] == P, 'a click picks the prop')
    ctrl(e, 'd')
    c1 = [x['id'] for x in e.call(cmd='list', selected=True)['entities']]
    s1 = said(e, f'e{c1[0]}') if c1 and c1[0] != P else []
    check(s1[:1] == ['скопирован с «oildrum001»'], f'Ctrl+D: the copy says where from: {s1}')
    e.key('Escape')
    click3(e, (-300, 0, g + 24))
    ctrl(e, 'c')
    q = px(e, (300, -200, g))[0]
    e.inp({'move': q}, {'wait': 4}, {'key_down': 'Control'}, {'key': 'v'}, {'key_up': 'Control'}, frames=10)
    e.settle(8)
    c2 = [x['id'] for x in e.call(cmd='list', selected=True)['entities']]
    s2 = said(e, f'e{c2[0]}') if c2 and c2[0] not in (P, *c1) else []
    check(s2[:1] == ['вставлен, скопирован с «oildrum001»'], f'Ctrl+C, Ctrl+V: the pasted one says where from: {s2}')
    e.key('Escape')
    Bx = e.call(cmd='brush', op='box', lo=[0, 300, g], hi=[128, 428, g + 128])['created']
    e.settle(6)
    click3(e, (64, 300, g + 64))
    check(picked(e) == [Bx], f'the block picked: {picked(e)}')
    ctrl(e, 'd')
    cb = [i for i in picked(e) if i != Bx]
    sb = said(e, f's{cb[0]}') if cb else []
    check(sb[:1] == [f'скопирован с блока {Bx}'], f'Ctrl+D on a block: {sb}')
    e.key('Escape')

    # 2. the prop's ghost is its model
    click3(e, (-300, 0, g + 24))
    drag_x(e, 160)
    open_history(e)
    r = card_show(e, 'hist:row:0')
    e.inp({'move': [(r[0] + r[2]) / 2, r[1] + 6]}, {'wait': 6}, frames=8)
    gm = F.until(lambda: stats(e).get('ghost_model'), 5)
    check(bool(gm), 'hovering the older entry shows the prop\'s own model')
    print(e.shot('2_prop_ghost'))
    e.inp({'move': [300, 300]}, frames=4)
    e.key('Escape')

    # 3. recipe things put back from the card: a road
    e.call(cmd='shape', op='make', what='road', pts=[[-900, 900, g], [-300, 1100, g], [300, 1100, g], [900, 900, g]], width=192)
    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', pos=[0, -100, g + 1600], ang=[55, 90])
    e.settle(10)
    click3(e, (0, 1100, g + 4))
    ri = e.call(cmd='shape', op='info')
    pts0 = ri['sel']['pts']
    rk = e.call(cmd='objhist')['key']
    q = ri['pts_px'][1]
    to = px(e, (pts0[1][0], pts0[1][1] + 256, pts0[1][2]))[0]
    e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': to, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    e.settle(10)
    moved_pts = e.call(cmd='shape', op='info')['sel']['pts']
    check(abs(moved_pts[1][1] - pts0[1][1] - 256) < 40, f'the point dragged: {pts0[1]} -> {moved_pts[1]}')
    u0 = e.status()['undo']
    open_history(e)
    card_click(e, 'hist:back:0', frames=12)
    e.settle(10)
    # read from the record: a click on the road's line would add a point
    rec = lambda: ((F.until(lambda: e.call(cmd='shape', op='info').get('sel'), 5) or {}).get('pts') or [])
    back = rec()
    same = len(back) == len(pts0) and all(max(abs(a[i] - b[i]) for i in range(2)) < 1 for a, b in zip(back, pts0))
    check(same and e.status()['undo'] == u0 + 1, f'the road put back to its first points in one undo step: {back}')
    check(said(e, rk)[-1].startswith('возвращён'), f'its history says so: {said(e, rk)[-1:]}')
    print(e.shot('3_road_back'))
    ctrl(e, 'z')
    # the card keeps the points it last showed: read the record from the saved map
    e.call(cmd='save')
    F.until(lambda: not e.status().get('unsaved'), 30)
    import re
    vmf = open(e.status()['map'], encoding='utf-8', errors='replace').read()
    blk = next((b for b in vmf.split('\nentity')[1:] if re.search(r'"id" "%s"' % rk[1:], b.split('solid')[0])), '')
    raw = ''.join(v for k, v in sorted(re.findall(r'"(rh_pts(?:_\d+)?)" "([^"]*)"', blk), key=lambda kv: int(kv[0][7:] or 1)))
    now = [list(map(float, x.split()[:3])) for x in raw.split(';') if x.strip()]
    check(len(now) == len(moved_pts) and abs(now[1][1] - moved_pts[1][1]) < 1, 'Ctrl+Z: the dragged point again')
    e.key('Escape')
    e.call(cmd='brush', op='clear')

    # an outline block, moved with the arrow, put back
    e.call(cmd='camera', pos=[0, -900, g + 520], ang=[30, 90])
    e.settle(6)
    ob = e.call(cmd='brush', op='outline', **{'from': [[-200, -500, g], [0, -500, g], [-100, -350, g]]}, dist=96)
    oid = (ob.get('created') or ob.get('pieces') or [None])
    oid = oid[0] if isinstance(oid, list) else oid
    e.call(cmd='brush', op='clear')
    click3(e, (-100, -450, g + 96))
    ok_ids = picked(e)
    ek = e.call(cmd='objhist')['key']
    lo0 = G.bounds(text(e, ok_ids[0]))[0]
    drag_x(e, 128)
    lo1 = G.bounds(text(e, picked(e)[0]))[0]
    check(ek.startswith('e') and abs(lo1[0] - lo0[0] - 128) < 1, f'the outline block is one thing, moved by 128: {ek} {lo0[0]} -> {lo1[0]}')
    open_history(e)
    card_click(e, 'hist:back:0', frames=12)
    lo2 = G.bounds(text(e, picked(e)[0]) or text(e, ok_ids[0]))[0]
    check(abs(lo2[0] - lo0[0]) < 1, f'put back where it was drawn: {lo2[0]} vs {lo0[0]}')
    print(e.shot('3_outline_back'))
    e.key('Escape')
    e.call(cmd='brush', op='clear')

    # 4. a house wall written again five times
    e.call(cmd='house', op='wall', a=[600, -600], b=[1000, -600])
    walls = lambda: [p for p in e.call(cmd='house', op='info')['parts'] if p.get('kind') == 'wall' or 'a' in p]
    w0 = walls()[-1]
    for i in range(5):
        e.call(cmd='house', op='move_wall', ent=walls()[-1]['ent'], by=16)
        e.settle(2)
    w5 = walls()[-1]
    sw = said(e, f'e{w5["ent"]}')
    check(len(sw) == 6, f'five edits, one history of six entries: {w0["ent"]} -> {w5["ent"]}: {sw}')
    e.call(cmd='camera', pos=[800, -1200, g + 300], ang=[20, 90])
    e.settle(6)
    e.call(cmd='brush', op='select', ids=w5['solids'])
    e.settle(4)
    check(e.call(cmd='objhist')['key'] == f'e{w5["ent"]}', 'the wall\'s blocks show the wall\'s history')
    open_history(e)
    card_click(e, 'hist:back:0', frames=12)
    w6 = walls()[-1]
    check(abs(w6['a'][1] - w0['a'][1]) < 1 and len(said(e, f'e{w6["ent"]}')) == 7, f'the wall put back to where it was drawn: y {w6["a"][1]} vs {w0["a"][1]}')
    print(e.shot('4_wall_back'))
    e.key('Escape')
    e.call(cmd='brush', op='clear')

    # 4b. the same wall moved five times by the mouse: one history, and back to where it was
    e.call(cmd='camera', pos=[800, -1200, g + 300], ang=[20, 90])
    e.settle(6)
    click3(e, (800, -600, g + 96))
    wk = e.call(cmd='objhist')['key']
    n0 = len(said(e, wk))
    x0 = walls()[-1]['a'][0]
    moved = 0
    for i in range(5):
        moved += 1 if drag_x(e, 32) else 0
        e.settle(4)
    wk5 = e.call(cmd='objhist')['key']
    s5 = said(e, wk5)
    x5 = walls()[-1]['a'][0]
    check(moved == 5 and abs(x5 - x0 - 160) < 2, f'the wall moved five times by the mouse: {moved} drags, x {x0} -> {x5}')
    check(len(s5) == n0 + 5, f'one history goes on through the five mouse moves: {wk} -> {wk5}, {n0} -> {len(s5)}: {s5}')
    open_history(e)
    card_click(e, f'hist:back:{n0 - 1}', frames=12)
    x6 = walls()[-1]['a'][0]
    check(abs(x6 - x0) < 1, f'«Вернуть» puts the wall back before the mouse moves: x {x6} vs {x0}')
    print(e.shot('4b_wall_mouse_back'))
    e.key('Escape')
    e.call(cmd='brush', op='clear')

    # 5. «Сохранить как»
    ctrl(e, 's')
    F.until(lambda: not e.status().get('unsaved'), 30)
    click3(e, (64, 300, g + 64))
    drag_x(e, 64)
    n_saved = len(said(e, f's{Bx}'))
    st0 = stats(e, True)
    old_file = st0['file']
    path2 = f'{F.MAPS}/more2/more2.vmf'
    os.makedirs(os.path.dirname(path2), exist_ok=True)
    e.call(cmd='save_as', path=path2)
    F.until(lambda: e.status().get('map', '').replace('\\', '/').endswith('more2.vmf'), 20)
    st1 = stats(e, True)
    old_bytes = open(old_file, 'rb').read()
    drag_x(e, 64)
    st2 = stats(e, True)
    check(st1['file'] != old_file and st1['id'] != st0['id'], f'the new map writes a history file of its own: {st1["file"]}')
    check(open(old_file, 'rb').read() == old_bytes, 'the old map\'s history is left as it was at «Сохранить как»')
    n_new = len(said(e, f's{Bx}'))
    ctrl(e, 's')
    F.until(lambda: not e.status().get('unsaved'), 30)
    e.stop()
    e = F.Ed(exe, 'objmore2', args=[path2])
    e.wait_loaded()
    check(len(said(e, f's{Bx}')) == n_new, f'the new map opens with its history to the last move: {said(e, f"s{Bx}")}')
    e.stop()
    e = F.Ed(exe, 'objmore3', args=[path])
    e.wait_loaded()
    so = said(e, f's{Bx}')
    check(len(so) == n_saved - 1, f'the old map opens with its own: up to what it was saved with ({len(so)} of {n_new})')
    e.stop()

    # 6. moved to another folder
    path3 = f'{F.MAPS}/moved/more2.vmf'
    os.makedirs(os.path.dirname(path3), exist_ok=True)
    shutil.move(path2, path3)
    e = F.Ed(exe, 'objmore4', args=[path3])
    e.wait_loaded()
    check(len(said(e, f's{Bx}')) == n_new, f'moved to another folder: the history follows ({len(said(e, f"s{Bx}"))})')
    e.stop()

    # 8. read-only folder of the map (before 7 overwrites it)
    os.makedirs(ro, exist_ok=True)
    shutil.copy2(path3, f'{ro}/more_ro.vmf')
    files0 = sorted(os.listdir(ro))
    deny(ro)
    e = F.Ed(exe, 'objmore5', args=[f'{ro}/more_ro.vmf'])
    e.wait_loaded()
    e.call(cmd='camera', pos=[0, -900, g + 520], ang=[30, 90])
    e.settle(6)
    e.call(cmd='tool', name='select')
    click3(e, (64 + 128, 300, g + 64))
    k_ro = picked(e)
    drag_x(e, -64)
    st = stats(e, True)
    check(bool(k_ro) and st['entries'] > 0 and st.get('note') is None and os.path.exists(st['file']), f'a map from a read-only folder: edited, its history kept in the editor\'s folder ({st["file"]})')
    e.stop()
    allow(ro)
    check(sorted(os.listdir(ro)) == files0, f'nothing written beside the map: {sorted(os.listdir(ro))}')
    # a history folder that cannot be written
    os.makedirs(f'{lad_ro}/RustyHammer/histories', exist_ok=True)
    deny(f'{lad_ro}/RustyHammer/histories')
    e = F.Ed(exe, 'objmore6', args=[path3], extra_env={'LOCALAPPDATA': lad_ro})
    e.wait_loaded()
    e.call(cmd='camera', pos=[0, -900, g + 520], ang=[30, 90])
    e.settle(6)
    e.call(cmd='tool', name='select')
    click3(e, (64 + 128, 300, g + 64))
    drag_x(e, -64)
    note = F.until(lambda: stats(e, True).get('note'), 10) or ''
    check('не записывается' in note and 'только для чтения' in note, f'one plain line: {note}')
    ctrl(e, 's')
    check(F.until(lambda: not e.status().get('unsaved'), 30), 'the map saves as usual')
    print(e.shot('8_broken'))
    e.stop()
    allow(f'{lad_ro}/RustyHammer/histories')

    # 7. another map put at the same path
    e = F.Ed(exe, 'objmore7')
    e.new_map('fresh', size='small')
    fresh = e.status().get('map')
    e.call(cmd='brush', op='box', lo=[0, 300, g], hi=[128, 428, g + 128])
    ctrl(e, 's')
    F.until(lambda: not e.status().get('unsaved'), 30)
    e.stop()
    shutil.copy2(fresh, path3)
    e = F.Ed(exe, 'objmore8', args=[path3])
    e.wait_loaded()
    st = stats(e)
    check(st['things'] == 0, f'another map at the same path takes no history of the first: {st["things"]} things')
finally:
    try:
        allow(ro)
        allow(f'{lad_ro}/RustyHammer/histories')
    except Exception:
        pass
    e.stop()
F.finish()
