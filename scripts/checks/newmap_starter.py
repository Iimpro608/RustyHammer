"""«С чего начать» on a new map, through input: the five tiles show over the empty map and are off the screen
under the modal «Новая карта» card (a click where a tile stood does nothing); each opens its tool
(«Рельеф», drawing water, «Растения», «Строить» on a room, the «Мир» window); the tiles step aside
while a tool works, come back after Esc, go for the session with «Убрать», and do not show once the map has a
thing of its own. Usage: newmap_starter.py [scale]"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmst{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
install_copy()

KEYS = ['terrain', 'water', 'forest', 'house', 'sky']


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def back(e):
    # leave whatever the tile opened: Esc, the move tool, nothing selected
    e.key('Escape', frames=4)
    e.call(cmd='water', op='draw', on=False)
    e.call(cmd='tool', name='move')
    e.call(cmd='select', clear=True)
    e.settle(8)


def shown(e):
    return all(e.rect(f'starter:{k}') for k in KEYS)


e = Ed(tag, scale=scale)
try:
    e.settle(5)
    e.call(cmd='new_map', name='начало', size='small', time='dusk', dir=MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    e.wait_rect('starter:terrain')
    check(shown(e), 'five tiles over the empty map')
    print(e.shot('tiles'))

    # «Файл → Новая карта…» over the empty map: the card is modal, the tiles are off the screen under it and a
    # click where a tile stood neither opens its tool nor closes the card
    tile = e.rect('starter:terrain')
    tool0 = e.ui().get('tool')
    e.click('menu:Файл', frames=6)
    e.click('file:new', frames=8)
    e.wait_rect('newmap:name')
    e.settle(4)
    check(e.app().get('new_map') is True, '«Файл → Новая карта…» opens the card')
    left = [k for k in e.rects() if k.startswith('starter:')]
    check(not left, f'no tiles under the «Новая карта» card: {left}')
    print(e.shot('modal'))
    e.click_at((tile[0] + tile[2]) / 2, (tile[1] + tile[3]) / 2, frames=8)
    check(e.ui().get('tool') == tool0 and e.app().get('new_map') is True, f'a click where «Слепить рельеф» stood does nothing: tool {e.ui().get("tool")}, card {e.app().get("new_map")}')
    e.key('Escape', frames=8)
    check(not e.app().get('new_map'), 'Esc closes the card')
    e.wait_rect('starter:terrain')
    check(shown(e), 'tiles back once the card is closed')

    e.click('starter:terrain', frames=8)
    check(e.ui().get('tool') == 'Terrain', f'«Слепить рельеф» opens the terrain brush: {e.ui().get("tool")}')
    check(not e.rect('starter:terrain'), 'tiles step aside while the brush is out')
    print(e.shot('terrain'))
    back(e)
    check(shown(e), 'tiles back after Esc')

    e.click('starter:water', frames=8)
    w = e.call(cmd='water', op='info')
    check(w.get('drawing') is True, f'«Налить воду» starts drawing water: {w.get("drawing")}')
    print(e.shot('water'))
    back(e)

    e.click('starter:forest', frames=8)
    check(e.ui().get('tool') == 'Foliage', f'«Посадить лес» opens «Растения»: {e.ui().get("tool")}')
    print(e.shot('forest'))
    back(e)

    e.click('starter:house', frames=8)
    check(e.ui().get('tool') == 'Build', f'«Построить дом» opens «Строить»: {e.ui().get("tool")}')
    print(e.shot('house'))
    back(e)

    e.click('starter:sky', frames=10)
    w = e.call(cmd='world', op='info')
    check(w.get('open') is True, f'«Настроить небо и туман» opens «Мир»: {w.get("open")}')
    # «Сумерки» of the new map is the «Мир» weather of that name: sun 8° up, its fog colour
    fog = next(p for p in w['parts'] if p['class'] == 'env_fog_controller')['keys']
    check(round(w['moon']['height']) == 8 and fog.get('fogcolor') == '70 55 65', f'dusk is the «Мир» dusk: {w["moon"]} {fog.get("fogcolor")}')
    check(not e.rect('starter:terrain'), 'tiles step aside while «Мир» is open')
    print(e.shot('sky'))
    e.call(cmd='run', name='view.world')
    back(e)
    check(not e.call(cmd='world', op='info').get('open'), '«Мир» closed again')

    e.call(cmd='bounds', show=True)
    e.settle(6)
    check(not e.rect('starter:terrain'), 'tiles step aside while «Границы мира» is open')
    e.call(cmd='bounds', show=False)
    e.settle(6)

    # a thing of its own: the tiles are done
    check(shown(e), 'tiles there before anything is placed')
    e.call(cmd='place', model='models/props_junk/wood_crate001a.mdl', pos=[256, 256, 0])
    e.settle(10)
    check(not e.rect('starter:terrain'), 'no tiles once the map has a thing')
    e.key('Escape', frames=4)
    e.call(cmd='undo')
    e.call(cmd='select', clear=True)
    e.settle(10)
    check(shown(e), 'back after undo')
    e.click('starter:close', frames=8)
    check(not e.rect('starter:terrain'), '«Убрать» puts them away')
finally:
    e.stop()
finish()
