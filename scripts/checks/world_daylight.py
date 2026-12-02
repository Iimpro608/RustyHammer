"""«Править при свете / Как в игре» on a dark map, driven by real input on a sandbox copy of Widows Field.

The map opens with its night in the flat view and offers the game light once; «Править при свете» lights it
evenly, the choice survives a restart and never touches the map; «Как в игре» shows it in the game light; from
«Как в игре (быстро)» the switch goes back to the flat view. usage: world_daylight.py [scale]"""
import json, os, sys, time
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import worldlib
from worldlib import *

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'wd{int(scale * 10)}'
SETTINGS = W + '/settings.json'
CAM = dict(pos=[-13350, -420, 260], ang=[25, 45])


def keep_settings(sc):
    """The sandbox settings with the scale set, keeping what the editor saved (the switch lives there)."""
    s = json.load(open(SETTINGS, encoding='utf-8')) if os.path.exists(SETTINGS) else {}
    s.update({'ui_scale': sc, 'tour_done': True, 'simple': False})
    json.dump(s, open(SETTINGS, 'w', encoding='utf-8'))


worldlib.settings = keep_settings
fresh_sandbox()
install_copy()
if os.path.exists(SETTINGS):
    os.remove(SETTINGS)
orig = open(EDIT, 'rb').read()


def saved_settings():
    return json.load(open(SETTINGS, encoding='utf-8')) if os.path.exists(SETTINGS) else {}


def night(ed):
    return ed.call(cmd='status')['env'].get('night')


def frame(ed, name):
    ed.call(cmd='camera', **CAM)
    ed.settle(20)
    # the game light lays its roof cover and buffer in the background: compare finished pictures
    t0 = time.time()
    while (ed.call(cmd='status').get('light') or {}).get('busy') and time.time() - t0 < 60:
        time.sleep(0.3)
    ed.settle(20)
    rs = ed.rects()
    a = np.asarray(Image.open(ed.shot(name)).convert('RGB')).astype(float)
    h, w, _ = a.shape
    # the 3D view under the bars, left of the right panel, without the panels that float over it: they keep
    # their colour in any light and only water the ratio down
    keep = np.zeros((h, w), bool)
    keep[int(h * 0.45):int(h * 0.92), int(w * 0.10):int(w * 0.62)] = True
    for k, r in rs.items():
        if k == 'keys:panel' or k.startswith('daylight:'):
            keep[max(0, int(r[1])):int(r[3]) + 1, max(0, int(r[0])):int(r[2]) + 1] = False
    return a[keep].mean()


def side(ed, k):
    """Clicks half k (0 — «Править при свете», 1 — «Как в игре») of the switch."""
    r = ed.rect('daylight:switch')
    x = r[0] + (r[2] - r[0]) * (0.25 if k == 0 else 0.75)
    ed.inp({'move': [x, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)
    ed.settle(10)


def until(pred, timeout=10):
    t0 = time.time()
    while not pred() and time.time() - t0 < timeout:
        time.sleep(0.2)
    return pred()


ed = Ed(tag, EDIT, scale)
try:
    ed.wait_loaded()
    ed.settle(20)
    check(ed.rect('daylight:switch') is not None, 'the switch is in the corner of the 3D view')
    check(night(ed) and (ed.call(cmd='status').get('light') or {}).get('mode') == 'Ровный свет', 'the map opens with its night, in the flat view')
    check(ed.rect('daylight:offer_yes') is not None, 'a map with its own weather offers the game light once')
    dark = frame(ed, 'dark')
    side(ed, 0)
    check(until(lambda: not night(ed)), '«Править при свете» turns the night off')
    lit_ = frame(ed, 'even')
    # the flat view's night is only a tint, about 1.42 times darker than even light on this view; a night
    # left on stays near 1.0
    check(lit_ > dark * 1.3, f'the view gets lighter: {dark:.1f} -> {lit_:.1f}')
    check(ed.rect('daylight:offer_yes') is None, 'the offer is not shown in even light')
    check(until(lambda: saved_settings().get('daylight') is True), f'the choice is kept in the settings: {saved_settings().get("daylight")}')
    st = ed.call(cmd='status')
    check(not st.get('unsaved') and st.get('undo', 0) == 0, f'the map is not touched: unsaved {st.get("unsaved")}, undo {st.get("undo")}')
    check(saved_bytes(ed, 'daylight.vmf') == orig, 'the map saves byte for byte as it was')
finally:
    ed.stop()

ed = Ed(tag + 'b', EDIT, scale)
try:
    ed.wait_loaded()
    ed.settle(20)
    check(not night(ed), 'after a restart the map opens in even light, as chosen')
    check(ed.rect('daylight:offer_yes') is None and ed.rect('daylight:hint_ok') is None, 'no note in even light')
    again = frame(ed, 'even_restart')
    check(abs(again - lit_) < 3, f'the same even picture after the restart: {lit_:.1f} / {again:.1f}')
    side(ed, 1)
    check(until(lambda: night(ed) and (ed.call(cmd='status').get('light') or {}).get('mode') == 'Как в игре (быстро)'), '«Как в игре» shows the map in the game light')
    back = frame(ed, 'game')
    check(back < lit_ / 1.4, f'the night is back, darker than even light: {back:.1f} against {lit_:.1f}')
    check(until(lambda: saved_settings().get('daylight') is False), 'the settings say «Как в игре» again')
    # from the fast game light the switch brings the flat even view
    ed.key('4')
    r = ed.rect('light:mode')
    ed.inp({'move': [r[0] + (r[2] - r[0]) * 0.5, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)
    check(until(lambda: (ed.call(cmd='status').get('light') or {}).get('mode') == 'Как в игре (быстро)'), 'the fast game light is on')
    side(ed, 0)
    check(until(lambda: (ed.call(cmd='status').get('light') or {}).get('mode') == 'Ровный свет' and not night(ed)), 'from the game light «Править при свете» goes back to the even flat view')
    frame(ed, 'even_from_fast')
    st = ed.call(cmd='status')
    check(not st.get('unsaved') and st.get('undo', 0) == 0, 'the map is still not touched')
    check(saved_bytes(ed, 'daylight_b.vmf') == orig, 'the map still saves byte for byte as it was')
finally:
    ed.stop()
done()
