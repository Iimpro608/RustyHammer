"""QA #10: undo back to the saved state clears «не сохранено» and the «Моё» mark; redo brings both back. Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q10')


def state(pid):
    st = e.call(cmd='status')
    mine = e.call(cmd='layers')['mine']
    return st.get('unsaved'), mine


def org(i):
    return e.call(cmd='list', expr=f'id={i}')['entities'][0]['origin']


try:
    e.wait_loaded()
    e.settle(20)
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    pid, o = p['id'], p['origin']
    e.call(cmd='select', ids=[pid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    if e.ui().get('tour'):
        e.key('Escape')
    u0, m0 = state(pid)
    check(not u0, f'fresh map saved: unsaved={u0}, mine={m0}')
    r = e.rect('axis:Место:2') or [1515.0, 248.5, 1583.0, 273.5]
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '9'}, {'text': '0'}, {'text': '0'}, {'key': 'Enter'}, frames=8)
    e.inp({'key': 'Escape'}, frames=4)
    u1, m1 = state(pid)
    check(u1 and m1 == m0 + 1 and abs(org(pid)[2] - 900) < 0.01, f'after the edit: unsaved={u1}, mine {m0}->{m1}, z={org(pid)[2]}')
    # Ctrl+Z over the 3D view
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    u2, m2 = state(pid)
    print(e.shot('undone'))
    check(abs(org(pid)[2] - o[2]) < 0.01, f'undone: z={org(pid)[2]}')
    check(not u2, f'undo to the saved state: unsaved={u2}')
    check(m2 == m0, f'undo to the saved state: mine {m2} (was {m0})')
    top = [k for k in e.ui()['rects'] if k.startswith('top:')]
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    u3, m3 = state(pid)
    check(u3 and m3 == m0 + 1, f'redo: unsaved={u3}, mine={m3}')
    # save, then edit and undo back to that save
    e.call(cmd='save')
    e.settle(10)
    u4, m4 = state(pid)
    check(not u4 and m4 == m0 + 1, f'saved: unsaved={u4}, mine={m4} (stays mine: changed this session)')
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    u5, m5 = state(pid)
    check(u5 and m5 == m0, f'undo past the save: unsaved={u5}, mine={m5}')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    u6, m6 = state(pid)
    check(not u6 and m6 == m0 + 1, f'redo to the saved state: unsaved={u6}, mine={m6}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
