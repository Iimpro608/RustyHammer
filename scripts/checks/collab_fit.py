"""«Править вместе» at 1280×800, UI scale 1.0: no text runs out of its box and no two lines lie over each other in
the menu, «Начать общую правку», «Подключиться», the «Общая правка» panel of the host, «Закончить общую правку»,
and the line at the top once the room's server is gone. One editor, its room's server on 127.0.0.1; all opened
by clicks.

    python -I scripts/checks/collab_fit.py          (WF_COLLAB_EXE: the editor to test)
"""
import os, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, box, check, until  # noqa: E402

os.environ['WF_WINDOW'] = '1280x800'
L.CONTROL = range(42180, 42190)
L.SERVE = range(42190, 42200)
L.init('sbtogether/fit', 'room')
L.write_map([box(-1024, -1024, -16, 1024, 1024, 0, 'CONCRETE/CONCRETEFLOOR001A', 2)],
            'entity\n{\n\t"id" "1100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-600 -600 8"\n}\n')
A = None
seen = []


def look(where):
    A.settle(4)
    time.sleep(0.2)
    t = A.call(cmd='ui').get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    A.shot(where)
    seen.append(where)
    check(not cut and not over, f'{where}: {t.get("texts", 0)} texts, none cut, none over another {[c["text"] for c in cut][:4]} {[(o["a"], o["b"]) for o in over][:3]}')


try:
    A = Ed('a')
    until('A up', lambda: A.call(cmd='app', op='state') is not None, 120)
    A.call(cmd='open', path=L.MAP, force=True)
    until('A map', lambda: A.call(cmd='status').get('loaded'), 120)
    A.settle(6)
    A.click('menu:Править вместе')
    look('menu')
    A.click('together:join')
    look('join_window')
    A.click('together:join:cancel')
    A.click('menu:Править вместе')
    A.click('together:start')
    look('start_window')
    A.click('together:start:go')
    h = until('hosting', lambda: (lambda s: s['phase'] == 'live' and (s.get('room') or {}).get('hosting') and s)(A.st()), 90)
    check(bool(h), 'the room is up')
    until('addresses', lambda: (A.st().get('room') or {}).get('addrs'), 30)
    look('panel_host')
    A.click('together:panel:stop')
    look('stop_window')
    A.click('together:stop:cancel')
    pid = (A.st().get('room') or {}).get('hosting', {}).get('pid')
    if pid:
        os.kill(pid, 9)
    if check(until('the copy offered', lambda: A.rect('together:banner:copy'), 30) is not None, 'with its server gone the line at the top offers the copy'):
        look('banner_server_gone')
finally:
    if A:
        A.kill()
L.finish('sbtogether/fit')
