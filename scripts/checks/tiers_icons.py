"""«Добавить землю…» and «Небо…» icons at real size on the ground's card, beside its other buttons: for each variant
letter given the editor starts with an icon folder where the two icons are that variant, takes the ground and shoots
the card. usage: tiers_icons.py a b c   (variants <id>_<letter>.svg in ICON_VARIANTS or assets/icons; env TER_SB, TER_EXE, TER_PORT)"""
import os, shutil, sys

sys.path.insert(0, os.path.dirname(__file__))
from tierlib import *  # noqa: F401,F403

SRC = os.path.join(os.path.dirname(__file__), '..', '..', 'assets', 'icons')
IDS = ['act_ground_add', 'act_sky_pick']
VAR = os.environ.get('ICON_VARIANTS') or SRC
os.makedirs(SHOTS, exist_ok=True)
for letter in sys.argv[1:]:
    d = f'{W}/icons_{letter}'
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(SRC, d)
    for i in IDS:
        shutil.copy2(f'{VAR}/{i}_{letter}.svg', f'{d}/{i}.svg')
    maps = W + '/maps_icons'
    shutil.rmtree(maps, ignore_errors=True)
    e = Ed(f'tiers_icons_{letter}', extra_env={'WF_MAPS_DIR': maps, 'WF_ICONS': d, 'WF_WINDOW': '1280x800'}, args=('--start',))
    try:
        e.settle(5)
        e.call(cmd='new_map', name='значки', size='small', ground='grass', time='day', dir=maps, force=True)
        e.wait_loaded()
        e.settle(20)
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
        e.call(cmd='camera', pos=[0, -3600, 2600], ang=[40, 90])
        e.settle(10)
        take_ground(e, (0, -1000, 0))
        e.settle(10)
        print(letter, e.shot(f'icons_{letter}'))
    finally:
        e.stop()
