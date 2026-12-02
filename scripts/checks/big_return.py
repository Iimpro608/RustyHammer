"""The large catalogue comes back after a thing taken from it is placed, at the same place, until «Закрыть».

Through real input on a small map of its own:
- the large catalogue opened and scrolled down; a click on a tile closes it and puts the model in hand;
- a click on the ground places it, and the large catalogue is back at the same tiles;
- another tile, placed: back again;
- a tile taken and placing given up with Esc: back again;
- «не возвращать» ticked: the note says so, and a placed tile leaves it closed; the tick is kept in the settings;
- «Закрыть» closes it for good.

usage: big_return.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

e = Ed()
e.wait_loaded()
e.settle(20)
new_map(e, 'bigret')
e.settle(30)
e.call(cmd='settings', set={'simple': False, 'big_stay_closed': False})
e.call(cmd='camera', pos=[0, -700, 600], ang=[45, 90])
e.settle(10)
vr = e.ui()['view_rect']


def rects():
    return e.ui().get('rects') or {}


def big():
    return e.ui().get('big_catalog') is True


def tiles():
    """Indices of the large tiles on screen."""
    r = rects()
    return sorted(int(k[4:]) for k, v in r.items() if k.startswith('big:') and k[4:].isdigit() and v[1] >= vr[1] and v[3] <= vr[3])


def nents():
    return e.call(cmd='status')['counts']['point_entities']


def take(k=None):
    ts = tiles()
    k = ts[len(ts) // 2] if k is None else k
    e.click(centre(rects()[f'big:{k}']), frames=8)
    e.settle(6)
    return k


def place(at):
    n = nents()
    e.inp({'move': at}, {'wait': 8}, {'click': 'left'}, {'wait': 6}, frames=8)
    until(lambda: nents() > n, 5)
    return nents() - n


# ---------------------------------------------------------------- open it and scroll down
def open_big():
    """The panel's «Вещи» tab, then its button of the large catalogue; that button's rect."""
    b = until(lambda: rects().get('browser:big'), 3)
    if b is None:
        t = rects().get('tab:Вещи') or next((v for k, v in rects().items() if 'Вещи' in k), None)
        if t:
            e.click(centre(t), frames=6)
        b = until(lambda: rects().get('browser:big'), 10)
    if b:
        e.click(centre(b), frames=8)
    return b


e.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
b = open_big()
e.check(b is not None, 'the button of the large catalogue')
e.check(until(big, 5), 'the large catalogue is open')
until(lambda: len(tiles()) > 4, 20)
area = rects().get('big:area')
e.inp({'move': centre(area)}, *[{'wheel': -4.0} for _ in range(8)], {'wait': 6}, frames=6)
e.settle(10)
first = tiles()
e.check(first and first[0] > 0, f'scrolled down to further tiles ({first[:6]})')
note = e.mark('big:note')
e.check(note is not None, 'a line says what a click on a tile will do')
e.shot('big_scrolled')

# ---------------------------------------------------------------- pick, place, back
k = take()
e.check(not big() and e.ui().get('big_back') is True and 'Place' in str(e.ui().get('tool')), f'a click on a tile closes it and the model is in hand ({e.ui().get("tool")})')
got = place([vr[0] + (vr[2] - vr[0]) * 0.45, vr[1] + (vr[3] - vr[1]) * 0.6])
e.check(got == 1, f'a click on the ground places it ({got})')
e.check(until(big, 5), 'the large catalogue is back after placing')
e.settle(8)
again = tiles()
e.check(again and abs(again[0] - first[0]) <= 1, f'at the same tiles ({first[:4]} -> {again[:4]})')
e.shot('big_back')

k2 = take(again[-1] if again else None)
got = place([vr[0] + (vr[2] - vr[0]) * 0.55, vr[1] + (vr[3] - vr[1]) * 0.6])
e.check(got == 1 and until(big, 5), f'another tile placed, back again ({k} then {k2})')

# ---------------------------------------------------------------- placing given up
take()
e.check(not big(), 'taken again: closed for placing')
e.inp({'move': centre(vr)}, {'wait': 3}, {'key': 'Escape'}, frames=8)
e.check(until(big, 5), 'Esc gives placing up and it is back')
e.check(tiles() and abs(tiles()[0] - first[0]) <= 1, 'still at the same tiles')

# ---------------------------------------------------------------- «не возвращать»
st = rects().get('big:stay')
if e.check(st is not None, 'the switch «не возвращать» is on show'):
    e.click(centre(st), frames=6)
    e.check(e.call(cmd='settings')['settings'].get('big_stay_closed') is True, 'it is ticked and kept in the settings')
    e.shot('big_stay')
    take()
    got = place([vr[0] + (vr[2] - vr[0]) * 0.35, vr[1] + (vr[3] - vr[1]) * 0.65])
    time.sleep(0.5)
    e.check(got == 1 and not big() and not e.ui().get('big_back'), f'with it ticked the catalogue stays closed after placing ({got})')
    e.call(cmd='settings', set={'big_stay_closed': False})

# ---------------------------------------------------------------- «Закрыть»
e.inp({'key': 'Escape'}, frames=6)
b = open_big()
c = until(lambda: rects().get('big:close'), 5)
if e.check(c is not None, '«Закрыть» is there'):
    e.click(centre(c), frames=8)
    time.sleep(0.5)
    e.check(not big() and not e.ui().get('big_back'), '«Закрыть» closes it and it does not come back')

sys.exit(1 if e.done() else 0)
