"""One record per water level change: `water_level` instead of a replace_solid for every brush of the body.
- owner_edits.py: the op and its replay. The body is found by the key of its largest brush, else by a point inside it
  at the old level, else by the water brush at the old level nearest that point (within 512); every water brush
  connected to it (boxes touching within 1 unit) gets its top moved by new - old. Brushes other records took are
  left alone (the records run after the other brush records). Nothing at the old level but water at the new one
  there: counted as applied. Nothing at either: stale, the record is kept.
- edits.py: brushes whose only change is the top of a water brush moving by one amount are grouped into bodies
  (touching boxes) and folded into one record, or into the record they already came from (which is dropped when
  the level is back at the generator's). A brush of such a body changed in any other way becomes a replace_solid /
  remove_solid keyed by its generator shape. The old 99-replace_solid records replay as before.
Goes on top of disp_edit_edits.py, disp_edit_owner_edits.py and disp_solids.py.
usage: python water_level.py <edits.py> <owner_edits.py>   (each rewritten in place; a second run changes nothing)"""
import sys


def patch(p, pairs):
    s = open(p, encoding='utf-8', newline='').read()
    crlf = '\r\n' in s
    s = s.replace('\r\n', '\n')
    for a, b in pairs:
        if b in s:
            continue
        assert s.count(a) == 1, (p, a[:80])
        s = s.replace(a, b)
    if crlf:
        s = s.replace('\n', '\r\n')
    open(p, 'w', encoding='utf-8', newline='').write(s)
    print('ok', p)


EDITS, OWNER = sys.argv[1], sys.argv[2]

OWNER_FUNCS = '''WATER_TOUCH = 1.0
WATER_NEAR = 512.0


def is_water(blk):
    """A water brush, as the editor's «Вода» layer: some side's material says water or liquid; no terrain."""
    sides = blk.sub('side')
    if any(s.sub('dispinfo') for s in sides):
        return False
    return any('water' in s.get('material', '').lower() or 'liquid' in s.get('material', '').lower() for s in sides)


def solid_box(blk):
    pts = [p for s in blk.sub('side') for p in plane_points(s.get('plane', ''))]
    return [min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)]


def _pt(v):
    # as the editor writes plane points
    if abs(v - round(v)) < 1e-6:
        return str(int(round(v)))
    return f'{v:.3f}'.rstrip('0').rstrip('.')


def shift_top(raw, top, to):
    """The solid text with every plane-point z equal to `top` (within 0.01) set to `to`."""
    out = []
    for line in raw.splitlines(keepends=True):
        at = line.find('"plane" "')
        if at < 0:
            out.append(line)
            continue
        head, rest = line[:at + 9], line[at + 9:]
        end = rest.find('"')
        pts = []
        for p in rest[:end].split('(')[1:]:
            c = [float(x) for x in p.split(')')[0].split()]
            if abs(c[2] - top) < 0.01:
                c[2] = to
            pts.append('(' + ' '.join(_pt(x) for x in c) + ')')
        out.append(head + ' '.join(pts) + rest[end:])
    return ''.join(out)


def boxes_touch(a, b, tol=WATER_TOUCH):
    return all(a[0][k] <= b[1][k] + tol and b[0][k] <= a[1][k] + tol for k in range(3))


def _water_levels(idx, top, levels, repl, ids, done, stale):
    """water_level records, after the other brush records."""
    if not levels:
        return
    water = [i for i, it in enumerate(idx.items) if is_water(it['block'])]
    box = {i: solid_box(idx.items[i]['block']) for i in water}

    def body(seed):
        seen, todo = {seed}, [seed]
        while todo:
            a = todo.pop()
            for o in water:
                if o not in seen and boxes_touch(box[a], box[o]):
                    seen.add(o)
                    todo.append(o)
        return sorted(seen)

    for rec in levels:
        px, py = rec['point'][0], rec['point'][1]

        def at(level):
            lv = [i for i in water if abs(box[i][1][2] - level) < 0.5]
            keyed = [i for i in idx.by_hash.get(rec['key']['hash'], ()) if i in lv]
            if keyed:
                return keyed[0]
            far = []
            for i in lv:
                lo, hi = box[i]
                dx, dy = max(lo[0] - px, 0.0, px - hi[0]), max(lo[1] - py, 0.0, py - hi[1])
                far.append((math.hypot(dx, dy), i))
            far = [x for x in far if x[0] <= WATER_NEAR]
            return min(far)[1] if far else None

        seed = at(rec['old'])
        if seed is None:
            got = at(rec['new'])
            if got is None:
                stale.append(dict(id=rec['id'], op='water_level', key=rec['key'], reason='missing'))
                continue
            for i in body(got):
                ids[idx.items[i]['block'].get('id')] = [rec['id'], 0]
            done['water_level'] += 1
            continue
        d = rec['new'] - rec['old']
        for i in body(seed):
            if i in idx.taken:
                continue
            idx.taken.add(i)
            it = idx.items[i]
            a, b = it['span']
            t = box[i][1][2]
            repl.setdefault(it['top'], []).append(((a, b), shift_top(top[it['top']][1][a:b], t, t + d)))
            ids[it['block'].get('id')] = [rec['id'], 0]
        done['water_level'] += 1


def _brush_edits(top, edits, next_id):'''

patch(OWNER, [
    ('''                  reported and kept, and `force` on a side applies it anyway (same power only)
''', '''                  reported and kept, and `force` on a side applies it anyway (same power only)
  water_level     key + point + old + new -> the water body at `point` (or holding the brush `key`) at level `old`
                  gets every top moved to `new`; see _water_levels
'''),
    ("BRUSH_OPS = ('remove_solid', 'replace_solid', 'move_structure', 'add_solid', 'disp_edit')",
     "BRUSH_OPS = ('remove_solid', 'replace_solid', 'move_structure', 'add_solid', 'disp_edit', 'water_level')"),
    ('def _brush_edits(top, edits, next_id):', OWNER_FUNCS),
    ('''    done = dict(remove_solid=0, replace_solid=0, move_structure=0, add_solid=0, disp_edit=0)
''', '''    done = dict(remove_solid=0, replace_solid=0, move_structure=0, add_solid=0, disp_edit=0, water_level=0)
    levels = []
'''),
    ('''        if op not in BRUSH_OPS:
            continue
        if op == 'add_solid':''', '''        if op not in BRUSH_OPS:
            continue
        if op == 'water_level':
            levels.append(rec)
            continue
        if op == 'add_solid':'''),
    ('''    ent_add = [head + ''.join(solids) + tail for head, tail, solids in ents.values()]
''', '''    _water_levels(idx, top, levels, repl, ids, done, stale)
    ent_add = [head + ''.join(solids) + tail for head, tail, solids in ents.values()]
'''),
])

EDITS_FUNCS = '''def water_delta(sa, sb):
    """How far the top of water brush sa moved in sb, when that is its only change; else None."""
    if not (OE.is_water(sa) and OE.is_water(sb)):
        return None
    ta, tb = OE.solid_box(sa)[1][2], OE.solid_box(sb)[1][2]
    if abs(tb - ta) < 1e-6:
        return None
    moved = OE.parse_block(OE.shift_top(sa.text(), ta, tb).splitlines(), 0)[0]
    return tb - ta if OE.solid_record(moved) == OE.solid_record(sb) else None


def level_back(blk, r):
    """The generator's shape of a brush a water_level record moved."""
    t = OE.solid_box(blk)[1][2]
    return OE.parse_block(OE.shift_top(blk.text(), t, t - (r['new'] - r['old'])).splitlines(), 0)[0]


def fold_levels(levels, recs, new_map, rep, new_id, when):
    """Brushes whose water tops moved by one amount, grouped into bodies: one water_level record per body."""
    n = len(levels)
    boxes = [OE.solid_box(x[2]) for x in levels]
    group = list(range(n))

    def root(i):
        while group[i] != i:
            group[i] = group[group[i]]
            i = group[i]
        return i
    for i in range(n):
        for j in range(i + 1, n):
            if abs(levels[i][3] - levels[j][3]) < 1e-6 and OE.boxes_touch(boxes[i], boxes[j]):
                group[root(i)] = root(j)
    bodies = {}
    for i in range(n):
        bodies.setdefault(root(i), []).append(levels[i])
    for items in bodies.values():
        d = items[0][3]
        r = next((x[4] for x in items if x[4] is not None), None)
        if r is None:
            sid, sa = max(((x[0], x[1]) for x in items), key=lambda x: _volume(OE.solid_box(x[1])))
            lo, hi = OE.solid_box(sa)
            top = next((s.get('material', '') for s in sa.sub('side')
                        if all(abs(p[2] - hi[2]) < 0.01 for p in OE.plane_points(s.get('plane', '')))), '')
            r = dict(id=new_id(), op='water_level', label='вода', key=OE.solid_key(sa),
                     point=[round((lo[0] + hi[0]) / 2, 3), round((lo[1] + hi[1]) / 2, 3), round(hi[2] - 1, 3)],
                     old=round(hi[2], 3), new=round(hi[2] + d, 3), material=top, when=when)
            recs[r['id']] = r
        else:
            r['new'] = round(r['new'] + d, 3)
            r['when'] = when
        rep['water'] = rep.get('water', 0) + len(items)
        if abs(r['new'] - r['old']) < 1e-6:
            recs.pop(r['id'], None)         # back at the generator's level
            continue
        for x in items:
            new_map[x[0]] = [r['id'], '']


def _volume(box):
    lo, hi = box
    return (hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2])


def brush_diff(sw, se, ow, oe, smap, data, new_id):'''

patch(EDITS, [
    ('def brush_diff(sw, se, ow, oe, smap, data, new_id):', EDITS_FUNCS),
    ('''        if r is None:
            return None, OE.solid_key(blk)
        if r['op'] == 'move_structure':''', '''        if r is None:
            return None, OE.solid_key(blk)
        if r['op'] == 'water_level':
            return None, OE.solid_key(level_back(blk, r))
        if r['op'] == 'move_structure':'''),
    ('''    moves = []              # (key, transform, own solid id, record it came from)
''', '''    moves = []              # (key, transform, own solid id, record it came from)
    levels = []             # (own solid id, before, after, how far the water top moved, its water_level record)
'''),
    ('''                rep['replaced'] += 1
                continue
            m = rigid_between(sa, sb)
''', '''                rep['replaced'] += 1
                continue
            lr = r0 if r0 is not None and r0['op'] == 'water_level' else None
            d = water_delta(sa, sb) if r is None else None
            if d is not None:
                levels.append((sid, sa, sb, d, lr))
                continue
            m = rigid_between(sa, sb)
'''),
    ('''    for rid, hs in drop_keys.items():
''', '''    fold_levels(levels, recs, new_map, rep, new_id, when)
    for rid, hs in drop_keys.items():
'''),
    ('''    if st['op'] == 'move_structure':
        return f'{st.get("label") or "постройка"}''', '''    if st['op'] == 'water_level':
        return f'{st["id"]}: уровень воды не применён - эта вода не найдена; правка хранится'
    if st['op'] == 'move_structure':
        return f'{st.get("label") or "постройка"}'''),
])
