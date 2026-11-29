"""«Убрать рельеф» on the generator's own ground, through real input: the face is picked with «Грани», the terrain
taken off with the card button and saved. The save must record it (no «не сохраняются» warning, a replace_solid held
to the generator's terrain), replaying the record on the generator's map must give the saved file byte for byte,
and Ctrl+Z + save must drop the record again.
usage: python t3r.py <tag>   (the patched Python copies in scratchpad/py)"""
import json, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *

tag = sys.argv[1] if len(sys.argv) > 1 else 't3r'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{W}/pristine/{f}', f'{W}/edit/{f}')
os.makedirs(W + '/base', exist_ok=True)
shutil.copy2(f'{W}/pristine/rp_widowsfield_a1.vmf', W + '/base/rp_widowsfield_a1.gen.vmf')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, 'rb').read()
X, Y = -1280, 5376                   # middle of the generator patch at [-1536, 5120] .. [-1024, 5632]
m = re.search(rb'"startposition" "\[-1536(?:\.0+)? 5120(?:\.0+)? ', orig)
T = int(re.findall(rb'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"', orig[:m.start()])[-1])

sys.path.insert(0, SB + '/py')
os.environ.update({'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out', 'WF_EDIT_BASE': W + '/base', 'WF_OWNER_EDITS': W + '/owner_edits.json'})
sys.path.insert(1, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import owner_edits as OE


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            shot = None
            if (e.ui().get('rects') or {}).get('report:ok'):
                shot = e.shot('report')
                e.click('report:ok')
            return open(VMF, 'rb').read(), shot
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def edits():
    p = W + '/owner_edits.json'
    return json.load(open(p, encoding='utf-8'))['edits'] if os.path.exists(p) else []


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Грани'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui().get('tool') == 'Faces', f'«Грани» from Ctrl+K: {e.ui().get("tool")}')
    e.call(cmd='camera', pos=[X, Y, 1300], ang=[89, 90])
    e.settle(16)
    e.inp({'move': [cx, cy]}, {'wait': 2}, {'click': 'left'}, frames=8)
    r = e.call(cmd='disp', op='info')
    print('picked:', r)
    check(r['faces'] and r['faces'][0][0] == T and r.get('displaced') == 1, f'the generator terrain face of {T} is picked')
    print(e.shot('picked'))
    check(e.rect('disp:remove') is not None, '«Убрать рельеф» is on the card')
    e.click('disp:remove', frames=12)
    t1, rep = save(e)
    print('save report shot:', rep)
    check(b'dispinfo' not in t1[t1.index(f'"id" "{T}"'.encode()):t1.index(b'\n\t}\n', t1.index(f'"id" "{T}"'.encode()))], 'the brush has no terrain in the saved file')
    ed = edits()
    print('records:', [(x['op'], bool(x.get('disp_base'))) for x in ed])
    check([x['op'] for x in ed] == ['replace_solid'] and ed[0].get('disp_base'), 'recorded: one replace_solid held to the generator terrain')
    new, rr = OE.apply_text(orig.decode('utf-8'), ed)
    check(not rr['stale'] and new.encode('utf-8') == t1, 'the record on the generator map gives the saved file byte for byte')
    e.call(cmd='camera', pos=[X + 700, Y, 520], ang=[18, 180])
    e.settle(20)
    print(e.shot('low'))
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    t2, _ = save(e)
    check(t2 == orig and edits() == [], f'Ctrl+Z + save: the file is the generator\'s and the record is gone ({[x["op"] for x in edits()]})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
