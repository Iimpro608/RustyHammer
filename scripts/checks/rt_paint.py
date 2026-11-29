"""«Красить» across regeneration, without the editor: sbter/painted.vmf (saved by t5p.py: two faces swapped to another
blend material and painted, a third painted in place) is folded by edits.py's diff against the pristine map and
replayed by owner_edits.py on it.
Also takes another saved map as the second argument (sbter/autopainted.vmf from t5a.py).
usage: python rt_paint.py <tools dir with the patched edits.py and owner_edits.py> [map]"""
import collections, os, re, sys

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

assert os.path.dirname(os.path.abspath(OE.__file__)) == os.path.abspath(TOOLS), OE.__file__
FAILS = []


def check(ok, what):
    print('ok  ' if ok else 'FAIL', what)
    if not ok:
        FAILS.append(what)


BASE, OWN = S + '/pristine/rp_widowsfield_a1.vmf', sys.argv[2] if len(sys.argv) > 2 else S + '/painted.vmf'
own_t5p = len(sys.argv) <= 2
base_text, own_text = open(BASE, encoding='utf-8').read(), open(OWN, encoding='utf-8').read()
mats = lambda t: collections.Counter(m.upper() for m in re.findall(r'"material" "(WIDOWSFIELD/[A-Z_]+)"', t))
print('materials changed:', {k: mats(own_text)[k] - mats(base_text)[k] for k in set(mats(own_text)) | set(mats(base_text)) if mats(own_text)[k] != mats(base_text)[k]})
data = dict(version=1, next=1, edits=[])
rep = ED.diff(BASE, OWN, {}, data)
ops = collections.Counter(r['op'] for r in data['edits'])
print('records:', dict(ops), 'warnings:', rep['warnings'])
if own_t5p:
    check(ops.get('replace_solid', 0) == 2 and ops.get('disp_edit', 0) >= 1 and set(ops) == {'replace_solid', 'disp_edit'},
          'two faces with another blend: whole brushes held to their terrain; painted in place: reshape records')
else:
    check(ops and set(ops) <= {'replace_solid', 'disp_edit', 'change', 'add'} and not rep['warnings'], 'reshaped or painted terrain: terrain records (and things the check placed or that followed the ground), no warnings')
check(all(r.get('disp_base') for r in data['edits'] if r['op'] == 'replace_solid'), 'the whole-brush records carry the generator terrain they replace')
new, r = OE.apply_text(base_text, data['edits'])
check(not r['stale'], f'replay: nothing stale ({r["applied"]})')
check(new.encode('utf-8') == open(OWN, 'rb').read(), 'replay: the file byte for byte (raw bytes)')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
