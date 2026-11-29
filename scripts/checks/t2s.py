"""A terrain record the generator outran (disp_edit, reason 'changed'): listed in the brush problems in plain Russian;
«применить всё равно сюда» asks first, «Отмена» changes nothing, «Наложить» lays the stored shape over the
generator's ground in one undo step and drops the old record; Ctrl+Z gives the file back byte for byte."""
import json, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
sys.path.insert(0, SB + '/py')
import owner_edits as OE
import terrain_h as T

PRI = W + '/pristine'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
orig = open(VMF, encoding='utf-8').read()

# the record: one terrain brush whose stored shape stands 40 units over what the generator makes now
HASH = 'd41147b8c1c7d591'
LIFT = 40.0
blk = None
for name, raw in OE.split_top(orig):
    if name != 'world':
        continue
    for a, b in OE.solid_spans(raw):
        lines = raw[a:b].splitlines()
        sb, _ = OE.parse_block(lines, 0)
        if any(x.sub('dispinfo') for x in sb.sub('side')) and OE.solid_key(sb)['hash'] == HASH:
            blk = sb
            break
assert blk is not None, 'terrain brush not found'
key = OE.solid_key(blk)
sides = []
for x in blk.sub('side'):
    for d in x.sub('dispinfo'):
        dist = d.sub('distances')[0]
        dist.kv = [(k, ' '.join(f'{float(c) + LIFT:g}' for c in v.split())) for k, v in dist.kv]
        sides.append(dict(side=OE.side_ref(x), dispinfo=OE.block_record(d)))
print('record sides:', len(sides), 'centre', key['center'])
snap = W + '/edit/.snapshot.json'
m = json.load(open(snap, encoding='utf-8'))
m['_stale'] = [dict(id='e77', op='disp_edit', total=1, label='рельеф', reason='changed', solid=None, sides=sides, partial=False,
                    missing=[dict(hash=HASH, center=key['center'], size=key['size'], target=key['center'],
                                  mats=key['mats'], sides=key['sides'])])]
json.dump(m, open(snap, 'w', encoding='utf-8'), indent=1, ensure_ascii=False)
P = (key['center'][0] + 64, key['center'][1] + 64)
z0 = T.Terrain(VMF).height(*P)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return s
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


tag = sys.argv[1] if len(sys.argv) > 1 else 't2s'
e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    info = e.call(cmd='brush', op='info')
    ps = [p for p in info.get('problems', []) if p['key'] == 'e77']
    print(ps)
    check(len(ps) == 1 and 'рельеф не наложен' in ps[0]['text'] and ps[0]['can_apply'], 'the stale terrain record is listed and can be applied')
    e.call(cmd='camera', pos=[P[0] - 700, P[1] - 300, z0 + 160], ang=[8, 22])
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Проблемы'}, frames=4)
    e.inp({'key': 'Enter'}, frames=12)
    print(e.shot('problems'))
    undo0 = e.call(cmd='status')['undo']
    e.click('stale:apply:e77')
    e.settle(6)
    rects = e.ui().get('rects') or {}
    check('disp_stale:yes' in rects and 'disp_stale:no' in rects, 'the click asks first')
    print(e.shot('confirm'))
    e.click('disp_stale:no')
    e.settle(6)
    check('disp_stale:yes' not in (e.ui().get('rects') or {}) and e.call(cmd='status')['undo'] == undo0, '«Отмена» closes it, nothing changed')
    e.click('stale:apply:e77')
    e.settle(6)
    e.click('disp_stale:yes')
    e.settle(20)
    st = e.call(cmd='status')
    check(st['undo'] == undo0 + 1, f'«Наложить»: one undo step ({undo0} -> {st["undo"]})')
    info = e.call(cmd='brush', op='info')
    check(not [p for p in info.get('problems', []) if p['key'] == 'e77'] and 'e77' in (info.get('forget') or []), f'the old record leaves the list and goes on save: forget {info.get("forget")}')
    print(e.shot('applied'))
    rects = e.ui().get('rects') or {}
    ww = max(r[2] for r in rects.values())
    wh = max(r[3] for r in rects.values())

    def ctrl_z():
        e.inp({'move': [ww / 2, wh / 2]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)

    e.key('Escape')
    ctrl_z()
    info = e.call(cmd='brush', op='info')
    check(e.call(cmd='status')['undo'] == undo0 and [p for p in info.get('problems', []) if p['key'] == 'e77'] and not info.get('forget'),
          f'Ctrl+Z: the record is back in the list and stays: forget {info.get("forget")}')
    if e.call(cmd='status')['unsaved']:
        save(e)
    check(open(VMF, encoding='utf-8').read() == orig, 'Ctrl+Z before saving: the file is byte for byte the original')
    if 'stale:apply:e77' not in (e.ui().get('rects') or {}):
        e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
        e.inp({'text': 'Проблемы'}, frames=4)
        e.inp({'key': 'Enter'}, frames=12)
    e.click('stale:apply:e77')
    e.settle(6)
    e.click('disp_stale:yes')
    e.settle(20)
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Проблемы'}, frames=4)
    e.inp({'key': 'Enter'}, frames=12)
    e.call(cmd='camera', pos=[P[0] - 500, P[1] - 500, z0 + 1000], ang=[55, 45])
    e.settle(30)
    print(e.shot('applied_low'))
    save(e)
    text = open(VMF, encoding='utf-8').read()
    z1 = T.Terrain(VMF).height(*P)
    check(abs((z1 - z0) - LIFT) < 0.6, f'the ground there stands where the record put it: {z0:.1f} -> {z1:.1f}')
    la, lb = orig.splitlines(), text.splitlines()
    changed = [i for i, (a, b) in enumerate(zip(la, lb)) if a != b]
    check(len(la) == len(lb) and all('"row' in la[i] for i in changed), f'only distance rows changed: {len(changed)} lines')
    # undoing past a saved «забыть» is refused by the editor: the record is gone from the edits file
    try:
        r = e.call(cmd='undo')
    except Exception as x:
        r = {'error': str(x)}
    check('удалены из файла правок' in json.dumps(r, ensure_ascii=False), f'after the save the step is no longer undoable: {r}')
finally:
    e.stop()
for f in ('.snapshot.json',):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
