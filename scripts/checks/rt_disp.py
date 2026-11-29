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


def raw(path):
    return open(path, 'rb').read()


def same(text, path):
    """What owner_edits.apply() would write for `text` (it writes str as UTF-8, LF untouched) against the file's bytes."""
    return text.encode('utf-8') == raw(path)


BASE, OWN = S + '/made_base.vmf', S + '/made.vmf'
base_text, own_text = open(BASE, encoding='utf-8').read(), open(OWN, encoding='utf-8').read()
data = dict(version=1, next=1, edits=[])
rep = ED.diff(BASE, OWN, {}, data)
ops = collections.Counter(r['op'] for r in data['edits'])
print('records:', dict(ops), 'warnings:', rep['warnings'])
check(ops == {'replace_solid': 2} and sorted(len(r.get('parts') or []) for r in data['edits']) == [0, 1],
      'two boxes changed; the second square of the cut one is a part of its record')
check(all(any('dispinfo' in s for s in x['sides']) for r in data['edits'] for x in [r['solid']] + (r.get('parts') or [])),
      'every record and part carries its terrain')
new, r = OE.apply_text(base_text, data['edits'])
check(not r['stale'], f'replay: nothing stale ({r["applied"]})')
check(same(new, OWN), 'replay: the file byte for byte (raw bytes)')

# box B made into terrain and saved, then its terrain taken off and saved: with the generator's base at hand the
# replace_solid record goes away instead of holding a copy of the generator's brush
B = 990008
os.makedirs(S + '/rt/base', exist_ok=True)
open(ED.BASE, 'w', encoding='utf-8', newline='\n').write(base_text)
ED._GEN.clear()


def span(t, sid):
    a = t.index(f'\n\tsolid\n\t{{\n\t\t"id" "{sid}"\n')
    return a, t.index('\n\t}\n', a) + 3


a0, b0 = span(base_text, B)
a1, b1 = span(own_text, B)
with_disp = base_text[:a0] + own_text[a1:b1] + base_text[b0:]
assert with_disp != base_text
one, back = S + '/rt/b_disp.vmf', S + '/rt/b_back.vmf'
open(one, 'w', encoding='utf-8', newline='\n').write(with_disp)
open(back, 'w', encoding='utf-8', newline='\n').write(base_text)
inc = dict(version=1, next=1, edits=[])
rp = ED.diff(BASE, one, {}, inc)
check([r['op'] for r in inc['edits']] == ['replace_solid'], 'B with terrain: one replace_solid')
ED.diff(one, back, rp['idmap'], inc)
check(inc['edits'] == [], f'B back to the generator\'s brush: the record is dropped ({[r["op"] for r in inc["edits"]]})')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
