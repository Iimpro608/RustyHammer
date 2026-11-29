"""Terrain edits across regeneration, without the editor: the sculpted map saved by t2.py is folded into a scratch
edits file by edits.py's diff, then replayed by owner_edits.py on the untouched map. Every dispinfo must come back
as the editor wrote it; a changed generator patch must be reported (with the owner's text kept) and `force`
must apply it. Nothing of the owner's is read or written: all paths are in the sandbox.
usage: python rt.py <tools dir with edits.py and owner_edits.py> [<gen dir for hcommon's imports>]"""
import copy, os, re, sys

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
assert os.path.dirname(os.path.abspath(OE.__file__)) == os.path.abspath(TOOLS), OE.__file__
assert os.path.dirname(os.path.abspath(ED.__file__)) == os.path.abspath(TOOLS), ED.__file__

FAILS = []


def check(ok, what):
    print('ok  ' if ok else 'FAIL', what)
    if not ok:
        FAILS.append(what)


BASE = S + '/pristine/rp_widowsfield_a1.vmf'
OWN = S + '/sculpted.vmf'
base_text = open(BASE, encoding='utf-8').read()
own_text = open(OWN, encoding='utf-8').read()


def disps(text):
    """solid id -> [dispinfo text of each displaced side]."""
    top = OE.split_top(text)
    out = {}
    for name, raw in top:
        if name not in ('world', 'entity'):
            continue
        for a, b in OE.solid_spans(raw):
            blk = OE.parse_block(raw[a:b].splitlines(), 0)[0]
            ds = [d.text(0) for s in blk.sub('side') for d in s.sub('dispinfo')]
            if ds:
                out[blk.get('id')] = ds
    return out


db, do = disps(base_text), disps(own_text)
touched = sorted(k for k in do if do[k] != db.get(k))
print('sculpted brushes:', len(touched))
check(len(touched) > 0, 'the sculpted map has terrain changes')

data = dict(version=1, next=1, edits=[])
rep = ED.diff(BASE, OWN, {}, data)
recs = [r for r in data['edits'] if r['op'] == 'disp_edit']
b = rep['brushes']
check(b['disp'] == 0 and b['terrain'] == len(touched), f'every sculpted brush recorded: terrain {b["terrain"]}, refused {b["disp"]}')
# the rest are the things that followed the ground and t2's barrel
others = [r['op'] for r in data['edits'] if r['op'] != 'disp_edit']
check(len(recs) == len(touched) and set(others) <= {'change', 'add'}, f'one disp_edit record per brush, the rest entity records: {len(recs)}, {others}')
check(not any('Рельеф' in w for w in rep['warnings']), f'no terrain warning: {rep["warnings"]}')

new, r = OE.apply_text(base_text, data['edits'])
dn = disps(new)
check(r['applied'].get('disp_edit') == len(recs) and not r['stale'], f'replay applied {r["applied"].get("disp_edit")}, stale {r["stale"]}')
check(dn == do, 'every dispinfo after the replay is the one the editor saved')
check(len(new) == len(own_text) and new == own_text, f'the replayed file equals the saved one byte for byte ({len(new)} vs {len(own_text)})')

# undoing the shape by hand drops the record: the owner's file back to the base after a save of the sculpted one
data2 = copy.deepcopy(data)
rep2 = ED.diff(OWN, BASE, {k: v for k, v in rep['idmap'].items()}, data2)
check(not [r for r in data2['edits'] if r['op'] == 'disp_edit'], 'sculpting back to the generator\'s shape drops the terrain records')

# a second save on top keeps the generator's fingerprint, not the first save's
rid = recs[0]['id']
sid = next(k for k, v in rep['idmap']['_solids'].items() if v[0] == rid)
own2 = own_text
m = re.search(r'"id" "' + sid + r'"\n(.*?)\n\t}\n', own2, re.S)
blk = m.group(1)
row = re.search(r'(distances\n\t*\{\n\t*"row0" ")([^"]*)"', blk)
nums = row.group(2).split()
nums[0] = OE.fmt(float(nums[0]) + 7)
blk2 = blk[:row.start(2)] + ' '.join(nums) + blk[row.end(2):]
own2 = own2[:m.start(1)] + blk2 + own2[m.end(1):]
P2 = S + '/rt/sculpted2.vmf'
os.makedirs(S + '/rt', exist_ok=True)
open(P2, 'w', encoding='utf-8', newline='\n').write(own2)
data3 = copy.deepcopy(data)
rep3 = ED.diff(OWN, P2, rep['idmap'], data3)
r3 = next(r for r in data3['edits'] if r['id'] == rid)
r0 = next(r for r in data['edits'] if r['id'] == rid)
check(len(data3['edits']) == len(data['edits']) and [e['base'] for e in r3['sides']] == [e['base'] for e in r0['sides']]
      and r3['sides'] != r0['sides'], 'a second save updates the same record and keeps the generator fingerprint')
new3, _ = OE.apply_text(base_text, data3['edits'])
check(new3 == own2, 'its replay equals the second save')

# the generator reshapes one recorded patch: reported, kept, and applied with force
gen = base_text
key = r0['key']
blk_base = OE.SolidIndex(OE.split_top(gen)).find(key)['block']
side = next(s for s in blk_base.sub('side') if s.sub('dispinfo'))
d = side.sub('dispinfo')[0]
row0 = d.sub('distances')[0].kv[0][1]
gen2 = gen.replace(f'"row0" "{row0}"', f'"row0" "{row0.replace(row0.split()[0], OE.fmt(float(row0.split()[0]) + 3), 1)}"', 1)
assert gen2 != gen
new4, r4 = OE.apply_text(gen2, data['edits'])
st = [x for x in r4['stale'] if x['id'] == rid]
check(len(st) == 1 and st[0]['reason'] == 'changed' and r4['applied']['disp_edit'] == len(recs) - 1,
      f'a reshaped patch is reported as changed, the others apply: {st}, applied {r4["applied"]["disp_edit"]}')
check(any('dispinfo' in e for e in r0['sides']), 'the record keeps the owner\'s dispinfo text')
view = ED.stale_view(r4, data)
check(len(view) == 1 and view[0]['op'] == 'disp_edit' and view[0]['reason'] == 'changed', f'the editor gets it in _stale: {[(x["id"], x["reason"], len(x["sides"])) for x in view]}')
print('   ', ED.stale_line(view[0]))
data5 = copy.deepcopy(data)
for e in next(r for r in data5['edits'] if r['id'] == rid)['sides']:
    e['force'] = True
new5, r5 = OE.apply_text(gen2, data5['edits'])
check(not r5['stale'] and disps(new5) == do, 'force applies the owner\'s text anyway')

# «применить всё равно» in the editor: the stored shape laid over the reshaped ground, then saved; the next replay on
# that generator output must lay it on cleanly (a fully stale record is replaced, a partly laid one rebased)
def reshape(text, rec, n_sides):
    """The generator output with the first n_sides recorded sides of rec's brush nudged by 3 units."""
    blk = OE.SolidIndex(OE.split_top(text)).find(rec['key'])['block']
    out = text
    for sr in rec['sides'][:n_sides]:
        x = next(s for s in blk.sub('side') if s.sub('dispinfo') and OE.side_ref(s) == sr['side'])
        r0w = x.sub('dispinfo')[0].sub('distances')[0].kv[0][1]
        nums = r0w.split()
        nums[0] = OE.fmt(float(nums[0]) + 3)
        assert out.count(f'"row0" "{r0w}"') >= 1
        out = out.replace(f'"row0" "{r0w}"', f'"row0" "{" ".join(nums)}"', 1)
    return out


def lay_anyway(text, rec_key, view_sides):
    """What disp_stale.rs does: the record's dispinfo blocks put in place of the matching sides' ones."""
    top = OE.split_top(text)
    it = OE.SolidIndex(top).find(rec_key)
    blk = it['block']
    for vs in view_sides:
        x = next(s for s in blk.sub('side') if s.sub('dispinfo') and OE.side_ref(s) == vs['side'])
        d = x.sub('dispinfo')[0]
        x.subs = [OE.block_from_record('dispinfo', vs['dispinfo']) if y is d else y for y in x.subs]
    raw = top[it['top']][1]
    a, b_ = it['span']
    part = raw[a:b_]
    raw2 = raw[:a] + blk.text(len(part) - len(part.lstrip('\t'))) + raw[b_:]
    return ''.join(r for _, r in top[:it['top']]) + raw2 + ''.join(r for _, r in top[it['top'] + 1:])


multi = next((r for r in recs if len(r['sides']) >= 2), None)
cases = [('fully stale', recs[0], len(recs[0]['sides']))] + ([('partly laid', multi, 1)] if multi else [])
for name, rec, n in cases:
    g = reshape(base_text, rec, n)
    snap_text, rs = OE.apply_text(g, data['edits'])
    v = next(x for x in ED.stale_view(rs, data) if x['id'] == rec['id'])
    check(len(v['sides']) == n and v['partial'] == (n < len(rec['sides'])),
          f'{name}: the editor gets {len(v["sides"])} stored side(s), partial {v["partial"]}')
    own_text7 = lay_anyway(snap_text, rec['key'], v['sides'])
    SN, OW = S + '/rt/snap7.vmf', S + '/rt/own7.vmf'
    open(SN, 'w', encoding='utf-8', newline='\n').write(snap_text)
    open(OW, 'w', encoding='utf-8', newline='\n').write(own_text7)
    solids = {sid: [rid, ''] for sid, (rid, k) in rs.get('solids', {}).items()}
    d7 = copy.deepcopy(data)
    if not v['partial']:
        ED.forget(d7, [rec['id']])
    ED.diff(SN, OW, {'_solids': solids}, d7)
    terr = [r for r in d7['edits'] if r['op'] == 'disp_edit']
    check(len(terr) == len(recs), f'{name}: still one terrain record per brush after the save ({len(terr)})')
    new7, r7 = OE.apply_text(g, d7['edits'])
    check(not r7['stale'] and disps(new7) == do, f'{name}: the next replay on that generator output lays every shape on, nothing stale')

# old edits files (no disp_edit) replay as before
old = dict(version=1, next=3, edits=[dict(id='e1', op='remove', key=dict(classname='prop_static', model='models/none.mdl', targetname='', origin=[0, 0, 0]))])
new6, r6 = OE.apply_text(base_text, old['edits'])
check(new6 == base_text and len(r6['stale']) == 1, 'an edits file without terrain records replays as before')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
