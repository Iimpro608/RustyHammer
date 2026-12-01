"""«Строить»: the card shows only the current kind's rows, with that kind's own values, through real input.

On a new map, kinds are picked by their switch on the card (A -> B -> A): a wall's height and thickness set
by their chips stay the wall's while a tower gets its own and back; stairs keep their width over a fence.
Each time the rows on the card are exactly the kind's: its own rows are there, the other kinds' are not.
Then a wall is drawn, the wall's height chip changed, the drawn wall picked in «Править» (its values come
to the card), and «Стена» picked again: the card shows the wall kind's values, not the picked part's.

usage: ux_build_kinds.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

e = Ed()
e.wait_loaded()
new_map(e, 'kinds')
e.settle(20)

OWN = {
    'Стена': ['build:height', 'build:thick', 'build:sink', 'build:crenel', 'build:plinth'],
    'Башня': ['build:height', 'build:thick', 'build:sink', 'build:crenel', 'build:plinth', 'build:tower:', 'build:tower_floor', 'build:tower_deck'],
    'Арка': ['build:height', 'build:thick', 'build:sink', 'build:crenel', 'build:plinth', 'build:arch_pier'],
    'Лестница': ['build:rise', 'build:stair_w'],
    'Ограда': ['build:fence:', 'build:fence_h'],
    'Клин': ['build:ramp_rise', 'build:ramp_w'],
    'Фундамент': ['build:found_h'],
}
ALL = sorted({m for v in OWN.values() for m in v})


def tap(name, frames=6):
    r = until(lambda: e.mark(name), 4)
    if e.check(r is not None, f'{name} is on the screen'):
        e.click(centre(r), frames=frames)
    return r is not None


def has(rects, m):
    return any(k == m or (m.endswith(':') and k.startswith(m)) or k.startswith(m + ':') for k in rects)


def rows(kind):
    e.settle(4)
    rects = e.ui().get('rects', {})
    own = OWN[kind]
    miss = [m for m in own if not has(rects, m)]
    extra = [m for m in ALL if m not in own and has(rects, m)]
    e.check(not miss and not extra, f'{kind}: exactly its rows on the card (missing {miss}, others shown {extra})')


def card():
    i = e.call(cmd='house', op='info')
    return i['card'] | {'kind': i['kind'], 'thick': i['thick'], 'height': i['height'], 'sink': i['sink']}


def pick(kind):
    tap(f'seg:{kind}')
    e.check(until(lambda: e.ui().get('build_kind') is not None and card()['kind'] == KIND[kind], 3), f'{kind} is the kind now ({card()["kind"]})')


KIND = {'Стена': 'Wall', 'Башня': 'Tower', 'Арка': 'Arch', 'Лестница': 'Stairs', 'Ограда': 'Fence', 'Клин': 'Ramp', 'Фундамент': 'Found', 'Править': 'Edit'}

if e.mark('tool:Стена') is None:
    tap('group:build')
tap('tool:Стена', frames=8)
pick('Стена')
tap('build:height:176')
tap('build:thick:16')
c = card()
e.check(c['height'] == 176 and c['thick'] == 16, f'Стена: the chips set height {c["height"]} and thickness {c["thick"]} (176, 16)')
rows('Стена')
e.shot('wall')

pick('Башня')
c = card()
e.check(c['height'] != 176 or c['thick'] != 16, f'Башня: its own values, not the wall\'s ({c["height"]}, {c["thick"]})')
rows('Башня')
tap('build:height:256')
e.check(card()['height'] == 256, f'Башня: its height chip sets 256 ({card()["height"]})')
e.shot('tower')

pick('Стена')
c = card()
e.check(c['height'] == 176 and c['thick'] == 16, f'Стена again: its own height {c["height"]} and thickness {c["thick"]} (176, 16)')
rows('Стена')
pick('Башня')
e.check(card()['height'] == 256, f'Башня again: its own height {card()["height"]} (256)')

# «на этаж» is one storey: the wall's height (176), not the tower's 256 shown just before
pick('Лестница')
rows('Лестница')
rects = e.ui().get('rects', {})
e.check('build:rise:176' in rects and 'build:rise:256' not in rects, f'Лестница after Башня: «на этаж» is the wall’s 176, not 256 ({sorted(k for k in rects if k.startswith("build:rise:"))})')
tap('build:rise:176')
e.check(card()['rise'] == 176, f'Лестница: «на этаж» sets the rise to 176 ({card()["rise"]})')
pick('Башня')
pick('Клин')
rects = e.ui().get('rects', {})
e.check('build:ramp_rise:176' in rects and 'build:ramp_rise:256' not in rects, f'Клин after Башня: «на этаж» is the wall’s 176 ({sorted(k for k in rects if k.startswith("build:ramp_rise:"))})')
pick('Лестница')
tap('build:stair_w:64')
pick('Ограда')
rows('Ограда')
e.shot('fence')
pick('Лестница')
e.check(card()['stair_w'] == 64, f'Лестница again: width {card()["stair_w"]} (64)')
for k in ('Арка', 'Клин', 'Фундамент'):
    pick(k)
    rows(k)
    e.shot(k)

# a drawn wall picked in «Править» does not leave its values to the wall kind
pick('Стена')
e.call(cmd='camera', pos=[0, -500, 420], ang=[40, 90])
e.settle(20)
v = e.ui()['view_rect']
mid = centre(v)
n0 = len(e.call(cmd='house', op='info')['parts'])
e.drag([mid[0] - 160, mid[1] + 40], [mid[0] + 160, mid[1] + 40], frames=16)
e.settle(10)
n1 = len(e.call(cmd='house', op='info')['parts'])
e.check(n1 > n0, f'a wall is drawn ({n0} -> {n1} parts)')
tap('build:height:256')
e.check(card()['height'] == 256, 'Стена: the chip now sets 256')
pick('Править')
e.click([mid[0], mid[1] + 30], frames=8)
i = e.call(cmd='house', op='info')
picked = i.get('sel')
e.check(picked is not None and abs(i['height'] - 176) < 1, f'«Править»: the drawn wall is picked, its height {i["height"]} on the card (176)')
e.shot('edit')
pick('Стена')
c = card()
e.check(c['height'] == 256 and c['thick'] == 16, f'Стена after «Править»: its own height {c["height"]} and thickness {c["thick"]} (256, 16)')
rows('Стена')
pick('Башня')
e.check(card()['height'] == 256, f'Башня after «Править»: {card()["height"]} (256)')
sys.exit(1 if e.done() else 0)
