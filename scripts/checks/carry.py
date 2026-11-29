"""Round trip of brush edits through edits.py save and owner_edits.apply_text, on a scratch copy."""
import json, os, re, shutil, subprocess, sys, collections
SB = r'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
T = SB + '/pyt_carry'
GEN = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
sys.path[:0] = [GEN, TOOLS]
os.environ.update(WF_EDIT_DIR=T + '/edit', WF_OUT_DIR=T + '/out', WF_OWNER_EDITS=T + '/oe.json', WF_EDIT_BASE=T + '/base')
import owner_edits as OE

PY = sys.executable
fails = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg)
    if not c:
        fails.append(msg)


def edits(*a):
    r = subprocess.run([PY, TOOLS + '/edits.py', *a], capture_output=True, text=True, encoding='utf-8', env=os.environ)
    print('  edits.py', *a, '->', r.returncode, (r.stdout + r.stderr).strip().replace('\n', '\n    '))
    return r


def solids(text):
    """solid id -> raw text, over world and brush entities."""
    out = {}
    for name, raw in OE.split_top(text):
        if name in ('world', 'entity'):
            for a, b in OE.solid_spans(raw):
                m = re.search(r'"id" "(\d+)"', raw[a:b])
                out[m.group(1)] = raw[a:b]
    return out


def geo(raw):
    return OE.solid_key(OE.parse_block(raw.splitlines(), 0)[0])['hash']


def rot_z(deg, pivot, move):
    import math
    c, s = round(math.cos(math.radians(deg)), 12), round(math.sin(math.radians(deg)), 12)
    r = [[c, -s, 0], [s, c, 0], [0, 0, 1]]
    rp = [r[0][0] * pivot[0] + r[0][1] * pivot[1], r[1][0] * pivot[0] + r[1][1] * pivot[1], pivot[2]]
    t = [pivot[i] - rp[i] + move[i] for i in range(3)]
    return dict(r=r, t=t, lock=True)


if os.path.exists(T):
    shutil.rmtree(T)
os.makedirs(T + '/base')
src = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'
shutil.copyfile(src, T + '/base/rp_widowsfield_a1.gen.vmf')
edits('open', '--no-launch')
EDIT = T + '/edit/rp_widowsfield_a1.vmf'
base_text = open(T + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
text = open(EDIT, encoding='utf-8').read()
check(text == base_text, 'edit copy of an empty edits file is the generator output byte for byte')

# a structure: brushes of one connected group (touching boxes), 8..40 brushes, no displacement
top = OE.split_top(text)
idx = OE.SolidIndex(top)
items = [it for it in idx.items if not it['key'].get('disp') and max(it['key']['size']) < 1500
         and top[it['top']][0] == 'world' and not all(m.startswith('TOOLS/') for m in it['key']['mats'])]
par = list(range(len(items)))


def f(x):
    while par[x] != x:
        par[x] = par[par[x]]
        x = par[x]
    return x


bx = [([c - s / 2 for c, s in zip(it['key']['center'], it['key']['size'])],
       [c + s / 2 for c, s in zip(it['key']['center'], it['key']['size'])]) for it in items]
for i in range(len(items)):
    for j in range(i + 1, len(items)):
        if all(bx[i][0][k] <= bx[j][1][k] + 1 and bx[j][0][k] <= bx[i][1][k] + 1 for k in range(3)):
            par[f(i)] = f(j)
groups = collections.defaultdict(list)
for i in range(len(items)):
    groups[f(i)].append(i)
hut = next(g for g in sorted(groups.values(), key=len) if 8 <= len(g) <= 40)
hut_ids = [items[i]['block'].get('id') for i in hut]
lo = [min(bx[i][0][k] for i in hut) for k in range(3)]
hi = [max(bx[i][1][k] for i in hut) for k in range(3)]
pivot = [round((a + b) / 2) for a, b in zip(lo, hi)]
print('structure', len(hut), 'brushes, pivot', pivot)
rest = [it for k, it in enumerate(items) if k not in hut]
victim, retex = rest[0]['block'].get('id'), rest[1]['block'].get('id')

# what the editor does: move the structure, remove one brush, retexture one, add a box, duplicate a func_detail

# --- point entities carried by a structure move
sys.path.insert(0, TOOLS)
import edits as ED


def ents_of(t):
    out = {}
    for name, raw in OE.split_top(t):
        if name == 'entity':
            e = OE.parse_entity(raw)
            if OE.is_point(e):
                out[e.get('id')] = (raw, e)
    return out


def turned_angles(a, deg):
    p, y, r = (float(c) for c in (a or '0 0 0').split())
    return f'{OE.fmt(p)} {OE.fmt((y + deg) % 360)} {OE.fmt(r)}'


def move_ent(t, raw, e, m, deg):
    o = OE.origin(e)
    no = OE.tf_point(m, o)
    new = raw.replace(f'"origin" "{e.get("origin")}"', f'"origin" "{" ".join(OE.fmt(c, 2) for c in no)}"', 1)
    if e.get('angles') is not None:
        new = new.replace(f'"angles" "{e.get("angles")}"', f'"angles" "{turned_angles(e.get("angles"), deg)}"', 1)
    return t.replace(raw, new, 1)


pe = ents_of(text)
cen = [(a + b) / 2 for a, b in zip(lo, hi)]
props = sorted((sum((c - d) ** 2 for c, d in zip(OE.origin(e), cen)), eid) for eid, (raw, e) in pe.items()
               if OE.origin(e) and e.get('classname') == 'prop_static' and e.get('angles') is not None)
carry = [eid for _, eid in props[:2]]
loner = props[5][1]
print('carried', carry, 'loner', loner)

m1 = rot_z(90, pivot, [64, -32, 0])
cur = solids(text)
new = text
for sid in hut_ids:
    new = new.replace(cur[sid], OE.transform_solid_text(cur[sid], m1), 1)
for eid in carry:
    raw, e = pe[eid]
    new = move_ent(new, raw, e, m1, 90)
raw, e = pe[loner]
new = move_ent(new, raw, e, rot_z(0, pivot, [8, 8, 0]), 0)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
mv = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv) == 1 and len(mv[0].get('ents', [])) == 2, f'one structure record carrying 2 entities {dict(ops)}')
check(ops['change'] == 1, 'the entity moved on its own stays a change record')


def same_ents(out, owner, label):
    a = {(e.get('classname'), e.get('model'), e.get('origin'), e.get('angles')) for _, e in ents_of(out).values()}
    b = {(e.get('classname'), e.get('model'), e.get('origin'), e.get('angles')) for _, e in ents_of(owner).values()}
    check(a == b, f'{label}: same point entities after replay (differ {len(a ^ b)})')


out, rep = OE.apply_text(base_text, data['edits'])
same_ents(out, new, 'round 1')
check(not rep['stale'] and rep['applied'].get('carried') == 2, f'round 1: applied {rep["applied"]}')

# round 2: reopen, move the structure on with its entities
edits('open', '--no-launch')
text2 = open(EDIT, encoding='utf-8').read()
snap = json.load(open(T + '/edit/.snapshot.json', encoding='utf-8'))
tags = {v for v in snap.values() if isinstance(v, str)}
check(any('@' in v for v in tags), 'reopened copy links carried entities as record@n')
m2 = rot_z(0, pivot, [0, 128, 16])
cur2, pe2 = solids(text2), ents_of(text2)
new2 = text2
for sid, ref in snap['_solids'].items():
    if ref[0] == mv[0]['id']:
        new2 = new2.replace(cur2[sid], OE.transform_solid_text(cur2[sid], m2), 1)
for eid, ref in snap.items():
    if isinstance(ref, str) and ref.startswith(mv[0]['id'] + '@'):
        raw, e = pe2[eid]
        new2 = move_ent(new2, raw, e, m2, 0)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new2)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
mv2 = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv2) == 1 and mv2[0]['id'] == mv[0]['id'] and len(mv2[0].get('ents', [])) == 2 and ops['change'] == 1,
      f'second move: same record, still 2 entities, no new change records {dict(ops)}')
out, rep = OE.apply_text(base_text, data['edits'])
same_ents(out, new2, 'round 2')

# round 3: delete one carried entity
edits('open', '--no-launch')
text3 = open(EDIT, encoding='utf-8').read()
snap = json.load(open(T + '/edit/.snapshot.json', encoding='utf-8'))
pe3 = ents_of(text3)
gone = next(eid for eid, ref in snap.items() if isinstance(ref, str) and '@' in ref)
new3 = text3.replace(pe3[gone][0], '', 1)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new3)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
mv3 = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv3[0].get('ents', [])) == 1 and ops['remove'] == 1, f'deleting a carried entity: 1 left, one remove record {dict(ops)}')
out, rep = OE.apply_text(base_text, data['edits'])
same_ents(out, new3, 'round 3')

# stale entity: the generator moved the carried prop
g = ents_of(base_text)
k = mv3[0]['ents'][0]['key']
graw = next(raw for raw, e in g.values() if OE.key_of(e) == k)
shifted = base_text.replace(graw, graw.replace(f'"origin" "', '"origin" "9', 1), 1)
out, rep = OE.apply_text(shifted, data['edits'])
st = [x for x in rep['stale'] if x['op'] == 'move_entity']
check(len(st) == 1 and not ED.stale_view(rep, data)[0:0], f'a carried entity that moved in the generator is reported: {st}')
check(all(v['op'] != 'move_entity' for v in ED.stale_view(rep, data)), 'editor ghosts do not include entity misses')

# forget every brush of the structure: its entity becomes a plain change
edits('open', '--no-launch')
items = ','.join(f'{mv3[0]["id"]}:{x["hash"]}' for x in mv3[0]['keys'])
edits('save', '--forget', items)
data = json.load(open(T + '/oe.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
check(ops['move_structure'] == 0 and ops['change'] == 2, f'forgotten structure leaves its entity as a change {dict(ops)}')
snap = json.load(open(T + '/edit/.snapshot.json', encoding='utf-8'))
check(not any(isinstance(v, str) and '@' in v for v in snap.values()), 'no links left to the forgotten structure')

# old files without ents still replay
old = [dict(x) for x in data['edits']]
for x in old:
    x.pop('ents', None)
OE.apply_text(base_text, old)
print('FAILED' if fails else 'ALL OK', len(fails))
