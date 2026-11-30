"""The t-junction budget in the «Строить» card, on the sandbox copy of Widows Field from h_cost.py: its BSP
stands in for the last build, so the card reads ≈64 959 of 65 536 in use. A room, then a door and a roof,
must raise the estimate by their expected cost and turn the line into a warning; undo brings it back.
The limits window's primindices row carries the same estimate.
usage: h_seams.py   (run h_cost.py first)"""
import os, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

CD = W + '/cost'
E = env()
out = E['WF_OUT_DIR']
shutil.rmtree(out, ignore_errors=True)
os.makedirs(out)
shutil.copyfile(CD + '/wf_base.bsp', out + '/rp_wf_edit.bsp')
MAP = CD + '/wf_seams.vmf'
shutil.copyfile(CD + '/wf_base.vmf', MAP)
install_copy()
ed = Ed('hseams', args=(MAP,))


def card():
    i = ed.house(op='info')
    return i['seams'], i['seams_line']


def wait_est(pred, what):
    for _ in range(40):
        s, line = card()
        if s is not None and pred(s):
            return s, line
        time.sleep(0.5)
    return card()


try:
    ed.wait_loaded(timeout=900)
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    s0, l0 = wait_est(lambda s: True, 'start')
    check(s0 is not None and abs(s0 - 64959) < 1, f'card starts from the last build: {s0} «{l0}»')
    ed.house(op='slab', kind='found', a=[-13152, -384], b=[-12512, 0], h=16)
    ed.house(op='room', a=[-13120, -352], b=[-12800, -32])
    s1, l1 = wait_est(lambda s: s > s0, 'room')
    check(s1 - s0 == 6 * 6, f'room: 4 walls and 2 slabs at 6 each: +{s1 - s0}')
    w = next(p for p in ed.house(op='info')['parts'] if p['kind'] == 'wall' and p['a'][1] == p['b'][1] == -352)
    ed.house(op='opening', ent=w['ent'], u=100, kind='door')
    ed.house(op='roof', at=[-12960, -192], kind='gable', by=40, w=16, floor=True)
    s2, l2 = wait_est(lambda s: s > s1, 'door+roof')
    check(s2 - s1 == 1 + 40, f'door and roof: +{s2 - s1}; «{l2}»')
    check('ещё ~' in (l2 or '') or 'не поместятся' in (l2 or ''), f'the line names what still fits: «{l2}»')
    ed.shot('1_card')
    lm = ed.call(cmd='limits', refresh=True)
    row = next(r for r in lm['limits'] if r['id'] == 'primindices')
    print('   limits row:', {k: row.get(k) for k in ('last_build', 'estimate', 'level')})
    check(row.get('estimate') is not None and abs(row['estimate'] - s2) < 1, f"limits row estimates the same: {row.get('estimate')}")
    for _ in range(4):
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    s3, _ = wait_est(lambda s: s <= s0 + 1, 'undo')
    check(abs(s3 - s0) < 1, f'undo brings the estimate back: {s3}')
    # rooms with roofs in a row until the estimate would pass the limit: the next part is refused
    refused = None
    for k in range(30):
        x0 = -13120 + k * 288
        try:
            ed.house(op='room', a=[x0, -1600], b=[x0 + 256, -1344])
            ed.house(op='roof', at=[x0 + 128, -1472], kind='gable', by=40, w=16, floor=True)
        except Exception as e:
            refused = str(e)
            break
    s4, l4 = card()
    print('   refused after', k, 'rooms:', refused, s4)
    check(refused is not None and 'швов' in refused, f'a part past the limit is refused with the reason: {refused}')
    check(s4 is not None and s4 <= 65536, f'the estimate stays within the limit: {s4}')
    check('не поместятся' in (l4 or '') or 'ещё ~' in (l4 or ''), f'the card says so: «{l4}»')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
