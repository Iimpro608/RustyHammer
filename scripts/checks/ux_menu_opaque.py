"""Menus stay opaque over faded panels, by real input at WF_SCALE (1.0 and 1.25): «Прозрачные панели» on, a block
picked so the side panel shows its card, the pointer away until the side panel fades; a right click in the view
next to the side panel opens the menu over the card; the pixels of the menu where it covers the card are the menu's
own fill, the card's text does not show through. Frames: menu_over_card.
usage: ux_menu_opaque.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW, WF_SCALE; a new small map)"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, until

e = Ed()
e.wait_loaded()
e.settle(20)
SCALE = float(os.environ.get('WF_SCALE', '1.0'))


def ui():
    return e.ui()


def rects():
    return ui().get('rects') or {}


e.call(cmd='settings', set={'fade_panels': True})
c = (e.call(cmd='status').get('camera') or {}).get('pos') or [0, 0, 0]
e.call(cmd='brush', op='box', lo=[c[0] + 300, c[1] - 64, 0], hi=[c[0] + 428, c[1] + 64, 128])
ids = e.call(cmd='brush', op='info').get('ids') or []
e.check(bool(ids), f'a block is made and picked ({ids})')
e.settle(10)
view, side = until(lambda: rects().get('view'), 5), rects().get('side')
e.check(bool(view and side), f'the view {view} and the side panel {side} are on screen')
# away from the side panel until it fades
e.inp({'move': [(view[0] + view[2]) / 2, (view[1] + view[3]) / 2]}, {'wait': 3}, frames=3)
faded = until(lambda: (ui().get('fade') or {}).get('side') == (ui().get('fade') or {}).get('faded'), 5)
e.check(bool(faded), f'the side panel faded ({ui().get("fade")})')
# a right click near the side panel: the menu opens leftwards over the view or rightwards over the card
at = [side[0] - 30, (view[1] + view[3]) / 2 - 120]
e.inp({'move': at}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=4)
time.sleep(0.6)
e.settle(10)
u = ui()
menu = (u.get('rects') or {}).get('ctx_menu')
fade = u.get('fade') or {}
e.check(bool(menu), f'the menu is open ({menu})')
e.check(fade.get('side') == 1, f'with a menu open the side panel is up, not half-seen under it ({fade})')
p = e.shot('menu_over_card')
print(p)
e.inp({'key': 'Escape'}, frames=4)
sys.exit(1 if e.done() else 0)
