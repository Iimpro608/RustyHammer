"""«Править при свете / Как в игре» on a dark map, driven by real input on a sandbox copy of Widows Field.

The map opens dark with a one-time note; «Править при свете» lights it evenly, the choice survives a restart
and never touches the map; «Как в игре» brings the night back; from «Как в игре (быстро)» the switch goes
back to the flat view. usage: world_daylight.py [scale]"""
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
    a = np.asarray(Image.open(ed.shot(name)).convert('RGB')).astype(float)
    h, w, _ = a.shape
    # the 3D view under the bars, left of the right panel
    return a[int(h * 0.45):int(h * 0.92), int(w * 0.10):int(w * 0.62)].mean()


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
    check(night(ed), 'the map opens as in the game (night on)')
    check(ed.rect('daylight:hint_ok') is not None, 'a dark map shows the note about even light once')
    dark = frame(ed, 'dark')
    side(ed, 0)
    check(until(lambda: not night(ed)), '«Править при свете» turns the night off')
    lit_ = frame(ed, 'even')
    check(lit_ > dark * 1.4, f'the view gets lighter: {dark:.1f} -> {lit_:.1f}')
    check(ed.rect('daylight:hint_ok') is None, 'the note goes away once the switch is used')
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
    check(ed.rect('daylight:hint_ok') is None, 'the note is not shown again')
    again = frame(ed, 'even_restart')
    check(abs(again - lit_) < 3, f'the same even picture after the restart: {lit_:.1f} / {again:.1f}')
    side(ed, 1)
    check(until(lambda: night(ed)), '«Как в игре» brings the night back')
    back = frame(ed, 'dark_again')
    check(abs(back - dark) < 3, f'the same dark picture as on the first open: {dark:.1f} / {back:.1f}')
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
