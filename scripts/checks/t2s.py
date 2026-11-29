"""A terrain record the generator outran (disp_edit, reason 'changed') shows in the brush problems in plain Russian,
offers no «применить» (it would only forget the record) and refuses stale_apply."""
import json, os, shutil, sys
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *

PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
snap = W + '/edit/.snapshot.json'
m = json.load(open(snap, encoding='utf-8'))
m['_stale'] = [dict(id='e77', op='disp_edit', total=1, label='рельеф', reason='changed', solid=None,
                    missing=[dict(hash='d41147b8c1c7d591', center=[-1792.0, 5376.0, -1524.0], size=[512.0, 512.0, 2152.0],
                                  target=[-1792.0, 5376.0, -1524.0], mats=['TOOLS/TOOLSNODRAW', 'WIDOWSFIELD/FIELD_G'], sides=6)])]
json.dump(m, open(snap, 'w', encoding='utf-8'), indent=1, ensure_ascii=False)
tag = sys.argv[1] if len(sys.argv) > 1 else 't2s'
e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    info = e.call(cmd='brush', op='info')
    ps = [p for p in info.get('problems', []) if p['key'] == 'e77']
    print(ps)
    check(len(ps) == 1 and 'рельеф не наложен' in ps[0]['text'] and not ps[0]['can_apply'], 'the stale terrain record is listed, without «применить»')
    r = e.call(cmd='brush', op='stale_apply', rec='e77', expect_error=True) if 'expect_error' in Ed.call.__code__.co_varnames else None
    if r is None:
        try:
            r = e.call(cmd='brush', op='stale_apply', rec='e77')
        except Exception as x:
            r = {'error': str(x)}
    check('error' in r or r.get('ok') is False, f'stale_apply refuses it: {r}')
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Проблемы'}, frames=4)
    e.inp({'key': 'Enter'}, frames=12)
    print(e.shot('problems'))
finally:
    e.stop()
for f in ('.snapshot.json',):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
