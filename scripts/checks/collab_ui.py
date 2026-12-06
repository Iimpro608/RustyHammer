"""«Онлайн», срез 4: the menu, by real clicks and typing.

A opens a map and starts a room from the menu: the start window explains the firewall question, the server
runs as A's child process on 127.0.0.1 only (WF_COLLAB_BIND), A joins it by itself and its panel shows the
addresses with «Копировать», the room code and the open-network line. B joins through «Войти в комнату друга…»:
first a port where nobody listens, then a wrong code (each gives its plain sentence and B stays where it
was), then the right one. Both see each other in the people list; what A holds shows «занято: Аня» on B; a
block A drags shows on B as a light copy while A's mouse is still down. B keeps a copy for itself and
disconnects. A closes its window: it asks about the room, saves the map through the server and ends; the
map file has A's change.

    python -I scripts/checks/collab_ui.py
"""
import os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, box, check, same, until  # noqa: E402

L.init('sbcollab_ui', 'room')
FLOOR = 'CONCRETE/CONCRETEFLOOR001A'
L.write_map(
    [box(-1024, -1024, -16, 1024, 1024, 0, FLOOR, 2), box(0, 0, 0, 64, 64, 64, L.WALL, 20)],
    'entity\n{\n\t"id" "1100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-600 -600 8"\n}\n'
    'entity\n{\n\t"id" "1101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "-200 0 96"\n}\n')

# the room may autosave the drag before the close: the file is compared with what it was at the start
ORIG = open(L.MAP, encoding='utf-8').read()

A = B = None


def typed(ed, field, text):
    ed.click(field)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': text}, frames=4)


def room(ed):
    return ed.st().get('room') or {}


def listening(pid):
    out = subprocess.run(['powershell', '-NoProfile', '-Command',
                          f'Get-NetTCPConnection -State Listen -OwningProcess {pid} -ErrorAction SilentlyContinue | ForEach-Object {{ "$($_.LocalAddress):$($_.LocalPort)" }}'],
                         capture_output=True, text=True, timeout=60).stdout.split()
    return out


try:
    A = Ed('a')
    until('A up', lambda: A.call(cmd='app', op='state') is not None, 120)
    A.call(cmd='open', path=L.MAP, force=True)
    until('A map', lambda: A.call(cmd='status').get('loaded'), 120)
    A.call(cmd='camera', pos=[32, -400, 160], ang=[15, 90])
    A.settle(6)

    for query, row, cancel in [('Онлайн', 'server', 'together:srv:cancel'), ('Править вместе', 'join', 'together:join:cancel')]:
        A.ctrl('k')
        A.inp({'text': query}, frames=6)
        check(all(A.rect(f'palette:together:{key}') for key in ('server', 'start', 'join')), f'{query} finds the server and both room actions')
        A.click(f'palette:together:{row}')
        A.click(cancel)

    # ---------------------------------------------------------------- A starts a room from the menu
    A.click('menu:Онлайн')
    A.shot('0_menu')
    A.click('together:start')
    typed(A, 'together:start:name', 'Аня')
    A.shot('1_start_window')
    check(room(A).get('dialog') == 'start', f'the start window is up: {room(A).get("dialog")}')
    A.click('together:start:go')
    h = until('A hosting and live', lambda: (lambda s: s['phase'] == 'live' and (s.get('room') or {}).get('hosting') and s)(A.st()), 90)
    check(bool(h), f'A runs the room and is in it: {h and h["phase"]}')
    host = room(A)['hosting']
    port, code, pid = host['port'], host['code'], host['pid']
    check(port and len(code) == 8, f'port {port}, code {code}')
    ls = listening(pid)
    check(ls and all(a.startswith('127.0.0.1:') for a in ls), f'the server listens on this machine only in checks: {ls}')
    addrs = until('addresses found', lambda: room(A).get('addrs'), 30) or []
    check(all(not a['ip'].startswith('127.') for a in addrs), f'addresses for friends: {[(a["ip"], a["what"]) for a in addrs]}')
    # not pressed: it would take this machine's clipboard
    check(bool(A.rect('together:copy:code')) and bool(A.rect('together:copy:addr0')), 'the room code and the address have «Копировать»')
    A.shot('2_panel_host')

    # ---------------------------------------------------------------- B joins by the menu: wrong port, wrong code, right
    B = Ed('b')
    until('B up', lambda: B.call(cmd='app', op='state') is not None, 120)
    # B has no map open: the start screen has the way in
    B.click('start:together')
    nobody = L.free(range(42090, 42100))
    typed(B, 'together:join:addr', f'127.0.0.1:{nobody}')
    typed(B, 'together:join:code', code)
    typed(B, 'together:join:name', 'Боря')
    B.click('together:join:go')
    r = until('nobody there', lambda: (lambda s: s['phase'] == 'refused' and s['refusal'])(B.st()), 30)
    check(bool(r) and 'никто не ждёт' in r, f'nobody at that port, said plainly: {r}')
    B.shot('3_join_nobody')
    typed(B, 'together:join:addr', f'127.0.0.1:{port}')
    typed(B, 'together:join:code', 'ZZZZZZZZ')
    B.click('together:join:go')
    r = until('wrong code', lambda: (lambda s: s['phase'] == 'refused' and 'код' in (s['refusal'] or '') and s['refusal'])(B.st()), 30)
    check(bool(r), f'a wrong code, said plainly: {r}')
    B.shot('4_join_wrong_code')
    typed(B, 'together:join:code', code.lower()[:4] + '-' + code.lower()[4:])
    B.click('together:join:go')
    s = until('B live', lambda: (lambda s: s['phase'] == 'live' and s)(B.st()), 120)
    check(bool(s), 'B is in with the code typed in small letters and a dash')
    until('B scene', lambda: B.call(cmd='status').get('loaded'), 120)
    check(bool(same(A, B)), 'both on the same map')
    until('B dialog closed', lambda: not room(B).get('dialog'), 10)
    ok, err = B.try_call(cmd='open', path=L.MAP, force=True)
    check(not ok and 'в меню «онлайн»' in err.lower(), f'another map cannot replace the shared one: {err}')
    check(until('B in A\'s list', lambda: [p for p in A.st()['peers'] if p['name'] == 'Боря'], 20) is not None, 'A sees Боря')
    check(bool(until('A in B\'s panel', lambda: B.rect('together:person:0'), 20)), 'B\'s people list shows Аня')
    A.shot('5_people_a')
    B.shot('5_people_b')

    # ---------------------------------------------------------------- held and dragged, seen from B
    B.call(cmd='camera', pos=[32, -400, 160], ang=[15, 90])
    B.settle(6)
    A.call(cmd='brush', op='select', ids=[20])
    A.settle(4)
    check(until('B sees the hold', lambda: B.st()['held_by_others'].get('Аня'), 10) is not None, 'B sees what A holds')
    check(bool(until('label on B', lambda: B.rect('together:held:0'), 10)), '«занято: Аня» is drawn on the block in B')
    B.shot('6_held_label')
    A.call(cmd='camera', pos=[32, -400, 160], ang=[15, 90])
    A.settle(6)
    hd = until('handles', lambda: (A.call(cmd='ui').get('handles') or {}).get('tips'), 10)
    v = A.call(cmd='ui')['view_rect']
    # a tip the hand can reach: in the view and clear of the «Онлайн» panel over its right side
    online = A.rect('together:panel') or [v[2], v[1], v[2], v[3]]
    tip = next((t for t in hd if t and v[0] + 20 < t[0] < min(v[2], online[0]) - 140 and v[1] + 20 < t[1] < v[3] - 20), None) \
        or [t for t in hd if t][0]
    print(f'     drag from tip {tip} of {hd}, view {v}')
    A.inp({'move': tip}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [tip[0] + 120, tip[1]], 'frames': 12}}, {'wait': 4}, frames=3)
    mv = until('B sees the drag', lambda: B.st().get('moving'), 5)
    check(bool(mv), f'B gets A\'s drag while the mouse is down: {mv}')
    B.shot('7_ghost')
    n0 = A.accepted()
    A.inp({'release': 'left'}, frames=8)
    A.quiet(10)
    check(A.accepted() - n0 == 1, 'letting go is one change')
    check(until('ghost gone', lambda: not B.st().get('moving'), 5) is not None, 'the light copy goes when A lets go')
    check(bool(same(A, B)), 'same map after the drag')
    A.call(cmd='select', clear=True)
    A.settle(3)

    # ---------------------------------------------------------------- B's connection drops and comes back
    B.collab('drop')
    check(bool(until('banner', lambda: B.rect('together:banner'), 5)), 'B shows the lost-connection line')
    B.shot('8_lost')
    check(until('B back', lambda: B.st()['phase'] == 'live', 30) is not None, 'B gets back by itself')
    check(until('banner gone', lambda: not B.rect('together:banner'), 10) is not None, 'the line goes once the connection is back')

    # ---------------------------------------------------------------- B keeps a copy and leaves
    B.click('menu:Онлайн')
    B.click('together:leave')
    B.shot('9_leave')
    B.click('together:leave:copy')
    off = until('B off', lambda: (lambda s: s['phase'] == 'off' and s)(B.st()), 20)
    check(bool(off), 'B left')
    note = (room(B).get('copy_note') or '')
    copy = note.split(': ', 1)[1] if ': ' in note else ''
    check(copy and os.path.exists(copy), f'B\'s copy is on disk: {note}')
    if copy and os.path.exists(copy):
        check('"id" "20"' in open(copy, encoding='utf-8').read(), 'the copy has the block')
    check(until('B opened its copy', lambda: os.path.normcase(os.path.abspath(B.call(cmd='status').get('map') or '')) == os.path.normcase(os.path.abspath(copy)), 60) is not None if copy else False,
          'B now edits its copy')
    check(until('Боря gone from A', lambda: not [p for p in A.st()['peers'] if p['name'] == 'Боря'], 20) is not None, 'A sees Боря leave')

    # ---------------------------------------------------------------- A closes the window: asked, saved, ended
    A.inp('close_window', frames=6)
    check(room(A).get('dialog') == 'stop', f'closing asks about the room: {room(A).get("dialog")}')
    A.shot('10_close_ask')
    r = A.rect('together:stop:go')
    # the editor ends right after this click: no waiting on it for the frames to settle
    A.call(cmd='input', steps=[{'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}])
    gone = until('A exits', lambda: A.proc.poll() is not None, 120)
    check(gone is not None and A.proc.returncode == 0, f'A ended after the save (exit {A.proc.poll()})')
    srv = until('server gone', lambda: subprocess.run(['tasklist', '/FI', f'PID eq {pid}', '/NH'], capture_output=True, text=True).stdout.find(str(pid)) < 0, 30)
    check(srv is not None, 'the room\'s server ended with A')
    after = open(L.MAP, encoding='utf-8').read()
    check(after != ORIG and '"id" "20"' in after, 'the map file has the drag')
    # the host's log goes along with a bug report: the room's code is shown in the window only
    leaks = []
    for root, _, files in os.walk(L.W):
        for fn in files:
            if fn.endswith(('.log', '.err', '.json', '.txt')):
                try:
                    if code in open(os.path.join(root, fn), encoding='utf-8', errors='replace').read():
                        leaks.append(os.path.relpath(os.path.join(root, fn), L.W))
                except OSError:
                    pass
    check(not leaks, f'the room code is in no log or settings file: {leaks}')
finally:
    for e in (A, B):
        if e:
            e.kill()
L.finish('collab_ui')
