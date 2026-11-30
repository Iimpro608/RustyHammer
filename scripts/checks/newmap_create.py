"""«Новая карта» through input: start screen button, the card (name typed, size, ground, time), «Создать»; the
map opens in the plain mode with ground squares, sky shell, sun, fog, shadows and a spawn on the ground, and is in
the recent list. Usage: newmap_create.py [scale]"""
import os, re, shutil, sys

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmc{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
for f in ('settings.json',):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
shutil.rmtree(W + '/lad', ignore_errors=True)
install_copy()
ed = Ed(tag, scale=scale)
try:
    ed.settle(10)
    check(ed.rect('start:new') is not None, 'start screen has «Новая карта…»')
    ed.click('start:new', frames=6)
    check(ed.app().get('new_map') is True, 'the card is up')
    check(all(ed.rect(f'newmap:{k}') for k in ('name', 'size:small', 'size:large', 'ground:dirt', 'time:night', 'create', 'cancel')), 'card has name, sizes, grounds, times, buttons')
    print(ed.shot('card'))
    # replace the default name: select all, then type
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Тёмный лес'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:ground:dirt')
    ed.click('newmap:time:night')
    print(ed.shot('filled'))
    ed.click('newmap:create', frames=6)
    s = ed.wait_loaded()
    a = ed.app()
    print(ed.shot('opened'))
    path = a.get('map') or ''
    check(path.replace('\\', '/').endswith('temnyy_les/temnyy_les.vmf'), f'opened the new file: {path}')
    check(path.replace('\\', '/').startswith(MAPS), 'made inside the sandbox maps folder')
    check(a.get('mode') == 'plain', f'plain-map mode: {a.get("mode")}')
    check(any(r['path'] == path and r['exists'] for r in a['recent']), 'in the recent list')
    check(os.path.exists(os.path.join(os.path.dirname(path), 'temnyy_les.rhproj')), 'project file beside the map')
    t = open(path, encoding='utf-8').read()
    check(t.count('dispinfo') == 64, f'64 ground squares: {t.count("dispinfo")}')
    check(t.count('TOOLS/TOOLSSKYBOX') == 30, 'sky shell: five sky slabs')
    check('"skyname" "sky_borealis01"' in t, 'night sky')
    check('NATURE/BLENDDIRTDIRT001A' in t, 'dirt ground')
    for c in ('info_player_start', 'light_environment', 'env_fog_controller', 'shadow_control'):
        check(f'"classname" "{c}"' in t, c)
    print('status', {k: s.get(k) for k in ('loaded', 'entities', 'brushes', 'points')})
finally:
    ed.stop()
finish()
