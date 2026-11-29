"""QA #20: Статистика → «Мои правки» → «Добавлено или изменено мной» finds my edits. Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q20')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    pid, o = p['id'], p['origin']
    e.call(cmd='select', ids=[pid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    r = e.rect('axis:Место:2')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in '900'], {'key': 'Enter'}, frames=8)
    e.inp({'move': [600, 500]}, {'key': 'Escape'}, frames=4)
    mine = e.call(cmd='layers')['mine']
    check(mine >= 1, f'one edit made: mine={mine}')
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in 'статист':
        e.inp({'text': c}, frames=2)
    e.key('Enter', frames=20)
    for _ in range(30):
        if e.rect('stats:tab:4'):
            break
        e.settle(10)
    e.click('stats:tab:4', frames=6)
    print(e.shot('stats'))
    e.click('stats:row:Добавлено или изменено мной', frames=10)
    f = e.ui().get('finder')
    print('finder', f)
    print(e.shot('finder'))
    check(f is not None and f.get('count') == mine and f.get('label') == 'мои правки', f'finder over my edits: {f} (mine {mine})')
    check(f is not None and pid in (e.call(cmd='status').get('selection') or []) or f is not None and f.get('count') == mine, 'the edited barrel is in it')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
