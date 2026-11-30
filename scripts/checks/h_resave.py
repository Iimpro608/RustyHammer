"""Built parts edited over several sessions, through the generator's path on a sandbox copy of Widows Field:
session 1 builds a room with a door and its leaf and saves; sessions 2 and 3 reopen the edit copy, move a
wall and the door and save again. Re-editing a part removes owner-added solids and adds new ones, so the
owner edits file must keep one current add per brush (and one add per leaf prop) — never a growing chain
of remove + add. The final replay onto the generator output must give the saved brushes and parts.
usage: h_resave.py"""
import collections, json, os, re, shutil, subprocess, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

GEN = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
E = env()
for k in ('WF_EDIT_DIR', 'WF_OUT_DIR', 'WF_OWNER_EDITS', 'WF_EDIT_BASE'):
    os.environ[k] = E[k]
sys.path[:0] = [GEN, TOOLS]
import owner_edits as OE

for d in (E['WF_EDIT_DIR'], E['WF_EDIT_BASE'], E['WF_OUT_DIR']):
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
if os.path.exists(E['WF_OWNER_EDITS']):
    os.remove(E['WF_OWNER_EDITS'])
shutil.copyfile(r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf', E['WF_EDIT_BASE'] + '/rp_widowsfield_a1.gen.vmf')
r = subprocess.run([sys.executable, TOOLS + '/edits.py', 'open', '--no-launch'], capture_output=True, text=True, encoding='utf-8', env=E)
check(r.returncode == 0, f'edits.py open in the sandbox: {r.returncode} {r.stderr.strip()[-200:]}')
EDIT = E['WF_EDIT_DIR'] + '/rp_widowsfield_a1.vmf'
base_text = open(E['WF_EDIT_BASE'] + '/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
m = re.search(r'"classname" "info_player_start".*?"origin" "([-\d.]+) ([-\d.]+) ([-\d.]+)"', base_text, re.S) or \
    re.search(r'"origin" "([-\d.]+) ([-\d.]+) ([-\d.]+)"[^}]*"classname" "info_player_start"', base_text, re.S)
sx, sy = (round(float(m.group(1)) / 16) * 16, round(float(m.group(2)) / 16) * 16) if m else (0, 0)


def solids(text):
    out = {}
    for name, raw in OE.split_top(text):
        if name in ('world', 'entity'):
            for a, b in OE.solid_spans(raw):
                out[re.search(r'"id" "(\d+)"', raw[a:b]).group(1)] = raw[a:b]
    return out


def geo(raw):
    return OE.solid_key(OE.parse_block(raw.splitlines(), 0)[0])['hash']


def parts(ed):
    i = ed.house(op='info')
    return sorted((p['kind'], json.dumps(p.get('a', p.get('poly'))), json.dumps(p.get('ops'))) for p in i['parts']), sorted(l['tag'] for l in i['leaves'])


def save(ed):
    t0 = os.path.getmtime(E['WF_OWNER_EDITS']) if os.path.exists(E['WF_OWNER_EDITS']) else 0
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=30)
    for _ in range(120):
        if os.path.exists(E['WF_OWNER_EDITS']) and os.path.getmtime(E['WF_OWNER_EDITS']) > t0:
            break
        time.sleep(0.5)
    time.sleep(2)


def records():
    d = json.load(open(E['WF_OWNER_EDITS'], encoding='utf-8'))['edits']
    return d, collections.Counter(x['op'] for x in d)


def south(ed, y, upper=False):
    ws = [p for p in ed.house(op='info')['parts'] if p['kind'] == 'wall' and p['a'][1] == y and p['b'][1] == y]
    return (max if upper else min)(ws, key=lambda p: p['base'])


install_copy()
counts = []
ed = Ed('hrs1', args=(EDIT,))
try:
    ed.wait_loaded(timeout=900)
    time.sleep(2)
    built = None
    for dx, dy in [(384, 384), (-512, 384), (384, -512), (-512, -512), (900, 0), (0, 900)]:
        a, b = [sx + dx, sy + dy], [sx + dx + 320, sy + dy + 256]
        try:
            ed.house(op='room', a=a, b=b)
            built = (a, b)
            break
        except RuntimeError as e:
            print('  room at', a, 'refused:', e)
    check(built is not None, f'a room near the player start: {built}')
    a, b = built
    w = south(ed, a[1])
    ed.house(op='opening', ent=w['ent'], u=128, kind='door', leaf=True)
    check(len(ed.house(op='info')['leaves']) == 1, 'door with its leaf')
    # a storey right above it, with a door at the same place: the two leaves must not take each other
    ed.house(op='settings', level=w['top'])
    ed.house(op='room', a=a, b=b)
    ed.house(op='settings', clear_level=True)
    up = south(ed, a[1], upper=True)
    ed.house(op='opening', ent=up['ent'], u=128, kind='door', leaf=True)
    lv = ed.house(op='info')['leaves']
    check(up['base'] > w['base'] and len(lv) == 2 and len({l['tag'] for l in lv}) == 2, f'stacked doors keep a leaf each: {[l["tag"] for l in lv]}')
    save(ed)
    d, c = records()
    counts.append(c)
    print('  session 1:', dict(c))
finally:
    ed.stop()

for n, by in ((2, 32), (3, -16)):
    ed = Ed(f'hrs{n}', args=(EDIT,))
    try:
        ed.wait_loaded(timeout=900)
        time.sleep(2)
        ps = ed.house(op='info')['parts']
        east = max((p for p in ps if p['kind'] == 'wall' and p['a'][0] == p['b'][0]), key=lambda p: p['a'][0])
        ed.house(op='move_wall', ent=east['ent'], by=by)
        w = south(ed, a[1])
        ed.house(op='move_opening', ent=w['ent'], idx=0, u=w['ops'][0]['at'] + 16)
        save(ed)
        d, c = records()
        counts.append(c)
        print(f'  session {n}:', dict(c))
        before = parts(ed)
    finally:
        ed.stop()

check(all(c == counts[0] for c in counts), f'record count stays the same across sessions: {[dict(c) for c in counts]}')
check(set(counts[-1]) <= {'add_solid', 'add'}, f'only adds, no remove/replace chain: {dict(counts[-1])}')
saved = open(EDIT, encoding='utf-8').read()
d, _ = records()
out, rep = OE.apply_text(base_text, d)
ga = collections.Counter(geo(x) for x in solids(out).values())
gb = collections.Counter(geo(x) for x in solids(saved).values())
check(ga == gb, f'replay gives the saved brushes ({sum(ga.values())} vs {sum(gb.values())})')
check(not rep.get('stale'), f'nothing stale: {rep.get("stale")}')
check(out.count('"rh_leaf"') == 2, f'two leaf props after replay: {out.count(chr(34) + "rh_leaf" + chr(34))}')
RP = W + '/maps/h_resave_out.vmf'
open(RP, 'w', encoding='utf-8', newline='\n').write(out)
ed = Ed('hrs4', args=(RP,))
try:
    ed.wait_loaded(timeout=900)
    time.sleep(1)
    after = parts(ed)
    check(after == before, f'the replayed map opens with the same parts and leaves: {len(after[0])} parts, {after[1]}')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
