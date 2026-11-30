"""No Garry's Mod on the machine (WF_GMOD empty, as without Steam): the start screen and the 3D view of a new map
say «Игра Garry's Mod не найдена — материалы и модели не видны» with «Найти…». «Найти…» is clicked by input; the
system folder dialog is replaced by WF_PICK_DRY, which only notes what was asked, and its answer comes back through
`project pick_result`, as the dialog returns it. A folder without the game is refused and the line stays; the inner
garrysmod folder of the real game is taken as the game, the map is read again with the game's materials, the line
goes, and after a restart the start screen has no line either (the choice is remembered). The game folder is only read.
Usage: newmap_nogame.py [scale]. Exits nonzero on any failure."""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmng{int(scale * 10)}'
GMOD = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
for f in ('settings.json', 'prefs.json', 'gmod.txt'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
open(W + '/settings.json', 'w').write('{"tour_done": true}')
os.makedirs(W + '/lad/RustyHammer', exist_ok=True)
open(W + '/lad/RustyHammer/help_seen', 'w').write('1')
install_copy()
ENV = {'WF_GMOD': '', 'WF_PICK_DRY': '1'}


def until(f, timeout):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(0.3)
    return None


def inside(a, b):
    return a[0] >= b[0] - 1 and a[1] >= b[1] - 1 and a[2] <= b[2] + 1 and a[3] <= b[3] + 1


def apart(a, b):
    return a[3] <= b[1] or b[3] <= a[1] or a[2] <= b[0] or b[2] <= a[0]


def asked(e):
    return e.call(cmd='project', op='asked')['asked']


def layout(e, when):
    rs = e.rects()
    bar, find = rs.get('nogame:start'), rs.get('nogame:start:find')
    check(find is not None and inside(find, bar), f'{when}: «Найти…» sits in the line: {find} in {bar}')
    for k in ('start:open', 'start:new', 'start:lessons', 'start:wf'):
        if k in rs or k != 'start:wf':
            check(rs.get(k) is not None and apart(rs[k], bar), f'{when}: «{k}» is not covered by the line: {rs.get(k)}')
    low = max((rs[k][3] for k in ('start:open', 'start:new', 'start:lessons', 'start:wf') if k in rs), default=0)
    check(rs.get('start:about') is not None and low + 20 <= rs['start:about'][1], f'{when}: the buttons end above the version line: {low} / {rs.get("start:about")}')


e = Ed(tag, extra_env=ENV, scale=scale)
try:
    bar = until(lambda: e.rect('nogame:start'), 60)
    check(bar is not None, 'start screen: the line about the missing game is there')
    print(e.shot('start'))
    layout(e, 'start')

    e.click('nogame:start:find', frames=6)
    check(asked(e) == ['gmod'], f'start screen: «Найти…» opens the folder picker for the game: {asked(e)}')

    os.makedirs(W + '/nogame', exist_ok=True)
    ok, r = e.try_call(cmd='project', op='pick_result', what='gmod', path=W + '/nogame')
    check(not ok and 'GarrysMod' in str(r), f'start screen: a folder without the game is refused with what to choose: {r}')
    e.settle(6)
    check(e.rect('nogame:start') is not None, 'start screen: a folder without the game is refused and the line stays')
    print(e.shot('start_wrong'))
    layout(e, 'start, refused')

    e.click('start:new', frames=6)
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    e.settle(10)
    view = until(lambda: e.rect('nogame:view'), 20)
    check(view is not None, 'new map: the line is over the 3D view')
    print(e.shot('view'))
    p = e.call(cmd='project', op='get')
    check(p['game_found'] is False, f'new map: no game: {p["game_abs"]}')
    e.click('nogame:find', frames=6)
    check(asked(e) == ['gmod', 'gmod'], f'3D view: «Найти…» opens the same picker: {asked(e)}')

    e.call(cmd='project', op='pick_result', what='gmod', path=GMOD + '/garrysmod')
    gone = until(lambda: e.rect('nogame:view') is None and e.call(cmd='status').get('loaded'), 180)
    e.wait_loaded()
    e.settle(10)
    p = e.call(cmd='project', op='get')
    check(gone and p['game_found'] and not p['content_changed'], f'3D view: the game is taken, the map read again with it and the line gone: {p["game_abs"]} changed={p["content_changed"]}')
    check(os.path.normcase(os.path.normpath(p['game_abs'] or '')) == os.path.normcase(os.path.normpath(GMOD)), f'the inner garrysmod folder counts as the game: {p["game_abs"]}')
    print(e.shot('found'))
finally:
    e.stop()

e = Ed(tag + 'b', extra_env=ENV, scale=scale)
try:
    until(lambda: e.rect('start:new'), 60)
    e.settle(10)
    check(e.rect('nogame:start') is None, 'after a restart the start screen knows the game')
    print(e.shot('restart'))
finally:
    e.stop()
check(open(W + '/gmod.txt').read().strip().replace('\\', '/').rstrip('/') == GMOD, 'the choice is remembered beside the settings')
finish()
