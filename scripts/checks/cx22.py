"""review #22: «забыть» on a stale brush record is an undoable step and counts as unsaved. Real input:
Alt+P → «забыть», Ctrl+Z, Ctrl+Y, close the window → asked about unsaved changes."""
import json, os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

snap = W + '/edit/.snapshot.json'
j = json.load(open(snap, encoding='utf-8'))
j['_stale'] = [{
    'id': 'e1', 'op': 'move_structure', 'label': 'проверочная постройка', 'total': 1,
    'missing': [{'hash': 'deadbeef', 'center': [-8000, 12000, 700], 'size': [64, 64, 64], 'target': [-7872, 12000, 700]}],
    'transform': {'r': [[1, 0, 0], [0, 1, 0], [0, 0, 1]], 't': [128, 0, 0]},
}]
json.dump(j, open(snap, 'w', encoding='utf-8'))

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx22')
MARK = 'stale:forget:e1'


def state():
    st = e.call(cmd='status')
    return st.get('unsaved'), e.call(cmd='brush', op='info').get('forget')


def keys(k):
    e.inp({'move': [600, 300]}, {'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    check(state() == (False, []), f'start: clean, nothing to forget {state()}')
    e.inp({'move': [600, 300]}, {'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=10)
    for _ in range(20):
        if e.rect(MARK):
            break
        e.settle(5)
    print(e.shot('problems'))
    check(e.rect(MARK) is not None, 'the stale record has a «забыть» button')
    e.click(MARK, frames=10)
    check(state() == (True, ['e1:deadbeef']), f'«забыть»: unsaved, queued {state()}')
    h = e.call(cmd='history')
    print('history:', str(h)[:200])
    check(e.rect(MARK) is None, 'the row is gone while queued')
    keys('z')
    check(state() == (False, []), f'Ctrl+Z: back to clean, nothing queued {state()}')
    e.settle(6)
    check(e.rect(MARK) is not None, 'Ctrl+Z: the row is back')
    keys('y')
    check(state() == (True, ['e1:deadbeef']), f'Ctrl+Y: queued again {state()}')
    e.call(cmd='input', steps=['close_window'])
    e.settle(10)
    for _ in range(20):
        if e.rect('exit:discard'):
            break
        e.settle(5)
    print(e.shot('close'))
    check(e.rect('exit:discard') is not None, 'closing asks about the unsaved forget')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
