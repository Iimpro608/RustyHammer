"""The by-points tool icons at real size beside their neighbours: for each variant letter given, the editor starts
with an icon folder where the by-points icons (water, flat, fence, road) are that variant, opens the «Земля» group and
shoots it. usage: shape_icons.py a b c   (variants assets/icons/<id>_<letter>.svg)"""
import os, shutil, sys

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbshape')
os.environ.setdefault('TER_PORT', os.environ.get('SHAPE_PORT', '27893'))
os.environ.setdefault('TER_EXE', SB + '/shapetarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

SRC = os.path.join(os.path.dirname(__file__), '..', '..', 'assets', 'icons')
IDS = ['tool_water_points', 'tool_flat_points', 'tool_fence_points', 'tool_road_points']
os.makedirs(SHOTS, exist_ok=True)
for letter in sys.argv[1:]:
    d = f'{W}/icons_{letter}'
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(SRC, d)
    for i in IDS:
        v = f'{SRC}/{i}_{letter}.svg'
        if os.path.exists(v):
            shutil.copy2(v, f'{d}/{i}.svg')
    maps = W + '/maps_icons'
    shutil.rmtree(maps, ignore_errors=True)
    e = Ed(f'shape_icons_{letter}', extra_env={'WF_MAPS_DIR': maps, 'WF_ICONS': d}, args=('--start',))
    try:
        e.settle(5)
        e.call(cmd='new_map', name='значки', size='small', ground='grass', time='day', dir=maps, force=True)
        e.wait_loaded()
        e.settle(20)
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
        e.click('tool:Земля', frames=10)
        e.settle(10)
        if e.rect('group:more:ground'):
            e.click('group:more:ground', frames=10)
        print(letter, e.shot(f'icons_{letter}'))
        e.click('tool:Строить', frames=10)
        e.settle(10)
        if e.rect('group:more:build'):
            e.click('group:more:build', frames=10)
        print(letter, e.shot(f'icons_build_{letter}'))
    finally:
        e.stop()
