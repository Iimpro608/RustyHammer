"""A fresh «Новая карта» of every size shows nothing in «Проблемы»: Alt+P by input, the window's count is 0 and the
list is looked at. Its own sun, fog and shadow stand high in the sky box and act on the whole map; they are not
«далеко за краем карты».
Usage: newmap_noproblems.py [scale]. Exits nonzero on any failure."""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmnp{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
install_copy()
e = Ed(tag, scale=scale)
try:
    e.settle(10)
    for size in ('small', 'medium', 'large'):
        if e.app().get('map'):
            e.call(cmd='app', op='close', force=True)
            e.settle(4)
        e.call(cmd='new_map', name=f'пусто {size}', size=size, ground='grass', time='day', dir=MAPS, force=True)
        e.wait_loaded()
        t0 = time.time()
        while time.time() - t0 < 8 and e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
        while time.time() - t0 < 14 and e.ui().get('help'):
            e.key('Escape', frames=6)
        v = e.ui()['view_rect']
        mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        e.inp({'move': mid}, {'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=10)
        t0 = time.time()
        while time.time() - t0 < 10 and not (e.ui().get('windows') or {}).get('problems'):
            e.settle(4)
        e.settle(20)
        ui = e.ui()
        check((ui.get('windows') or {}).get('problems'), f'{size}: «Проблемы» opened by Alt+P')
        # the window's scan runs a few frames after it opens; the port's own scan is the same one, done now
        r = e.call(cmd='problems')
        kinds = [(p.get('kind'), p.get('detail')) for p in (r.get('items') or [])]
        check(r.get('total') == 0, f'{size}: «Проблемы» is empty on a new map: {r.get("total")} {kinds}')
        e.settle(10)
        check(e.ui().get('problems') == 0, f'{size}: the window counts none: {e.ui().get("problems")}')
        print(e.shot(f'{size}'))
        e.inp({'move': mid}, {'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=6)

    # a thing that really is past the sealed box is still reported, and only it
    vmf = e.app()['map'].replace('\\', '/')
    e.call(cmd='app', op='close', force=True)
    e.settle(4)
    t = open(vmf, encoding='utf-8', newline='').read()
    lost = 'entity\r\n{\r\n\t"id" "990001"\r\n\t"classname" "prop_static"\r\n\t"model" "models/props_junk/wood_crate001a.mdl"\r\n\t"origin" "0 0 30000"\r\n}\r\n'
    i = t.index('cameras\r\n')
    open(vmf, 'w', encoding='utf-8', newline='').write(t[:i] + lost + t[i:])
    e.call(cmd='app', op='open', path=vmf, force=True)
    e.wait_loaded()
    e.settle(10)
    r = e.call(cmd='problems')
    kinds = [(p.get('kind'), p.get('detail')) for p in (r.get('items') or [])]
    check(kinds == [('outside', '0 0 30000')], f'a crate above the sky is the one problem: {kinds}')
finally:
    e.stop()

print('all ok' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
