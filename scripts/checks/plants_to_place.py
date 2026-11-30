"""«Растения» is left for good when «Поставить» is chosen: with «Лес» in the brush, «Поставить» → search «бочка»
→ the first thumbnail → one click on the ground puts exactly one barrel down and leaves the brush as it was.
Usage: plants_to_place.py [scale]. Shares the sandbox of foliage_newmap.py (scratchpad/sbfol)."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sbfol'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wffol.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'p2p{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(nmlib.MAPS, ignore_errors=True)
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def st():
    return ed.call(cmd='status')


def ents():
    return ed.call(cmd='list', limit=20000).get('entities', [])


def wait(cond, limit=60, step=0.5):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def view_mid(dx=0.0, dy=0.0):
    v = ed.ui()['view_rect']
    return [(v[0] + v[2]) / 2 + dx, (v[1] + v[3]) / 2 + dy]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -1400, 500], ang=[22, 90])
    wait(lambda: (st().get('catalog') or {}).get('ready'), 900, 2)
    time.sleep(3)

    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=6)
    ed.click('foliage:preset:forest', frames=4)
    brush = list(st()['foliage']['brush']['models'])
    check(brush and st()['foliage']['brush']['on'], f'«Лес» in the brush: {len(brush)} models')

    ed.click('tool:Поставить', frames=8)
    check(not st()['foliage']['brush']['on'], '«Поставить» leaves «Растения»')
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'text': 'бочка'}, frames=6)
    time.sleep(2)
    ed.settle(6)
    ed.click('model:0', frames=10)
    s = st()
    check(not s['foliage']['brush']['on'], 'a catalogue click with «Поставить» does not turn the brush back on')
    check(s['foliage']['brush']['models'] == brush, f'the brush is unchanged: {len(s["foliage"]["brush"]["models"])} models, was {len(brush)}')
    print(ed.shot('place_picked'))
    n0 = len(ents())
    wait(lambda: ed.ui().get('ghost') is not False, 5)
    time.sleep(1.5)
    ed.click_at(*view_mid(0, 150), frames=10)
    wait(lambda: len(ents()) > n0, 8)
    time.sleep(1)
    added = len(ents()) - n0
    check(added == 1, f'one click on the ground puts exactly one thing down: {added}')
    print(ed.shot('place_clicked'))
finally:
    ed.stop()
finish()
