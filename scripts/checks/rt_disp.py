"""Faces made into terrain across regeneration, without the editor: sbter/made.vmf (saved by t3.py after «Сшить»:
a box top cut into two squares of terrain, a second box top made into terrain, the border sewn) is folded by
edits.py's diff against the map t3 started from (sbter/made_base.vmf) and replayed by owner_edits.py on it.
usage: python rt_disp.py <tools dir with the patched edits.py and owner_edits.py>"""
import collections, os, sys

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


BASE, OWN = S + '/made_base.vmf', S + '/made.vmf'
base_text, own_text = open(BASE, encoding='utf-8').read(), open(OWN, encoding='utf-8').read()
data = dict(version=1, next=1, edits=[])
rep = ED.diff(BASE, OWN, {}, data)
ops = collections.Counter(r['op'] for r in data['edits'])
print('records:', dict(ops), 'warnings:', rep['warnings'])
check(ops == {'replace_solid': 2, 'add_solid': 1}, 'two boxes changed, one square added')
check(all(any('dispinfo' in s for s in r['solid']['sides']) for r in data['edits']), 'every record carries its terrain')
new, r = OE.apply_text(base_text, data['edits'])
check(not r['stale'], f'replay: nothing stale ({r["applied"]})')
check(new == own_text, 'replay: the file byte for byte')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
