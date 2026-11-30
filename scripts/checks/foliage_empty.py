"""«Растения» when nothing fits: an install with no game content (--gmod on an empty folder), so the map, the
catalogue and the standard models all come up empty. Each set tile is grey; one line under the tiles names them, says why and
offers «Выбрать в каталоге», which opens the catalogue on the first empty set's kind.
Usage: foliage_empty.py [scale]. Own sandbox scratchpad/sbempty, exe from WF_EXE (default lighttarget)."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sbempty'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfempty.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'empty{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(W, ignore_errors=True)
GMOD = W + '/nogame/GarrysMod'
os.makedirs(GMOD + '/garrysmod/addons', exist_ok=True)
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale, args=('--start', '--gmod', GMOD))

try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Pusto'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    ed.key('Escape')
    # the catalogue of an empty install ends quickly, ready or failed
    t0 = time.time()
    while time.time() - t0 < 300 and not (ed.call(cmd='status').get('catalog') or {}).get('ready'):
        time.sleep(2)
    time.sleep(3)
    presets = ed.call(cmd='status')['foliage']['presets']
    print([(p['key'], len(p['models'])) for p in presets], (ed.call(cmd='status').get('catalog') or {}))
    check(all(not p['models'] for p in presets), 'with no game content every set is empty')
    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=6)
    ed.settle(10)
    check(bool(ed.rect('foliage:find')), 'the empty sets have a reason line and «Выбрать в каталоге»')
    print(ed.shot('empty_card'))
    ed.click('foliage:find', frames=8)
    print(ed.shot('empty_find'))
finally:
    ed.stop()
finish()
