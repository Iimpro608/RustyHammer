"""Terrain edits the recorder used to skip, and a face cut into several squares of terrain as one edit.

edits.py:
  - a generator terrain brush changed in any way other than a reshape (terrain taken off, sides changed, deleted)
    becomes a replace_solid / remove_solid of the whole brush that carries `disp_base`: the fingerprints of the
    generator's own terrain on it. A disp_edit already on that brush is folded into it. Nothing is skipped any more,
    so the save no longer moves past an edit it did not record;
  - squares of new terrain added in the same save inside the box of a brush that became a replace_solid with
    terrain are that record's `parts`, not separate add_solid records; later changes and removals of a square
    update its part (a removed one is left as None so the numbers of the others stay).
owner_edits.py:
  - remove_solid / replace_solid find a terrain brush only when its terrain still has the `disp_base`
    fingerprints, else the record is stale (reason 'changed'): newer generator ground is not wiped;
  - `parts` are added only with their source; a stale source leaves them all out.
usage: python disp_whole.py <edits.py> <owner_edits.py>   (applied after disp_solids, water_level, replace_back)"""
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


edits = [
    ('''    new_map = {}

    def origin(sid, blk):''', '''    new_map = {}
    splits = []             # (replace_solid record, box of the brush it replaces): squares inside are its parts

    def disp_base(sa, r0):
        """The generator's own terrain on a snapshot brush, side by side; a disp_edit laid on it counts back."""
        out = []
        for x in sa.sub('side'):
            for d in x.sub('dispinfo'):
                at, fp = OE.side_ref(x), OE.disp_fp(d)
                e = next((e for e in r0['sides'] if e['side'] == at), None) if r0 and r0['op'] == 'disp_edit' else None
                if e is not None and fp == OE.disp_fp(OE.block_from_record('dispinfo', e['dispinfo'])):
                    fp = e['base']
                out.append(dict(side=at, fp=fp))
        return out

    def disp_whole(sid, sa, sb, r0):
        """A generator terrain brush changed past a reshape, or deleted: the whole brush, held to its terrain."""
        key = r0['key'] if r0 is not None else OE.solid_key(sa)
        nr = dict(id=new_id(), op='remove_solid' if sb is None else 'replace_solid', key=key,
                  disp_base=disp_base(sa, r0), when=when)
        if r0 is not None:
            recs.pop(r0['id'], None)
        if sb is not None:
            nr['solid'] = OE.solid_record(sb)
            new_map[sid] = [nr['id'], '']
            if any(x.sub('dispinfo') for x in sb.sub('side')):
                splits.append((nr, OE.solid_box(sa)))
        recs[nr['id']] = nr

    def part_of(ref):
        return int(ref[1][5:]) if ref and isinstance(ref[1], str) and ref[1].startswith('part:') else None

    def split_of(owner, sb):
        if owner is not None or not any(x.sub('dispinfo') for x in sb.sub('side')):
            return None
        lo, hi = OE.solid_box(sb)
        for r, (blo, bhi) in splits:
            if r['id'] in recs and all(blo[k] - 0.01 <= lo[k] and hi[k] <= bhi[k] + 0.01 for k in range(3)):
                return r
        return None

    def origin(sid, blk):'''),
    ('''            if ch is None:
                rep['disp'] += 1
                if r is not None:
                    new_map[sid] = ref
                continue''', '''            if ch is None:
                disp_whole(sid, sa, b[sid][1], r0)
                rep['replaced'] += 1
                continue'''),
    ('''            if r is None and any(x.sub('dispinfo') for x in sb.sub('side')):
                # a face of a generator brush made into terrain
                nr = dict(id=new_id(), op='replace_solid', key=key, solid=OE.solid_record(sb), when=when)
                recs[nr['id']] = nr
                new_map[sid] = [nr['id'], '']''', '''            if r is None and any(x.sub('dispinfo') for x in sb.sub('side')):
                # a face of a generator brush made into terrain
                nr = dict(id=new_id(), op='replace_solid', key=key, solid=OE.solid_record(sb), when=when)
                recs[nr['id']] = nr
                new_map[sid] = [nr['id'], '']
                splits.append((nr, OE.solid_box(sa)))'''),
    ('''            if r is not None and r['op'] == 'replace_solid' and generator_has(r['key'], sb):''',
     '''            k = part_of(ref) if r is not None else None
            if k is not None:
                r['parts'][k] = OE.solid_record(sb)
                new_map[sid] = ref
                rep['replaced'] += 1
                continue
            if r is not None and r['op'] == 'replace_solid' and not any(r.get('parts') or []) \\
                    and generator_has(r['key'], sb):'''),
    ('''            if r is not None and r['op'] in ('replace_solid', 'add_solid'):
                r['solid'] = OE.solid_record(sb)
                new_map[sid] = [r['id'], '']''', '''            if r is not None and r['op'] in ('replace_solid', 'add_solid'):
                r['solid'] = OE.solid_record(sb)
                new_map[sid] = [r['id'], '']
                if r['op'] == 'replace_solid' and any(x.sub('dispinfo') for x in sb.sub('side')):
                    splits.append((r, OE.solid_box(sa)))'''),
    ('''        if any(x.sub('dispinfo') for x in sa.sub('side')) and not whole:
            rep['disp'] += 1
            continue
        r, key = origin(sid, sa)
        rep['removed'] += 1''', '''        if any(x.sub('dispinfo') for x in sa.sub('side')) and not whole:
            disp_whole(sid, sa, None, r0)
            rep['removed'] += 1
            continue
        r, key = origin(sid, sa)
        rep['removed'] += 1
        if part_of(ref) is not None and r is not None:
            r['parts'][part_of(ref)] = None
            continue'''),
    ('''    for sid, (owner, sb) in b.items():
        if sid in a:
            continue
        nr = dict(id=new_id(), op='add_solid', solid=OE.solid_record(sb), when=when)''', '''    for sid, (owner, sb) in b.items():
        if sid in a:
            continue
        src = split_of(owner, sb)
        if src is not None:
            src.setdefault('parts', []).append(OE.solid_record(sb))
            new_map[sid] = [src['id'], f'part:{len(src["parts"]) - 1}']
            rep['added'] += 1
            continue
        nr = dict(id=new_id(), op='add_solid', solid=OE.solid_record(sb), when=when)'''),
    ('''        solids[sid] = [rid, r['keys'][k]['hash'] if r and r['op'] == 'move_structure' else '']''',
     '''        solids[sid] = [rid, r['keys'][k]['hash'] if r and r['op'] == 'move_structure' else k if isinstance(k, str) else '']'''),
    ('''    return f'{st["id"]}: браш не найден ({st["op"]})\'''',
     '''    if st.get('reason') == 'changed':
        return f'{st["id"]}: правка земли не применена - генератор переделал эту землю; правка хранится'
    return f'{st["id"]}: блок не найден ({st["op"]})\''''),
]

owner = [
    ('''class SolidIndex:''', '''def same_disp(blk, base):
    """The terrain of blk is the one a record was made against: the same fingerprints, side by side."""
    if base is None:
        return False
    have = sorted((side_ref(x)['material'], side_ref(x)['plane'], disp_fp(d)) for x in blk.sub('side') for d in x.sub('dispinfo'))
    return have == sorted((e['side']['material'], e['side']['plane'], e['fp']) for e in base)


class SolidIndex:'''),
    ('''        it = idx.find(rec['key'])
        if it is None or it['key'].get('disp'):
            stale.append(dict(id=rec['id'], op=op, key=rec['key']))
            continue
        a, b = it['span']
        if op == 'remove_solid':''', '''        it = idx.find(rec['key'])
        if it is None or it['key'].get('disp') and not same_disp(it['block'], rec.get('disp_base')):
            stale.append(dict(id=rec['id'], op=op, key=rec['key'], reason='missing' if it is None else 'changed'))
            continue
        for k, part in enumerate(rec.get('parts') or ()):
            if part is not None:
                sid = new_id()
                world_add.append(solid_text(part, sid, [new_id() for _ in part['sides']]))
                ids[str(sid)] = [rec['id'], f'part:{k}']
        a, b = it['span']
        if op == 'remove_solid':'''),
]

patch(sys.argv[1], edits)
patch(sys.argv[2], owner)
