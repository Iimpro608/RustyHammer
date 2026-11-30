"""water_level replay on generator outputs where the wrong water is at hand (review N06). The record is the river
raised in sbter/water.vmf (t4w.py), and one for the river lowered by 40.
  - the generator already has the river at the new level and a pond at the old level 300 units from the point:
    applied, the pond is not touched;
  - another water material on the river: stale, nothing moves;
  - another record already changed one river brush: stale, the river is not half moved;
  - lowered by 40, but the generator made one river brush only 16 deep: stale, no top below its bottom;
  - the river gone, two ponds at the old level near the point, neither over it: stale (ambiguous).
usage: python rt_water2.py <tools dir with the patched edits.py and owner_edits.py>"""
import json, math, os, sys

S = os.environ.get('TER_SB') or 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbter'
TOOLS = sys.argv[1]
os.environ['WF_EDIT_DIR'] = S + '/rt/edit'
os.environ['WF_OUT_DIR'] = S + '/rt/out'
os.environ['WF_EDIT_BASE'] = S + '/rt/base'
os.environ['WF_OWNER_EDITS'] = S + '/rt/owner_edits.json'
sys.path.insert(0, TOOLS)
sys.path.insert(1, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import owner_edits as OE
import edits as ED
sys.path.insert(0, os.path.dirname(__file__))
from t4lib import water_boxes

assert os.path.dirname(os.path.abspath(OE.__file__)) == os.path.abspath(TOOLS), OE.__file__
FAILS = []


def check(ok, what):
    print('ok  ' if ok else 'FAIL', what)
    if not ok:
        FAILS.append(what)


BASE = S + '/pristine/rp_widowsfield_a1.vmf'
meta = json.load(open(S + '/water.json'))
base_text = open(BASE, encoding='utf-8').read()
river = sorted(meta['river'])
wb = water_boxes(base_text)
old_top = round(wb[river[0]][1][2], 3)


def blk_span(text, sid):
    i0 = text.index(f'\n\tsolid\n\t{{\n\t\t"id" "{sid}"\n')
    return i0, text.index('\n\t}\n', i0) + 3


def each_river(text, fn):
    for sid in river:
        a, b = blk_span(text, sid)
        text = text[:a] + fn(sid, text[a:b]) + text[b:]
    return text


def record(by):
    own = f'{S}/rt/w2_{by}.vmf'
    os.makedirs(os.path.dirname(own), exist_ok=True)
    open(own, 'w', encoding='utf-8', newline='\n').write(each_river(base_text, lambda s, t: OE.shift_top(t, old_top, old_top + by)))
    data = dict(version=1, next=1, edits=[])
    ED.diff(BASE, own, {}, data)
    return data, next(r for r in data['edits'] if r['op'] == 'water_level')


def box_text(sid, lo, hi, mat):
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    f = OE.fmt
    planes = [f'({f(x0)} {f(y1)} {f(z1)}) ({f(x1)} {f(y1)} {f(z1)}) ({f(x1)} {f(y0)} {f(z1)})',
              f'({f(x0)} {f(y0)} {f(z0)}) ({f(x1)} {f(y0)} {f(z0)}) ({f(x1)} {f(y1)} {f(z0)})',
              f'({f(x0)} {f(y1)} {f(z1)}) ({f(x0)} {f(y0)} {f(z1)}) ({f(x0)} {f(y0)} {f(z0)})',
              f'({f(x1)} {f(y1)} {f(z0)}) ({f(x1)} {f(y0)} {f(z0)}) ({f(x1)} {f(y0)} {f(z1)})',
              f'({f(x1)} {f(y1)} {f(z1)}) ({f(x0)} {f(y1)} {f(z1)}) ({f(x0)} {f(y1)} {f(z0)})',
              f'({f(x1)} {f(y0)} {f(z0)}) ({f(x0)} {f(y0)} {f(z0)}) ({f(x0)} {f(y0)} {f(z1)})']
    out = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
    for k, p in enumerate(planes):
        out += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid + 1 + k}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{mat if k == 0 else "TOOLS/TOOLSNODRAW"}"\n'
                f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')
    return out + '\t}\n'


def add_world(text, blocks):
    at = text.index('\n}\n', text.index('\nworld\n')) + 1
    return text[:at] + ''.join(blocks) + text[at:]


def pond_spots(pt, n, avoid):
    """n 64×64 spots 250..450 from the point, clear of every water box in `avoid` and of each other."""
    out = []
    for r in (300, 250, 350, 400, 450):
        for k in range(16):
            a = k * math.pi / 8
            x, y = pt[0] + r * math.cos(a), pt[1] + r * math.sin(a)
            lo, hi = [round(x - 32), round(y - 32)], [round(x + 32), round(y + 32)]
            clear = all(not (lo[0] <= b[1][0] + 8 and b[0][0] <= hi[0] + 8 and lo[1] <= b[1][1] + 8 and b[0][1] <= hi[1] + 8)
                        for b in avoid + [(q[0], q[1]) for q in out])
            if clear:
                out.append((lo, hi))
                if len(out) == n:
                    return out
    raise RuntimeError('no room for the ponds')


def tops(text, ids):
    w = water_boxes(text)
    return sorted({round(w[i][1][2], 3) for i in ids if i in w})


up, wl = record(32)
mat = wl['material']
print('record:', {k: wl[k] for k in ('point', 'old', 'new', 'material')})
river_boxes = [(wb[i][0], wb[i][1]) for i in river]
NID = 990500

# already at the new level and cut back off the point (no key hit, no water over the point); a pond at the old
# level in the freed room
big = max(river, key=lambda k: (wb[k][1][0] - wb[k][0][0]) * (wb[k][1][1] - wb[k][0][1]))
cut = round(wl['point'][0] - 128)
gen = each_river(base_text, lambda s, t: OE.shift_top(t, old_top, old_top + 32))
a, b = blk_span(gen, big)
gen = gen[:a] + gen[a:b].replace(f'({OE.fmt(wb[big][1][0])} ', f'({cut} ') + gen[b:]
assert water_boxes(gen)[big][1][0] == cut
spot = pond_spots(wl['point'], 1, [(v[0], v[1]) for v in water_boxes(gen).values()])[0]
gen = add_world(gen, [box_text(NID, [spot[0][0], spot[0][1], old_top - 48], [spot[1][0], spot[1][1], old_top], mat)])
new, r = OE.apply_text(gen, up['edits'])
check(not r['stale'] and tops(new, river) == [wl['new']] and tops(new, [NID]) == [old_top],
      f'river already up, pond at the old level 300 away: applied, pond kept at {tops(new, [NID])}')

# another water material on the river
gen = each_river(base_text, lambda s, t: t.replace(f'"material" "{mat}"', '"material" "NATURE/WATER_DAM02"'))
assert gen != base_text
new, r = OE.apply_text(gen, up['edits'])
check([s.get('reason') for s in r['stale']] == ['material'] and new == gen, f'another material: stale, nothing moves ({[s.get("reason") for s in r["stale"]]})')

# another record changed one river brush first
one = river[len(river) // 2]
a, b = blk_span(base_text, one)
blk = OE.parse_block(base_text[a:b].strip('\n').splitlines(), 0)[0]
other = dict(id='x1', op='replace_solid', key=OE.solid_key(blk), solid=OE.solid_record(OE.parse_block(OE.shift_top(base_text[a:b], old_top, old_top + 8).strip('\n').splitlines(), 0)[0]))
new, r = OE.apply_text(base_text, [other] + up['edits'])
river_rest = [i for i in river if i != one]
check([s.get('reason') for s in r['stale']] == ['partial'] and tops(new, river_rest) == [old_top],
      f'one brush taken by another record: stale, the rest not moved ({tops(new, river_rest)})')

# lowered by 40; the generator made one brush only 16 deep
down, wld = record(-40)
shallow = next(i for i in river if wb[i][1][2] - wb[i][0][2] > 41 and OE.solid_key(OE.parse_block(base_text[slice(*blk_span(base_text, i))].strip('\n').splitlines(), 0)[0])['hash'] != wld['key']['hash'])
lo_z = OE.fmt(wb[shallow][0][2])
a, b = blk_span(base_text, shallow)
gen = base_text[:a] + base_text[a:b].replace(f' {lo_z})', f' {OE.fmt(old_top - 16)})') + base_text[b:]
assert water_boxes(gen)[shallow][0][2] == old_top - 16
new, r = OE.apply_text(gen, down['edits'])
check([s.get('reason') for s in r['stale']] == ['bottom'] and new == gen, f'lowered 40 onto a 16-deep brush: stale, nothing moves ({[s.get("reason") for s in r["stale"]]})')

# the river gone, two ponds near the point
gen = base_text
for sid in sorted(river, key=lambda s: -blk_span(base_text, s)[0]):
    a, b = blk_span(gen, sid)
    gen = gen[:a] + gen[b:]
others = [(v[0], v[1]) for k, v in wb.items() if k not in river]
spots = pond_spots(wl['point'], 2, others)
gen = add_world(gen, [box_text(NID + 10 * k, [lo[0], lo[1], old_top - 48], [hi[0], hi[1], old_top], mat) for k, (lo, hi) in enumerate(spots)])
new, r = OE.apply_text(gen, up['edits'])
check([s.get('reason') for s in r['stale']] == ['ambiguous'] and new == gen, f'two ponds near, none over the point: stale ({[s.get("reason") for s in r["stale"]]})')
print('  ', ED.stale_line(r['stale'][0]) if r['stale'] else '')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
