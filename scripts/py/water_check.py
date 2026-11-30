"""water_level replay that cannot move the wrong water or half a body.

owner_edits.py, _water_levels: the body is the one holding the record's key brush; else water over the record's
point, then water within WATER_NEAR of it. At each of those steps water already at the new level wins (the
generator did it; nothing changes), and two different bodies at the old level are ambiguous. Before anything moves:
the body's top material must be the recorded one, no member may be taken by another record, and no member may end
with its top less than 1 unit over its bottom. Any of these fails: the whole record is stale, nothing moves.
edits.py, stale_line: says why.
usage: python water_check.py <edits.py> <owner_edits.py>   (after water_level.py)"""
import sys


def patch(p, pairs):
    s = open(p, encoding='utf-8', newline='').read()
    crlf = '\r\n' in s
    s = s.replace('\r\n', '\n')
    for a, b in pairs:
        if s.count(a) != 1:
            raise SystemExit(f'{p}: expected one {a[:70]!r}, found {s.count(a)}')
        s = s.replace(a, b)
    if crlf:
        s = s.replace('\n', '\r\n')
    open(p, 'w', encoding='utf-8', newline='').write(s)


owner = [('''    for rec in levels:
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
''', '''    def top_material(i):
        hi = box[i][1][2]
        return next((s.get('material', '').upper() for s in idx.items[i]['block'].sub('side')
                     if all(abs(p[2] - hi) < 0.01 for p in plane_points(s.get('plane', '')))), '')

    def lands(i, level):
        """Another record already rewrote member i: fine when it took the brush out or left its top at `level`
        (the recorder's own replace_solid for a brush of the body that changed in more than its top)."""
        it = idx.items[i]
        for span, txt in repl.get(it['top'], ()):
            if span == it['span']:
                return not txt.strip() or abs(solid_box(parse_block(txt.strip('\\n').splitlines(), 0)[0])[1][2] - level) < 0.5
        return False

    def find(rec):
        """('old' | 'new', body) for the record's water, or (reason, None)."""
        px, py = rec['point'][0], rec['point'][1]
        for i in idx.by_hash.get(rec['key']['hash'], ()):
            if i in box and abs(box[i][1][2] - rec['old']) < 0.5:
                return 'old', body(i)

        def bodies(level, reach):
            out = []
            for i in water:
                lo, hi = box[i]
                if abs(hi[2] - level) >= 0.5:
                    continue
                if math.hypot(max(lo[0] - px, 0.0, px - hi[0]), max(lo[1] - py, 0.0, py - hi[1])) <= reach:
                    bd = body(i)
                    if bd not in out:
                        out.append(bd)
            return out

        for reach in (0.0, WATER_NEAR):
            new_b = bodies(rec['new'], reach)
            if new_b:
                return 'new', new_b[0] if len(new_b) == 1 else []
            old_b = bodies(rec['old'], reach)
            if len(old_b) > 1:
                return 'ambiguous', None
            if old_b:
                return 'old', old_b[0]
        return 'missing', None

    for rec in levels:
        how, members = find(rec)
        if members is None:
            stale.append(dict(id=rec['id'], op='water_level', key=rec['key'], reason=how))
            continue
        d = rec['new'] - rec['old']
        why = None
        if how == 'old':
            mat = (rec.get('material') or '').upper()
            if mat and not any(top_material(i) == mat for i in members):
                why = 'material'
            elif any(i in idx.taken and not lands(i, box[i][1][2] + d) for i in members):
                why = 'partial'
            elif any(box[i][1][2] + d < box[i][0][2] + 1.0 for i in members):
                why = 'bottom'
        if why:
            stale.append(dict(id=rec['id'], op='water_level', key=rec['key'], reason=why))
            continue
        for i in members:
            it = idx.items[i]
            if i in idx.taken:
                continue            # rewritten by its own record, which lands on this level (checked above)
            if how == 'old':
                idx.taken.add(i)
                a, b = it['span']
                t = box[i][1][2]
                repl.setdefault(it['top'], []).append(((a, b), shift_top(top[it['top']][1][a:b], t, t + d)))
            ids[it['block'].get('id')] = [rec['id'], 0]
        done['water_level'] += 1
''')]

edits = [('''        return f'{st["id"]}: уровень воды не применён - эта вода не найдена; правка хранится\'''',
          '''        why = dict(material='на её месте теперь другая вода', partial='часть этой воды уже изменена другой правкой',
                   bottom='вода встала бы ниже своего дна', ambiguous='рядом несколько таких водоёмов').get(st.get('reason'), 'эта вода не найдена')
        return f'{st["id"]}: уровень воды не применён - {why}; правка хранится\'''')]

patch(sys.argv[1], edits)
patch(sys.argv[2], owner)
