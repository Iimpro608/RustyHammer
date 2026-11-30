"""Built parts through the generator's path, on a sandbox copy of Widows Field: the editor opens the working
copy, a room and a lone wall are built, the save records them with edits.py into a sandbox owner edits
file, and owner_edits.apply_text replays them onto the generator output. The replay must give the same
brushes as the saved copy, keep rh_part on its func_detail entities, and open again as the same parts.
usage: h_replay.py"""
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
    return sorted((p['kind'], json.dumps(p.get('a', p.get('poly')))) for p in ed.house(op='info')['parts'])


install_copy()
ed = Ed('hrp', args=(EDIT,))
try:
    ed.wait_loaded(timeout=900)
    # these checks are about walls in the ground; the plinth has h_plinth.py
    ed.house(op='settings', plinth=False)
    time.sleep(2)
    built = None
    for dx, dy in [(384, 384), (-512, 384), (384, -512), (-512, -512), (900, 0), (0, 900)]:
        a, b = [sx + dx, sy + dy], [sx + dx + 256, sy + dy + 192]
        try:
            res = ed.house(op='room', a=a, b=b)
            built = (a, b, res)
            break
        except RuntimeError as e:
            print('  room at', a, 'refused:', e)
    check(built is not None, f'a room built near the player start: {built and built[2]}')
    if built:
        a, b, _ = built
        ed.house(op='wall', a=[b[0] + 128, a[1]], b=[b[0] + 128, b[1] + 128])
    before = parts(ed)
    check(len(before) == 7, f'room + wall = 7 parts: {len(before)}')
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=30)
    for _ in range(60):
        if os.path.exists(E['WF_OWNER_EDITS']):
            break
        time.sleep(0.5)
    time.sleep(2)
finally:
    ed.stop()

data = json.load(open(E['WF_OWNER_EDITS'], encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
adds = [x for x in data['edits'] if x['op'] == 'add_solid']
check(set(ops) == {'add_solid'} and len(adds) == 7, f'only add_solid records, one per brush: {dict(ops)}')
check(all('rh_part' in json.dumps(x.get('entity')) for x in adds), 'every record carries the rh_part key with its entity')
saved = open(EDIT, encoding='utf-8').read()
out, rep = OE.apply_text(base_text, data['edits'])
ga = collections.Counter(geo(x) for x in solids(out).values())
gb = collections.Counter(geo(x) for x in solids(saved).values())
check(ga == gb, f'replay gives the saved brushes ({sum(ga.values())} vs {sum(gb.values())})')
check(not rep.get('stale'), f'nothing stale: {rep.get("stale")}')
check(out.count('"rh_part"') == 7 and out.count('"classname" "func_detail"') >= 7, f'replayed file has 7 rh_part func_detail entities ({out.count(chr(34) + "rh_part" + chr(34))})')
RP = W + '/maps/h_replay_out.vmf'
open(RP, 'w', encoding='utf-8', newline='\n').write(out)
ed = Ed('hrp2', args=(RP,))
try:
    ed.wait_loaded(timeout=900)
    time.sleep(1)
    after = parts(ed)
    check(after == before, f'the replayed map opens with the same parts: {len(after)}')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
