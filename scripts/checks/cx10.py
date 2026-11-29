"""Review #10: headless, map searches and the problem scan work instead of killing the editor; commands that need
the window are refused with a reason. Runs on its own port and sandbox (sb9) so it can go beside other checks."""
import os, shutil, sys
sys.path.insert(0, os.path.dirname(__file__))
import sb8lib as L

base = L.W + '/base'
L.W = L.SB + '/sb9'
L.PORT = 27736
L.EXE = L.W + '/bin/wfqa9.exe'
shutil.rmtree(L.W, ignore_errors=True)
os.makedirs(L.W + '/bin')
shutil.copy2(sys.argv[1] if len(sys.argv) > 1 else L.BUILT, L.EXE)
os.makedirs(L.W + '/edit')
for n in ['rp_widowsfield_a1.vmf', '.snapshot.vmf']:
    shutil.copy2(base + '/rp_widowsfield_a1.gen.vmf', L.W + '/edit/' + n)
open(L.W + '/edit/.snapshot.json', 'w').write('{"_solids": {}, "_stale": []}')

e = L.Ed('cx10', extra_env={'WF_EDIT_BASE': base}, args=['--headless'])
try:
    # Review #28: asked before the map (and so the catalogue) has loaded
    for c, kw in [('catalog', {'query': 'barrel'}), ('favorite', {'model': 'models/x.mdl', 'on': True})]:
        try:
            e.call(cmd=c, **kw)
            print(f'{c} before load: answered (already loaded)')
        except RuntimeError as x:
            print(f'{c} before load: {x}')
    L.check(e.proc.poll() is None, 'catalogue requests before the load do not kill the editor')
    e.wait_loaded()
    m = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']
    r = e.call(cmd='where', model=m)
    L.check(r.get('count', len(r.get('ids', []) or [])) or r, f'where works headless: {str(r)[:120]}')
    r = e.call(cmd='problems')
    L.check(isinstance(r, dict), f'problems works headless: {str(r)[:120]}')
    for c, kw in [('input', {'steps': [{'key': 'Escape'}]}), ('ui', {}), ('explain', {'at': [10, 10]})]:
        try:
            e.call(cmd=c, **kw)
            L.check(False, f'{c} refused headless')
        except RuntimeError as x:
            L.check('no window' in str(x), f'{c} refused headless: {x}')
    L.check(e.proc.poll() is None and e.call(cmd='status'), 'still running after all of it')
finally:
    e.stop()
print('ALL OK' if not L.FAILS else f'{len(L.FAILS)} FAILS: {L.FAILS}')
