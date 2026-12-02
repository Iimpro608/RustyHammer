"""«Что можно ускорить на этой карте» by real input: a sandbox map with something for every tool, then a clean one.

The busy map has a world crate standing on a func_detail slab (a hidden face and a small block), a door in a
doorway with no portal and three small lamps with no fade distance. The action rows at the top of the panel carry
each count; a click on the doors row runs the door search and brings that section into view; after the portals
are placed the count goes. On a map with only walls there is nothing to count.

usage: python opt_summary.py [scale]"""
import json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'sum{int(scale * 10)}'
A.W = A.SB + '/sbsummary'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfsummary.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
LAMP = 'models/props_c17/light_cagelight01_off.mdl'
B = 'BRICK/BRICKWALL001A'


def room(extra_world=(), ents=''):
    w = [((-16, -16, -16), (1040, 1040, 0)), ((-16, -16, 256), (1040, 1040, 272)), ((-16, -16, 0), (0, 1040, 256)), ((1024, -16, 0), (1040, 1040, 256)),
         ((0, -16, 0), (1024, 0, 256)), ((0, 1024, 0), (1024, 1040, 256))] + list(extra_world)
    world = ''.join(A.box(*lo, *hi, B, 1001 + i) for i, (lo, hi) in enumerate(w))
    return ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
            'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + world + '}\n'
            'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 200 8"\n\t"angles" "0 0 0"\n}\n'
            'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 600"\n\t"origin" "300 300 200"\n}\n' + ents)


def write(name, text):
    d = f'{A.MAPS}/{name}'
    os.makedirs(d)
    open(f'{d}/{name}.vmf', 'w', encoding='utf-8', newline='\r\n').write(text)
    json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/{name}.rhproj', 'w'), indent=1)
    return f'{d}/{name}.vmf'


# a dividing wall x 512..528 with a doorway y 400..464, 112 high, and its sliding door
walls = [((512, 0, 0), (528, 400, 256)), ((512, 464, 0), (528, 1024, 256)), ((512, 400, 112), (528, 464, 256)), ((200, 600, 16), (264, 664, 80))]
ents = ('entity\n{\n\t"id" "200"\n\t"classname" "func_door"\n\t"movedir" "0 90 0"\n\t"speed" "100"\n\t"spawnflags" "256"\n' + A.box(518, 402, 0, 522, 462, 110, 'WOOD/WOODWALL009A', 2001) + '}\n'
        'entity\n{\n\t"id" "210"\n\t"classname" "func_detail"\n' + A.box(150, 550, 0, 314, 714, 16, B, 2101) + '}\n')
for k in range(3):
    ents += f'entity\n{{\n\t"id" "{300 + k}"\n\t"classname" "prop_static"\n\t"model" "{LAMP}"\n\t"origin" "{700 + 40 * k} 300 0"\n\t"angles" "0 0 0"\n}}\n'
busy = write('busy', room(walls, ents))
clean = write('clean', room())


def summary(e, want_rev=True, timeout=60):
    """The list once it has been counted for the map as it is now."""
    t0 = time.time()
    while time.time() - t0 < timeout:
        s = e.call(cmd='opt', op='summary')
        if s['counts'] and not s['busy'] and (not want_rev or s['rev'] == s['now']):
            return s
        time.sleep(0.3)
    return s


e = A.Ed(tag, args=[busy], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    check(e.call(cmd='ui').get('work_mode') == 'opt', 'Alt+7 → «Оптимизация»')
    s = summary(e)
    print('  summary:', json.dumps(s, ensure_ascii=False))
    c = s['counts'] or {}
    check(c.get('hidden', 0) >= 1 and c.get('detail', 0) >= 1 and c.get('portals') == 1 and c.get('fade') == 3, f'every tool has its count: {c}')
    check(set(s['rows']) >= {'hidden', 'detail', 'portal', 'fade'}, f'one row each: {s["rows"]}')
    e.settle(8)
    # the counts sit on the action rows at the top of the panel, «Невидимые грани · 14»
    check(all(e.rect(f'opt:do:opt.{k}') is not None for k in ('hidden', 'detail', 'portal', 'fade')), 'the rows with the counts are at the top of the panel')
    check(True, 'shot ' + e.shot('1_list'))
    e.click('opt:do:opt.portal', frames=10)
    p = e.call(cmd='opt', op='portal')
    # the panel scrolls there smoothly
    t0 = time.time()
    while time.time() - t0 < 3:
        r, side = e.rect('opt:portal:scan'), e.rect('opt:tools')
        if r and side and side[1] - 2 <= r[1] <= side[3]:
            break
        e.settle(4)
    check(p['scanned'] and p['count'] == 1, 'the doors row ran the door search')
    check(bool(r and side and side[1] - 2 <= r[1] <= side[3]), f'and brought «Порталы в дверях» into view: {r} in {side}')
    e.settle(6)
    check(True, 'shot ' + e.shot('2_portals'))
    e.call(cmd='opt', op='portal_apply')
    time.sleep(2.5)
    s = summary(e)
    check('portal' not in s['rows'] and s['counts']['portals'] == 0, f'after the portals the row is gone: {s["rows"]}')
finally:
    e.stop()

e = A.Ed(tag + 'b', args=[clean], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    s = summary(e)
    check(s['rows'] == [], f'a clean map: nothing to speed up ({s["counts"]})')
    e.settle(6)
    check(e.rect('opt:do:opt.portal') is not None, 'the rows stay, each saying there is nothing to do')
    check(True, 'shot ' + e.shot('3_clean'))
finally:
    e.stop()
if not A.FAILS:
    shutil.rmtree(A.W + '/maps', ignore_errors=True)
A.finish()
