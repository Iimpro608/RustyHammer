"""Tabs and «Онлайн», by real input: an editor with a map of its own open joins a room on a headless server on
127.0.0.1. A click on the other map's tab is refused and the reason is said in words; the room's map stays.
«Онлайн» → «Отключиться…» → «Отключиться без копии»; then the same click opens the other map.

    WF_SANDBOX=<scratch> WF_COLLAB_EXE=<editor> python -I scripts/checks/tabs_room.py [scale]
"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as C  # noqa: E402

C.init('tabsroom')
C.write_map([C.box(-1024, -1024, -16, 1024, 1024, 0, C.WALL, 2), C.box(0, 0, 0, 64, 64, 64, C.WALL, 20)], '')
OWN = f'{C.W}/maps/own/own.vmf'
os.makedirs(os.path.dirname(OWN))
shutil.copy2(C.MAP, OWN)


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def tab_of(e, path):
    for i, t in enumerate(e.call(cmd='tabs', op='state')['tabs']):
        if same(t['path'], path):
            return i
    return None


srv = C.Server()
a = None
try:
    a = C.Ed('a', scale=float(sys.argv[1]) if len(sys.argv) > 1 else 1.0)
    C.until('a up', lambda: a.call(cmd='app', op='state') is not None, 120)
    a.call(cmd='app', op='dialog_result', kind='open', path=OWN)
    C.until('own map open', lambda: (lambda s: s.get('loaded') and same(s.get('file'), OWN))(a.call(cmd='status')), 120)
    s = a.join('A', srv.port)
    room_map = a.call(cmd='status').get('file')
    C.check(bool(s) and same(room_map, s['cache']) and not same(room_map, OWN), f'in the room on its map ({room_map}, cache {s and s.get("cache")})')
    i = tab_of(a, OWN)
    C.check(i is not None, f'the own map keeps its tab ({a.call(cmd="tabs", op="state")["tabs"]})')
    a.shot('in_room')
    j = tab_of(a, room_map)
    title = a.call(cmd='tabs', op='state')['tabs'][j]['title'] if j is not None else None
    mname = os.path.splitext(os.path.basename(C.MAP))[0]
    C.check(title == f'Комната: {mname}', f'the room\'s tab goes by the room\'s map, not its cache file ({title!r})')
    r = a.rect(f'tab:{j}')
    # about eight letters and the ellipsis at the least, at any scale
    C.check(bool(r) and r[2] - r[0] >= 100, f'the room\'s tab is wide enough to read ({r})')

    # a click on the own map's tab while in the room
    a.click(f'tab:{i}', frames=10)
    said = C.until('the refusal in words', lambda: (lambda t: t if t and 'вместе с другими' in t else None)((a.call(cmd='ui') or {}).get('toast')), 10)
    C.check(bool(said), f'switching tabs in a room is refused in words ({said})')
    a.shot('refused')
    time.sleep(1.5)
    st = a.call(cmd='status')
    C.check(same(st.get('file'), room_map), f'the room\'s map stays on screen ({st.get("file")})')
    C.check(a.st()['phase'] == 'live', f'still in the room ({a.st()["phase"]})')

    # out of the room by the menu
    a.click('menu:Онлайн', frames=8)
    a.click('together:leave', frames=8)
    a.shot('leave_question')
    a.click('together:leave:plain', frames=10)
    C.check(bool(C.until('out of the room', lambda: str(a.st()['phase']).lower() == 'off', 30)), f'out of the room ({a.st()["phase"]})')
    a.shot('left')
    i = tab_of(a, OWN)
    C.check(i is not None, 'the own map\'s tab is still there after leaving')
    a.click(f'tab:{i}', frames=10)
    st = C.until('the own map on screen', lambda: (lambda s: s if s.get('loaded') and same(s.get('file'), OWN) else None)(a.call(cmd='status')), 120)
    C.check(bool(st), f'after leaving the room the same click opens the own map ({a.call(cmd="status").get("file")})')
    a.shot('own_again')
except Exception as ex:
    C.check(False, f'run broke: {ex!r}')
finally:
    if a:
        a.kill()
    srv.stop()
C.finish('tabsroom')
