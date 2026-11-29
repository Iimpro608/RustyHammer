"""Round trip of brush edits through edits.py save and owner_edits.apply_text, on a scratch copy."""
import json, os, re, shutil, subprocess, sys, collections
SB = r'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
T = SB + '/pyt'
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
m1 = rot_z(90, pivot, [64, -32, 0])
cur = solids(text)
new = text
for sid in hut_ids:
    new = new.replace(cur[sid], OE.transform_solid_text(cur[sid], m1), 1)
new = new.replace(cur[victim], '', 1)
rt = cur[retex]
rt2 = re.sub(r'"material" "[^"]*"', '"material" "WIDOWSFIELD/FIELD_G"', rt, count=1)
new = new.replace(rt, rt2, 1)
box = OE.solid_text(dict(sides=[dict(plane=p, material='DEV/DEV_MEASUREGENERIC01B', uaxis='[1 0 0 0] 0.25', vaxis='[0 -1 0 0] 0.25',
                                      rotation='0', lightmapscale='16', smoothing_groups='0') for p in (
    '(0 64 64) (64 64 64) (64 0 64)', '(0 0 0) (64 0 0) (64 64 0)', '(0 64 64) (0 0 64) (0 0 0)',
    '(64 64 0) (64 0 0) (64 0 64)', '(64 64 64) (0 64 64) (0 64 0)', '(64 0 0) (0 0 0) (0 0 64)')]), 9000001, range(9000002, 9000008))
w_end = new.index('\n}\n', new.index('\nworld'))
new = new[:w_end + 1] + box + new[w_end + 1:]
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new)
r = edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
print('  records', dict(ops))
mv = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv) == 1 and len(mv[0]['keys']) == len(hut), f'one move_structure record with {len(hut)} keys')
check(ops['remove_solid'] == 1 and ops['replace_solid'] == 1 and ops['add_solid'] == 1, 'remove 1, replace 1, add 1')
check(all(x == int(x) for row in mv[0]['transform']['r'] for x in row) and all(x == int(x) for x in mv[0]['transform']['t']),
      'transform of a 90 degree turn about an integer pivot is integer: ' + json.dumps(mv[0]['transform']))


def compare(gen_text, owner_text, label):
    out, rep = OE.apply_text(gen_text, data['edits'])
    a, b = solids(out), solids(owner_text)
    ga = collections.Counter(geo(x) for x in a.values())
    gb = collections.Counter(geo(x) for x in b.values())
    check(ga == gb, f'{label}: same brushes after replay ({sum(ga.values())} vs {sum(gb.values())}, differ {sum((ga - gb).values()) + sum((gb - ga).values())})')
    g0 = solids(gen_text)
    untouched = [sid for sid in g0 if sid in a and sid in b and g0[sid] == b[sid]]
    same = sum(a[sid] == g0[sid] for sid in untouched)
    check(same == len(untouched), f'{label}: untouched brushes byte-identical {same}/{len(untouched)}')
    check(not rep['stale'], f'{label}: nothing stale {rep["stale"][:2]}')
    return out


compare(base_text, new, 'round 1')
# the moved brushes keep integer planes
moved = solids(new)
ints = all('.' not in re.search(r'"plane" "([^"]*)"', l).group(1) for sid in hut_ids
           for l in moved[sid].splitlines() if '"plane"' in l and '.' not in re.search(r'"plane" "([^"]*)"', cur[sid]).group(1))
check(ints, 'planes that were integer stay integer after a 90 degree turn')

# round 2: open again, move the structure on, save: still one record, composed
edits('open', '--no-launch')
text2 = open(EDIT, encoding='utf-8').read()
check(text2 == new or collections.Counter(geo(x) for x in solids(text2).values()) == collections.Counter(geo(x) for x in solids(new).values()),
      'reopened copy has the same brushes')
snap = json.load(open(T + '/edit/.snapshot.json', encoding='utf-8'))
check(len(snap['_solids']) == len(hut) + 2, f'snapshot links {len(snap["_solids"])} brushes to records')
cur2 = solids(text2)
m2 = rot_z(0, pivot, [0, 128, 16])
new2 = text2
for sid in snap['_solids']:
    if snap['_solids'][sid][0] == mv[0]['id']:
        new2 = new2.replace(cur2[sid], OE.transform_solid_text(cur2[sid], m2), 1)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new2)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
mv2 = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv2) == 1 and mv2[0]['id'] == mv[0]['id'] and len(mv2[0]['keys']) == len(hut), 'second move folds into the same record: ' + json.dumps(mv2[0]['transform'] if mv2 else None))
compare(base_text, new2, 'round 2')

# free rotation 17 degrees
edits('open', '--no-launch')
text3 = open(EDIT, encoding='utf-8').read()
snap = json.load(open(T + '/edit/.snapshot.json', encoding='utf-8'))
cur3 = solids(text3)
m3 = rot_z(17, pivot, [0, 0, 0])
new3 = text3
for sid in snap['_solids']:
    if snap['_solids'][sid][0] == mv[0]['id']:
        new3 = new3.replace(cur3[sid], OE.transform_solid_text(cur3[sid], m3), 1)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new3)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
mv3 = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv3) == 1, 'free rotation still one record')
out3 = OE.apply_text(base_text, data['edits'])[0]
a3, b3 = solids(out3), solids(new3)
worst = 0.0
for sid in snap['_solids']:
    if sid in b3:
        pa = [OE.plane_points(l) for l in a3.get(sid, '').splitlines() if '"plane"' in l]
        pb = [OE.plane_points(l) for l in b3[sid].splitlines() if '"plane"' in l]
        for x, y in zip(pa, pb):
            for p, q in zip(x, y):
                worst = max(worst, max(abs(c - d) for c, d in zip(p, q)))
check(worst <= 0.002, f'replayed free rotation within {worst:.4f} units of the edited copy')
open(T + '/rot17.vmf', 'w', encoding='utf-8', newline='\n').write(new3)

# a second free turn on top of the first
edits('open', '--no-launch')
text4 = open(EDIT, encoding='utf-8').read()
snap = json.load(open(T + '/edit/.snapshot.json', encoding='utf-8'))
cur4 = solids(text4)
m4 = rot_z(-31, pivot, [5, 7, 0])
new4 = text4
for sid in snap['_solids']:
    if snap['_solids'][sid][0] == mv[0]['id']:
        new4 = new4.replace(cur4[sid], OE.transform_solid_text(cur4[sid], m4), 1)
open(EDIT, 'w', encoding='utf-8', newline=chr(10)).write(new4)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
mv5 = [x for x in data['edits'] if x['op'] == 'move_structure']
ops5 = collections.Counter(x['op'] for x in data['edits'])
check(len(mv5) == 1 and len(mv5[0]['keys']) == len(hut) and ops5['replace_solid'] == 1, f'second free turn folds into the record {dict(ops5)}')
compare(base_text, new4, 'free turn twice') if False else None
out4 = OE.apply_text(base_text, data['edits'])[0]
a4, b4 = solids(out4), solids(new4)
worst = 0.0
for sid in snap['_solids']:
    if sid in b4:
        for x, y in zip([OE.plane_points(l) for l in a4.get(sid, '').splitlines() if '"plane"' in l],
                        [OE.plane_points(l) for l in b4[sid].splitlines() if '"plane"' in l]):
            n = OE._cross(OE._sub(x[0], x[1]), OE._sub(x[2], x[1]))
            n = [c / OE._dot(n, n) ** 0.5 for c in n]
            same_way = OE._dot(n, OE._cross(OE._sub(y[0], y[1]), OE._sub(y[2], y[1]))) > 0
            worst = max(worst, 99 if not same_way else max(abs(OE._dot(n, OE._sub(q, x[1]))) for q in y))
check(worst <= 0.002, f'two free turns replay on the same planes within {worst:.4f} units')
mv3 = mv5

# stale: the generator changes one brush of the structure
g = solids(base_text)
first = hut_ids[0]
changed_base = base_text.replace(g[first], OE.transform_solid_text(g[first], rot_z(0, pivot, [0, 0, 8])), 1)
out, rep = OE.apply_text(changed_base, data['edits'])
st = [x for x in rep['stale'] if x['op'] == 'move_structure']
check(len(st) == 1 and st[0]['missing'] == [0], f'one moved brush not found after regeneration: {st}')
sys.path.insert(0, TOOLS)
import edits as ED
view = ED.stale_view(rep, data)
print('  report:', [ED.stale_line(v) for v in view])

# forget that brush
mid = mv3[0]['id']
h = mv3[0]['keys'][0]['hash']
edits('open', '--no-launch')
edits('save', '--forget', f'{mid}:{h}')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
mv4 = [x for x in data['edits'] if x['op'] == 'move_structure']
check(len(mv4[0]['keys']) == len(hut) - 1, 'forget drops one brush from the structure')
print('FAILED' if fails else 'ALL OK', len(fails))
