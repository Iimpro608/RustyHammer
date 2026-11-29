"""Brushes moved from a func_detail into a new func_brush («Отдельной моделью») are saved as one to_entity record
and replay onto the generator output; copies only.

  1. the move saves as one to_entity record, not remove_solid + add_solid;
  2. replayed, every brush is back in an entity of the same class, and the replay compiles like the edited copy;
  3. a second save with nothing changed keeps the records as they are;
  5. undo right after the save (the brushes back in their func_detail) leaves no brush records at all;
  4. a brush of the model reshaped afterwards stays in that model (remove_solid + add_solid tied to the record).

usage: python opt_retie.py [dir with the edits.py / owner_edits.py to test; default the sandbox patched copies]"""
import json, os, re, shutil, subprocess, sys
from collections import Counter
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as L
from optlib import check, done

TOOLS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
GEN = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
GEN_VMF = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'
PY = sys.argv[1] if len(sys.argv) > 1 else L.W + '/pyfix'
# run through the sandbox stand-in, which imports the owner_edits under test before hcommon puts gen/ first
WRAP = L.W + '/edits_wrap.py'
sys.path[:0] = [PY, GEN, TOOLS]
import owner_edits as OE

T = L.W + '/retie'
if os.path.exists(T):
    shutil.rmtree(T)
os.makedirs(T + '/base')
shutil.copyfile(GEN_VMF, T + '/base/rp_widowsfield_a1.gen.vmf')
ENV = dict(os.environ, WF_EDIT_DIR=T + '/edit', WF_OUT_DIR=T + '/out', WF_OWNER_EDITS=T + '/oe.json', WF_EDIT_BASE=T + '/base',
           PYTHONIOENCODING='utf-8', OPT_PY=PY)
EDIT = T + '/edit/rp_widowsfield_a1.vmf'
BOX = (9013, 8956, 9803, 9492)          # the heaviest house of rp_widowsfield_a1
KEYS = [('spawnflags', '2'), ('Solidity', '2'), ('solidbsp', '0'), ('vrad_brush_cast_shadows', '1')]


def edits(*a):
    r = subprocess.run([sys.executable, WRAP, *a], capture_output=True, text=True, encoding='utf-8', env=ENV)
    print('  edits.py', *a, '->', r.returncode, (r.stdout + r.stderr).strip()[-200:].replace('\n', ' | '))
    return r


def records():
    return json.load(open(T + '/oe.json', encoding='utf-8'))['edits'] if os.path.exists(T + '/oe.json') else []


def ops(recs):
    return dict(Counter(r['op'] for r in recs))


def owned(text):
    """Counter of (class of the owner, brush hash) over every brush of the map."""
    out = Counter()
    for name, raw in OE.split_top(text):
        if name not in ('world', 'entity'):
            continue
        cls = re.search(r'^\t"classname" "([^"]*)"', raw, re.M)
        cls = cls.group(1) if cls else name
        for a, b in OE.solid_spans(raw):
            blk = OE.parse_block(raw[a:b].strip('\n').splitlines(), 0)[0]
            out[(cls, OE.solid_key(blk)['hash'])] += 1
    return out


def take_house(text):
    """The editor's move: the house's brushes out of their func_detail, renumbered, into a new func_brush."""
    ids = [int(x) for x in re.findall(r'"id" "(\d+)"', text)]
    nxt = max(ids) + 1
    top = OE.split_top(text)
    moved, out = [], []
    src_kv = None
    for name, raw in top:
        if name == 'entity' and '"classname" "func_detail"' in raw:
            cut = []
            for a, b in OE.solid_spans(raw):
                pts = OE.plane_points(' '.join(re.findall(r'"plane" "([^"]*)"', raw[a:b])))
                cx = (min(p[0] for p in pts) + max(p[0] for p in pts)) / 2
                cy = (min(p[1] for p in pts) + max(p[1] for p in pts)) / 2
                if BOX[0] <= cx <= BOX[2] and BOX[1] <= cy <= BOX[3]:
                    cut.append((a, b))
            if cut:
                if src_kv is None:
                    src_kv = [kv for kv in re.findall(r'^\t"([^"]*)" "([^"]*)"$', raw[:raw.index('\tsolid')], re.M) if kv[0] not in ('id', 'classname')]
                for a, b in cut:
                    def renum(m):
                        nonlocal nxt
                        nxt += 1
                        return f'"id" "{nxt - 1}"'
                    moved.append(re.sub(r'"id" "\d+"', renum, raw[a:b]))
                for a, b in reversed(cut):
                    raw = raw[:a] + raw[b:]
                if not OE.solid_spans(raw):
                    continue
        out.append((name, raw))
    eid = nxt
    kv = [('classname', 'func_brush')] + src_kv + [k for k in KEYS if k[0] not in {x[0] for x in src_kv}]
    ent = 'entity\n{\n' + f'\t"id" "{eid}"\n' + ''.join(f'\t"{k}" "{v}"\n' for k, v in kv) + ''.join(moved) + '}\n'
    res = ''.join(raw if raw.endswith('\n') else raw + '\n' for _, raw in out if True)
    cam = res.index('cameras\n{') if 'cameras\n{' in res else len(res)
    return res[:cam] + ent + res[cam:], len(moved)


def replayed():
    base = open(T + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
    return OE.apply_text(base, records())


r = edits('open', '--no-launch')
check(r.returncode == 0, 'working copy made by edits.py open')
t0 = open(EDIT, encoding='utf-8').read()

# 1
t1, n = take_house(t0)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(t1)
edits('save')
recs = records()
te = [x for x in recs if x['op'] == 'to_entity']
check(n > 100 and ops(recs) == {'to_entity': 1} and len(te[0]['keys']) == n and dict(te[0]['entity']['kv']).get('classname') == 'func_brush',
      f'{n} brushes moved: saved as {ops(recs)}')

# 2
out, rep = replayed()
check(not rep['stale'] and owned(out) == owned(t1), f"replay puts every brush in an entity of the same class (stale {len(rep['stale'])}, differ {sum((owned(out) - owned(t1)).values())})")
open(T + '/replayed.vmf', 'w', encoding='utf-8', newline='\n').write(out)
la, leak_a, _, _ = L.compile_vmf(T + '/replayed.vmf', T + '/cmp', 'replayed')
lb, leak_b, _, _ = L.compile_vmf(EDIT, T + '/cmp', 'edited')
check(la and lb and not leak_a and not leak_b and all(la[k] == lb[k] for k in ('primindices', 'faces', 'vertexes', 'models', 'brushes')),
      f"replay compiles like the edited copy: seams {la and la['primindices']} / {lb and lb['primindices']}, models {la and la['models']} / {lb and lb['models']}")

# 3
before = open(T + '/oe.json', encoding='utf-8').read()
edits('save')
after = json.load(open(T + '/oe.json', encoding='utf-8'))
check([x for x in after['edits']] == json.loads(before)['edits'], 'a save with nothing changed keeps the records')

# 5: undo right after the save (Ctrl+Z, Ctrl+S)
open(EDIT, 'w', encoding='utf-8', newline='\n').write(t0)
edits('save')
recs = records()
check(not [x for x in recs if x['op'] in OE.BRUSH_OPS], f'undo after a save leaves no brush records: {ops(recs)}')
out, rep = replayed()
check(owned(out) == owned(t0), 'and the replay is the generator map again')
# and the move made again for step 4
open(EDIT, 'w', encoding='utf-8', newline='\n').write(t1)
edits('save')
check(ops(records()) == {'to_entity': 1}, 'made again: one to_entity record')

# 4: one brush of the model raised by 16 units
t2 = t1
i = t2.index('"classname" "func_brush"')
m = re.search(r'\tsolid\n\t\{\n.*?\n\t\}\n', t2[i:], re.S)
a, b = i + m.start(), i + m.end()
up = re.sub(r'\(([-\d.e]+) ([-\d.e]+) ([-\d.e]+)\)', lambda q: f'({q.group(1)} {q.group(2)} {OE.fmt(float(q.group(3)) + 16)})', t2[a:b])
t2 = t2[:a] + up + t2[b:]
open(EDIT, 'w', encoding='utf-8', newline='\n').write(t2)
edits('save')
recs = records()
te = [x for x in recs if x['op'] == 'to_entity']
adds = [x for x in recs if x['op'] == 'add_solid']
check(ops(recs) == {'to_entity': 1, 'remove_solid': 1, 'add_solid': 1} and len(te[0]['keys']) == n - 1 and adds[0].get('entity_ref') == te[0]['id'],
      f'a reshaped brush of the model: {ops(recs)}, list {len(te[0]["keys"])}, tied to the record: {adds and adds[0].get("entity_ref") == te[0]["id"]}')
out, rep = replayed()
check(not rep['stale'] and owned(out) == owned(t2) and out.count('"classname" "func_brush"') == 1, 'replay: the reshaped brush is in the same func_brush')

done()
