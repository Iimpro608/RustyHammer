"""Brushes edited by the face tool come back the same after replay onto the generator base."""
import re, sys
SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'


def solid(text, sid):
    i = text.index(f'\t\t"id" "{sid}"\n')
    j = text.index('\n\t}\n', i)
    return text[i:j]


def sides(block):
    out = []
    for m in re.finditer(r'side\s*\{(.*?)\n\t\t\}', block, re.S):
        kv = dict(re.findall(r'"(\w+)" "([^"]*)"', m.group(1)))
        out.append((kv.get('material', '').upper(), kv.get('uaxis'), kv.get('vaxis'), kv.get('plane')))
    return out


a = open(SB + '/sb7/saved_by_editor.vmf', encoding='utf-8').read()
b = open(SB + '/sb7/edit/rp_widowsfield_a1.vmf', encoding='utf-8').read()
bad = 0
for sid in sys.argv[1:]:
    # replace_solid may give the brush a new id; find it by the first plane
    sa = sides(solid(a, sid))
    plane = sa[0][3]
    k = b.index(f'"plane" "{plane}"')
    blk = b[b.rindex('\tsolid\n', 0, k):b.index('\n\t}\n', k)]
    sb = sides(blk)
    same = sa == sb
    bad += not same
    print('ok  ' if same else 'FAIL', sid, sa[0][:3])
    if not same:
        for x, y in zip(sa, sb):
            if x != y:
                print('   ', x, '\n   ', y)
print('ALL OK' if not bad else 'FAILS', bad)
