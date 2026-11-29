"""Water edits across regeneration, without the editor: sbter/water.vmf (saved by t4w.py: river up 32, a pool made and
moved, a cave pool deleted) is folded into a scratch edits file by edits.py's diff and replayed by owner_edits.py on
the untouched map. Prints how many records each change costs.
usage: python rt_water.py <tools dir with edits.py and owner_edits.py>"""
import collections, json, os, sys

S = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbter'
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

FAILS = []


def check(ok, what):
    print('ok  ' if ok else 'FAIL', what)
    if not ok:
        FAILS.append(what)


BASE = S + '/pristine/rp_widowsfield_a1.vmf'
OWN = S + '/water.vmf'
meta = json.load(open(S + '/water.json'))
base_text = open(BASE, encoding='utf-8').read()
own_text = open(OWN, encoding='utf-8').read()

data = dict(version=1, next=1, edits=[])
rep = ED.diff(BASE, OWN, {}, data)
ops = collections.Counter(r['op'] for r in data['edits'])
print('records:', dict(ops), 'warnings:', rep['warnings'])
river = set(meta['river'])
rec_river = [r for r in data['edits'] if r['op'] == 'replace_solid']
check(len(rec_river) == len(river), f'raising the river: {len(rec_river)} replace_solid records for {len(river)} brushes')
check(ops['add_solid'] == 1 and ops['remove_solid'] == 1, f'the pool: one add_solid; the cave pool: one remove_solid ({ops})')
size = len(json.dumps([r for r in data['edits'] if r['op'] == 'replace_solid'], ensure_ascii=False))
print(f'   the river records take {size} bytes of JSON ({size // max(1, len(rec_river))} per brush)')

new, r = OE.apply_text(base_text, data['edits'])
check(not r['stale'], f'replay: nothing stale ({r["applied"]})')
wn, wo = water_boxes(new), water_boxes(own_text)
same = sorted(wn.values()) == sorted(wo.values())
check(same, f'replay: every water box as the editor saved it ({len(wn)} vs {len(wo)})')
check(new == own_text, 'replay: the file byte for byte')

# the generator nudges one river brush (its key changes): that record goes stale, the other 98 still land, so the
# replayed river stands at two levels - the reason a body-level record would be sturdier
one = sorted(river)[0]
text = base_text
i0 = text.index(f'\n\tsolid\n\t{{\n\t\t"id" "{one}"\n')
i1 = text.index('\n\t}\n', i0)
blk = text[i0:i1]
lo, hi, _ = water_boxes(base_text)[one]
blk2 = blk.replace(f' {OE.fmt(lo[2])})', f' {OE.fmt(lo[2] - 8)})')
assert blk2 != blk
gen2 = text[:i0] + blk2 + text[i1:]
new2, r2 = OE.apply_text(gen2, data['edits'])
st = [x for x in r2['stale'] if x['op'] == 'replace_solid']
tops = sorted({round(v[1][2], 3) for k, v in water_boxes(new2).items() if k in river})
print(f'   one river brush reshaped by the generator: {len(st)} stale, river tops after the replay {tops}')
check(len(st) == 1 and len(tops) == 2, 'per-brush records leave a split river when the generator changes one brush')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
