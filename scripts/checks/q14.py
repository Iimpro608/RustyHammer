"""Review #14: a 0.05-unit move is recorded in the owner edits on save, not swallowed by a 0.1 tolerance. Real input."""
import json, os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q14')


def recorded(origin_text):
    try:
        j = json.load(open(W + '/owner_edits.json', encoding='utf-8'))
    except OSError:
        return []
    return [x for x in j.get('edits', []) if ['origin', origin_text] in (x.get('entity') or {}).get('kv', [])]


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
    z = round(o[2] + 0.05, 2)
    r = e.rect('axis:Место:2')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in f'{z}'], {'key': 'Enter'}, frames=8)
    now = e.call(cmd='list', expr=f'id={pid}')['entities'][0]['origin'][2]
    check(abs(now - z) < 0.005, f'moved by 0.05: z {o[2]} -> {now}')
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(120):
        st = e.call(cmd='status')
        if not st.get('unsaved') and not st.get('job'):
            break
        e.settle(10)
    print(e.shot('saved'))
    rec = recorded(f'{o[0]:g} {o[1]:g} {z:g}')
    print('records:', rec[:3])
    check(len(rec) > 0, f'the 0.05 move of {pid} is in owner_edits.json')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
