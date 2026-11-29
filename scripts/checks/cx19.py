"""Review #19: a thing moved and saved is still «моё» after the editor is closed and opened again (the owner edits
hold a record for it). Real input: card field, Ctrl+S, window close, restart."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *


def start(tag):
    e = Ed(tag)
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    return e


def mine(e):
    return e.call(cmd='layers')['mine']


e = start('cx19a')
try:
    m0 = mine(e)
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    pid, o = p['id'], p['origin']
    e.call(cmd='select', ids=[pid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    r = e.rect('axis:Место:2')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in str(round(o[2] + 32))], {'key': 'Enter'}, frames=8)
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(120):
        st = e.call(cmd='status')
        if not st.get('unsaved') and not st.get('job'):
            break
        e.settle(10)
    m1 = mine(e)
    check(not st.get('unsaved') and m1 == m0 + 1, f'saved, mine {m0} -> {m1}')
    e.call(cmd='input', steps=['close_window'])
    try:
        e.proc.wait(30)
    except Exception:
        pass
finally:
    e.stop()

e = start('cx19b')
try:
    m2 = mine(e)
    check(m2 == m1, f'reopened: mine {m2} (was {m1} before closing)')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
