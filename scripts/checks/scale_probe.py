"""What the walker can reach on the sandbox's map: tool tiles, things by class, the new report fields."""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False})
e.settle(6)
u = e.ui()
print('keys', sorted(u.keys()))
print('window_size', u.get('window_size'), 'zoom', u.get('zoom'), 'view', u.get('view_rect'))
print('areas', json.dumps(u.get('areas'), ensure_ascii=False))
print('hit', u.get('hit'))
print('offscreen', (u.get('texts') or {}).get('offscreen'))
print('tiles', [k for k in u['rects'] if k.startswith('mode:tool:')])
print('marks', len(u['rects']), sorted(u['rects']))
for q in ['light', 'trigger', 'func_door', 'func_button', 'func_', 'prop_physics', 'prop_static', 'info_player', 'water', 'road', 'env_']:
    try:
        r = e.call(cmd='list', query=q, limit=5)
        print('list', q, r.get('count'), [(x.get('id'), x.get('class'), x.get('name')) for x in r['entities'][:5]])
    except Exception as ex:
        print('list', q, 'ERR', ex)
for c in [dict(cmd='shape', op='info'), dict(cmd='brush', op='info'), dict(cmd='app', op='state')]:
    print(c, json.dumps(e.try_call(**c), ensure_ascii=False)[:600])
