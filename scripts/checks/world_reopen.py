"""The map's weather after a restart, driven by real input on a sandbox copy of Widows Field.

«Гроза» is picked in «Мир», the map is saved and the editor closed. A fresh editor opens the map: its sky, fog
and light are in the view at once, before «Мир» is opened. Opening «Мир» and leaving it changes neither the
picture nor the map. usage: world_reopen.py [scale]"""
import os, sys, time
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from worldlib import *

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'wr{int(scale * 10)}'
fresh_sandbox()
install_copy()
STORM_FOG = [58.0, 64.0, 72.0]
# a spot over the open field, looking a little up: sky, far trees and ground in one frame
SPOT = dict(pos=[-11264, -4608, 300], ang=[-8, 300])


def env_of(ed):
    e = ed.call(cmd='status')['env']
    return {k: e.get(k) for k in ('night', 'sky', 'fog', 'moon', 'ambient')}


def frame(ed, name):
    """The 3D view of a shot, as floats; the panel and the bars are cut off."""
    ed.call(cmd='camera', **SPOT)
    ed.settle(20)
    a = np.asarray(Image.open(ed.shot(name)).convert('RGB')).astype(float)
    h, w, _ = a.shape
    # the 3D view under the light bar and the startup notice, left of the right panel
    return a[int(h * 0.45):int(h * 0.92), int(w * 0.10):int(w * 0.62)]


ed = Ed(tag, EDIT, scale)
try:
    ed.wait_loaded()
    ed.click('tab:world', frames=10)
    ed.click('world:preset:storm', frames=12)
    ed.settle(10)
    # the card picture is taken from where the view stands at the save
    ed.call(cmd='camera', **SPOT)
    ed.settle(10)
    ed.key('s', ctrl=True, frames=20)
    t0 = time.time()
    while ed.call(cmd='status').get('unsaved') and time.time() - t0 < 30:
        time.sleep(0.3)
    check(not ed.call(cmd='status').get('unsaved'), 'Ctrl+S saved the storm')
    dark = frame(ed, 'storm_at_save').mean()
    storm = env_of(ed)
    check(storm['fog'] and storm['fog']['color'] == STORM_FOG, f'the storm is in the view before closing: {storm["fog"]}')
finally:
    ed.stop()

saved = open(EDIT, 'rb').read()
# a fresh start on the start screen, as a person starts the editor; the map from «Недавние»
ed = Ed(tag + 'b', '--start', scale)
try:
    t0 = time.time()
    while time.time() - t0 < 120 and not any(k.startswith('recent:') for k in ed.rects()):
        time.sleep(0.5)
    rec = ed.call(cmd='recent')
    k = next((i for i, r in enumerate(rec) if os.path.exists(r['path']) and os.path.samefile(r['path'], EDIT)), None)
    check(k is not None and ed.rect(f'recent:{k}') is not None, f'the start screen shows the map among recent ones: card {k}')
    ed.shot('start')
    # the card's picture is taken in the even editor light, so a night map is still recognisable
    card = None
    thumbs = [os.path.join(dp, f) for dp, _, fs in os.walk(W) if os.path.basename(dp) == 'map_thumbs' for f in fs if f.endswith('.png')]
    check(bool(thumbs), f'the saved map has a picture for the start screen: {len(thumbs)}')
    if thumbs:
        t = np.asarray(Image.open(max(thumbs, key=os.path.getmtime)).convert('RGB')).astype(float)
        card = t.mean()
    check(card is not None and card > dark * 1.5, f'the card picture of the storm map is in even light, lighter than the storm view: {card} / {dark:.1f}')
    ed.click(f'recent:{k}', frames=10)
    ed.wait_loaded()
    check(os.path.samefile(ed.call(cmd='recent')[0]['path'], EDIT), 'the recent card opened the saved map')
    ed.settle(20)
    st = ed.call(cmd='status')
    check(not st.get('unsaved'), 'the reopened map is not marked changed')
    cold = env_of(ed)
    check(cold['night'] and cold['sky'], f'on load the map\'s light and sky are in the view without opening «Мир»: night {cold["night"]}, sky {cold["sky"]}')
    check(bool(cold['fog']) and cold['fog']['color'] == STORM_FOG, f'on load the storm fog is in the view: {cold["fog"]}')
    a = frame(ed, 'cold')
    # the sky over the trees: the flat day look clears to an even 120 133 145, the storm sky is dark
    s = np.asarray(Image.open(f'{SHOTS}/{tag}b_cold.png').convert('RGB')).astype(float)
    h, w, _ = s.shape
    s = s[int(h * 0.06):int(h * 0.2), int(w * 0.35):int(w * 0.6)].reshape(-1, 3)
    m = s.mean(0)
    check(m.max() < 70, f'on load the sky is the map\'s dark storm sky, not the plain day colour: {m.round(1).tolist()}')

    ed.click('tab:world', frames=10)
    ed.settle(20)
    b = frame(ed, 'visit')
    check(env_of(ed) == cold, f'opening «Мир» changes nothing in the view settings: {env_of(ed)}')
    d = np.abs(a - b).mean()
    check(d < 3, f'opening «Мир» leaves the picture as it was: mean difference {d:.2f}')

    ed.click('seg:Вещи', frames=10)
    ed.settle(20)
    c = frame(ed, 'left')
    check(env_of(ed) == cold, f'leaving «Мир» changes nothing in the view settings: {env_of(ed)}')
    d = np.abs(a - c).mean()
    check(d < 3, f'leaving «Мир» leaves the picture as it was: mean difference {d:.2f}')
    st = ed.call(cmd='status')
    check(not st.get('unsaved') and st.get('undo', 0) == 0, f'the visit does not touch the map: unsaved {st.get("unsaved")}, undo {st.get("undo")}')
    copy = W + '/maps/after_visit.vmf'
    ed.call(cmd='save', path=copy)
    check(open(copy, 'rb').read() == saved, 'after the visit the map saves byte for byte as it was')
finally:
    ed.stop()
done()
