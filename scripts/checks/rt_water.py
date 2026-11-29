"""Water edits across regeneration, without the editor: sbter/water.vmf (saved by t4w.py: river up 32, a pool made and
moved, a cave pool deleted) is folded into a scratch edits file by edits.py's diff and replayed by owner_edits.py on
the untouched map and on changed generator outputs:
  - the river is one water_level record; the per-brush records (the old way) still replay;
  - the generator changes one river brush: the whole river still ends at one level (per-brush records split it);
  - the generator reshapes the river (its largest brush gone, another one longer): the body is found by its point;
  - the generator already has the new level: applied, not moved twice;
  - the river is gone: stale, the record is kept.
usage: python rt_water.py <tools dir with the patched edits.py and owner_edits.py>"""
import collections, copy, json, os, sys

S = os.environ.get('TER_SB') or 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbter'
TOOLS = sys.argv[1]
os.environ['WF_EDIT_DIR'] = S + '/rt/edit'
os.environ['WF_OUT_DIR'] = S + '/rt/out'
os.environ['WF_EDIT_BASE'] = S + '/rt/base'
os.environ['WF_OWNER_EDITS'] = S + '/rt/owner_edits.json'
sys.path.insert(0, TOOLS)
sys.path.insert(1, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import owner_edits as OE
import edits as ED
sys.path.insert(0, os.path.dirname(__file__))
from t4lib import water_boxes

assert os.path.dirname(os.path.abspath(OE.__file__)) == os.path.abspath(TOOLS), OE.__file__
FAILS = []


def check(ok, what):
    print('ok  ' if ok else 'FAIL', what)
    if not ok:
        FAILS.append(what)


def raw(path):
    return open(path, 'rb').read()


def same(text, path):
    """What owner_edits.apply() would write for `text` (it writes str as UTF-8, LF untouched) against the file's bytes."""
    return text.encode('utf-8') == raw(path)


BASE = S + '/pristine/rp_widowsfield_a1.vmf'
OWN = S + '/water.vmf'
meta = json.load(open(S + '/water.json'))
base_text = open(BASE, encoding='utf-8').read()
own_text = open(OWN, encoding='utf-8').read()
river = set(meta['river'])
old_top = round(water_boxes(base_text)[min(river)][1][2], 3)
new_top = round(old_top + meta['lift'], 3)


def fold(per_brush=False):
    data = dict(version=1, next=1, edits=[])
    keep = ED.water_delta
    if per_brush:
        ED.water_delta = lambda sa, sb: None
    try:
        rep = ED.diff(BASE, OWN, {}, data)
    finally:
        ED.water_delta = keep
    return data, rep


def river_tops(text, ids=None):
    wb = water_boxes(text)
    near = [v for k, v in wb.items() if (ids is None or k in ids)]
    return sorted({round(v[1][2], 3) for v in near})


def blk_span(text, sid):
    i0 = text.index(f'\n\tsolid\n\t{{\n\t\t"id" "{sid}"\n')
    return i0, text.index('\n\t}\n', i0) + 3


# the compact record
data, rep = fold()
ops = collections.Counter(r['op'] for r in data['edits'])
print('records:', dict(ops), 'warnings:', rep['warnings'])
check(ops == {'water_level': 1, 'add_solid': 1, 'remove_solid': 1}, 'the river is one water_level record; the pool one add_solid, the cave pool one remove_solid')
wl = next(r for r in data['edits'] if r['op'] == 'water_level')
print('   record:', {k: wl[k] for k in ('point', 'old', 'new', 'material')}, f'{len(json.dumps(wl, ensure_ascii=False))} bytes of JSON')
check((wl['old'], wl['new']) == (old_top, new_top), f'levels {wl["old"]} -> {wl["new"]}')
new, r = OE.apply_text(base_text, data['edits'])
check(not r['stale'] and r['applied']['water_level'] == 1, f'replay: nothing stale ({r["applied"]})')
check(same(new, OWN), 'replay: the file byte for byte (raw bytes)')

# the old per-brush records still replay
old, _ = fold(per_brush=True)
oops = collections.Counter(r['op'] for r in old['edits'])
check(oops['replace_solid'] == len(river), f'per-brush fold: {oops["replace_solid"]} replace_solid for {len(river)} brushes')
new_o, r_o = OE.apply_text(base_text, old['edits'])
check(not r_o['stale'] and same(new_o, OWN), 'per-brush records replay byte for byte')

# the generator changes one river brush (its bottom 8 lower, so its key changes)
one = sorted(river)[0]
a, b = blk_span(base_text, one)
lo, hi, _ = water_boxes(base_text)[one]
blk2 = base_text[a:b].replace(f' {OE.fmt(lo[2])})', f' {OE.fmt(lo[2] - 8)})')
assert blk2 != base_text[a:b]
gen = base_text[:a] + blk2 + base_text[b:]
n1, r1 = OE.apply_text(gen, data['edits'])
check(not r1['stale'] and river_tops(n1, river) == [new_top], f'one brush changed: water_level keeps one level {river_tops(n1, river)}')
check(round(water_boxes(n1)[one][0][2], 3) == round(lo[2] - 8, 3), 'and that brush keeps the generator\'s new bottom')
n1o, r1o = OE.apply_text(gen, old['edits'])
check(len(river_tops(n1o, river)) == 2, f'per-brush records split the river there: {river_tops(n1o, river)}')

# the generator reshapes the river: the record's key brush is cut back past the record's point (its key changes and
# the point is no longer inside any water), another brush is longer
wb = water_boxes(base_text)
vol = lambda v: (v[1][0] - v[0][0]) * (v[1][1] - v[0][1])
big = max(river, key=lambda k: vol(wb[k]))
check(wl['point'][:2] == [(wb[big][0][0] + wb[big][1][0]) / 2, (wb[big][0][1] + wb[big][1][1]) / 2], 'the record sits on the largest river brush')
cut = round(wl['point'][0] + 64)
gen = base_text
a, b = blk_span(gen, big)
gen = gen[:a] + gen[a:b].replace(f'({OE.fmt(wb[big][0][0])} ', f'({cut} ') + gen[b:]
longer = next(k for k in sorted(river) if k != big)
a, b = blk_span(gen, longer)
gen = gen[:a] + gen[a:b].replace(f'({OE.fmt(wb[longer][1][0])} ', f'({OE.fmt(wb[longer][1][0] + 16)} ') + gen[b:]
wg = water_boxes(gen)
check(wg[big][0][0] == cut and wg[longer][1][0] == wb[longer][1][0] + 16, 'the reshaped generator output')
n2, r2 = OE.apply_text(gen, data['edits'])
check(not r2['stale'] and river_tops(n2, river) == [new_top], f'river reshaped: found 64 units from its point, all {len(river)} brushes at {river_tops(n2, river)}')

# the generator already has the new level
gen = base_text
for sid in sorted(river):
    a, b = blk_span(gen, sid)
    gen = gen[:a] + OE.shift_top(gen[a:b], old_top, new_top) + gen[b:]
n3, r3 = OE.apply_text(gen, data['edits'])
check(not r3['stale'] and r3['applied']['water_level'] == 1 and river_tops(n3, river) == [new_top], f'generator already at {new_top}: applied, not moved twice')

# saves one after another, each against the one before (how the editor saves): up 32, up 16 more, back down, then
# up 32, then one brush made longer
def lifted(text, by, longer_one=None):
    for sid in sorted(river):
        a, b = blk_span(text, sid)
        t = OE.shift_top(text[a:b], old_top, old_top + by) if by else text[a:b]
        if sid == longer_one:
            x = water_boxes(text)[sid][1][0]
            t = t.replace(f'({OE.fmt(x)} ', f'({OE.fmt(x + 16)} ')
        text = text[:a] + t + text[b:]
    return text


inc = dict(version=1, next=1, edits=[])
idmap, prev = {}, BASE
steps = [(32, None), (48, None), (0, None), (32, None), (32, longer)]
for k, (by, lg) in enumerate(steps):
    own = f'{S}/rt/inc{k}.vmf'
    os.makedirs(os.path.dirname(own), exist_ok=True)
    open(own, 'w', encoding='utf-8', newline='\n').write(lifted(base_text, by, lg))
    rp = ED.diff(prev, own, idmap, inc)
    idmap, prev = rp['idmap'], own
    c = collections.Counter(r['op'] for r in inc['edits'])
    lv = [(r['old'], r['new']) for r in inc['edits'] if r['op'] == 'water_level']
    print(f'   save {k + 1} (river +{by}{", one brush longer" if lg else ""}): {dict(c)} {lv}')
    nk, rk = OE.apply_text(base_text, inc['edits'])
    check(not rk['stale'] and same(nk, own), f'save {k + 1}: the replay gives that file byte for byte')
check(dict(c) == {'water_level': 1, 'replace_solid': 1}, 'last save: one water_level, the longer brush one replace_solid')

# the river is gone
gen = base_text
for sid in sorted(river, key=lambda s: -blk_span(base_text, s)[0]):
    a, b = blk_span(gen, sid)
    gen = gen[:a] + '\n' + gen[b:]
keep = copy.deepcopy(data['edits'])
n4, r4 = OE.apply_text(gen, data['edits'])
st = [x for x in r4['stale'] if x['op'] == 'water_level']
check(len(st) == 1 and data['edits'] == keep, 'river gone: the record is stale and kept')
view = ED.stale_view(dict(stale=r4['stale']), data)
check(any(v['op'] == 'water_level' for v in view), 'the editor gets it in its stale list')
print('  ', ED.stale_line(st[0]) if st else '')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
