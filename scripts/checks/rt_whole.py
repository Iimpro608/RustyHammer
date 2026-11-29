"""Terrain edits past a reshape, and a face cut into several squares, across regeneration, without the editor.
  - generator terrain taken off a brush (as «Убрать рельеф» does): recorded, replayed byte for byte; if the
    generator then reshapes that ground the record is stale and the new ground stays;
  - a generator terrain brush deleted: the same;
  - a hand reshape saved first, then the terrain taken off: one record, held to the generator's own terrain;
  - sbter/made.vmf from t3.py (a box top cut into two squares): one record with its extra square as a part;
    the source box moved far by the generator or gone: stale, and no square of it is added; a square reshaped or
    deleted in a later save updates that part.
usage: python rt_whole.py <tools dir with the patched edits.py and owner_edits.py>"""
import os, re, sys

S = os.environ.get('TER_SB') or 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbter'
TOOLS = sys.argv[1]
os.environ['WF_EDIT_DIR'] = S + '/rw/edit'
os.environ['WF_OUT_DIR'] = S + '/rw/out'
os.environ['WF_EDIT_BASE'] = S + '/rw/base'
os.environ['WF_OWNER_EDITS'] = S + '/rw/owner_edits.json'
sys.path.insert(0, TOOLS)
sys.path.insert(1, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import owner_edits as OE
import edits as ED

assert os.path.dirname(os.path.abspath(OE.__file__)) == os.path.abspath(TOOLS), OE.__file__
os.makedirs(S + '/rw/base', exist_ok=True)
FAILS = []


def check(ok, what):
    print('ok  ' if ok else 'FAIL', what)
    if not ok:
        FAILS.append(what)


def span(t, sid):
    a = t.index(f'\n\tsolid\n\t{{\n\t\t"id" "{sid}"\n')
    return a, t.index('\n\t}\n', a) + 3


def write(name, text):
    p = f'{S}/rw/{name}.vmf'
    open(p, 'w', encoding='utf-8', newline='\n').write(text)
    return p


def without_disp(t, sid):
    a, b = span(t, sid)
    blk = t[a:b]
    i = blk.index('\n\t\t\tdispinfo\n')
    j = blk.index('\n\t\t\t}\n', i) + 5
    return t[:a] + blk[:i] + blk[j:] + t[b:]


def reshape(t, sid, by):
    """First distance of the brush's terrain moved by `by`."""
    a, b = span(t, sid)
    blk = t[a:b]
    m = re.search(r'distances\n\t+\{\n\t+"row0" "([-\d.e]+)', blk)
    v = float(m.group(1)) + by
    blk = blk[:m.start(1)] + OE.fmt(v) + blk[m.end(1):]
    return t[:a] + blk + t[b:]


def save(snap, own, idmap, data):
    rp = ED.diff(snap, own, idmap, data)
    return rp


def replay(base_text, data):
    return OE.apply_text(base_text, data['edits'])


BASE = S + '/pristine/rp_widowsfield_a1.vmf'
base_text = open(BASE, encoding='utf-8').read()
open(ED.BASE, 'w', encoding='utf-8', newline='\n').write(base_text)
ED._GEN.clear()
m = re.search(r'"startposition" "\[-1536(?:\.0+)? 5120(?:\.0+)? ', base_text)
T = int(re.findall(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"', base_text[:m.start()])[-1])
print('generator terrain brush', T)

# terrain taken off
own = write('off', without_disp(base_text, T))
data = dict(version=1, next=1, edits=[])
rp = save(BASE, own, {}, data)
ops = [r['op'] for r in data['edits']]
print('records:', ops, 'warnings:', rp['warnings'])
check(ops == ['replace_solid'] and data['edits'][0].get('disp_base') and not rp['warnings'], 'terrain off: one replace_solid held to the terrain, no warning')
new, r = replay(base_text, data)
check(not r['stale'] and new.encode() == open(own, 'rb').read(), 'terrain off: replay byte for byte')
gen2 = reshape(base_text, T, 24)
new2, r2 = replay(gen2, data)
check([s.get('reason') for s in r2['stale']] == ['changed'] and new2 == gen2, 'generator reshaped that ground: stale, its new ground stays')
print('  ', ED.stale_line(r2['stale'][0]) if r2['stale'] else '')

# deleted
a, b = span(base_text, T)
own = write('gone', base_text[:a] + base_text[b:])
data = dict(version=1, next=1, edits=[])
rp = save(BASE, own, {}, data)
check([r['op'] for r in data['edits']] == ['remove_solid'] and not rp['warnings'], 'deleted: one remove_solid, no warning')
new, r = replay(base_text, data)
check(not r['stale'] and new.encode() == open(own, 'rb').read(), 'deleted: replay byte for byte')
new2, r2 = replay(gen2, data)
check(len(r2['stale']) == 1 and new2 == gen2, 'deleted, generator reshaped it: stale, kept')

# shaped by hand, saved; then the terrain off
shaped = write('shaped', reshape(base_text, T, -40))
data = dict(version=1, next=1, edits=[])
rp1 = save(BASE, shaped, {}, data)
check([r['op'] for r in data['edits']] == ['disp_edit'], 'hand reshape: a disp_edit')
own = write('shaped_off', without_disp(open(shaped, encoding='utf-8').read(), T))
rp2 = save(shaped, own, rp1['idmap'], data)
check([r['op'] for r in data['edits']] == ['replace_solid'] and not rp2['warnings'], 'then terrain off: the disp_edit folds into one replace_solid')
gen_fp = sorted(OE.disp_fp(d) for x in OE.parse_block(base_text[slice(*span(base_text, T))].strip('\n').splitlines(), 0)[0].sub('side') for d in x.sub('dispinfo'))
check(sorted(e['fp'] for e in data['edits'][0]['disp_base']) == gen_fp, 'held to the generator\'s own terrain, not the hand shape')
new, r = replay(base_text, data)
check(not r['stale'] and new.encode() == open(own, 'rb').read(), 'replay byte for byte')

# a box top cut into two squares (t3.py)
MB, MO = S + '/made_base.vmf', S + '/made.vmf'
mb_text = open(MB, encoding='utf-8').read()
open(ED.BASE, 'w', encoding='utf-8', newline='\n').write(mb_text)
ED._GEN.clear()
data = dict(version=1, next=1, edits=[])
rp = save(MB, MO, {}, data)
ops = sorted(r['op'] for r in data['edits'])
split = [r for r in data['edits'] if r.get('parts')]
print('made.vmf records:', ops, [len(r.get('parts') or []) for r in data['edits']])
check(ops == ['replace_solid', 'replace_solid'] and len(split) == 1 and len(split[0]['parts']) == 1, 'the two squares are one record: source + one part')
new, r = replay(mb_text, data)
check(not r['stale'] and new.encode() == open(MO, 'rb').read(), 'replay byte for byte')
idx = OE.SolidIndex(OE.split_top(mb_text))
it = idx.find(split[0]['key'])
src = it['block'].get('id')
a, b = span(mb_text, src)
moved = re.sub(r'"plane" "([^"]*)"', lambda m: '"plane" "' + re.sub(r'\(([-\d.e]+) ', lambda n: f'({OE.fmt(float(n.group(1)) + 600)} ', m.group(1)) + '"', mb_text[a:b])
n_solids = lambda t: t.count('\n\tsolid\n') + t.count('\n\t\tsolid\n')
for what, gen in (('moved far', mb_text[:a] + moved + mb_text[b:]), ('gone', mb_text[:a] + mb_text[b:])):
    new, r = replay(gen, data)
    st = [s for s in r['stale'] if s['id'] == split[0]['id']]
    others = [x for x in data['edits'] if x is not split[0]]
    exp, _ = OE.apply_text(gen, others)
    check(len(st) == 1 and new == exp, f'source {what}: stale, and no square of it is added ({n_solids(new) - n_solids(exp)} extra)')

# later saves: the part reshaped, then deleted
mo_text = open(MO, encoding='utf-8').read()
pid = next(k for k, v in rp['idmap']['_solids'].items() if v[1] == 'part:0')
p1 = write('part_shaped', reshape(mo_text, pid, 16))
rp2 = save(MO, p1, rp['idmap'], data)
check(len(data['edits']) == 2 and split[0]['parts'][0] == OE.solid_record(OE.parse_block(open(p1, encoding='utf-8').read()[slice(*span(open(p1, encoding='utf-8').read(), pid))].strip('\n').splitlines(), 0)[0]),
      'part reshaped: the part is updated, no new record')
new, r = replay(mb_text, data)
check(not r['stale'] and new.encode() == open(p1, 'rb').read(), 'replay byte for byte')
p1t = open(p1, encoding='utf-8').read()
a, b = span(p1t, pid)
p2 = write('part_gone', p1t[:a] + p1t[b:])
save(p1, p2, rp2['idmap'], data)
check(split[0]['parts'] == [None] and len(data['edits']) == 2, 'part deleted: left as None')
new, r = replay(mb_text, data)
check(not r['stale'] and new.encode() == open(p2, 'rb').read(), 'replay byte for byte')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
