"""Edits of a map made elsewhere touch only the edited block. Each case opens a fresh copy, does one edit through
the control port, saves under a new name and compares bytes with the original:
  move a prop / a world brush: the bytes that differ lie inside that block, and inside it only the lines that
  carry the position (origin; plane and texture axes) differ;
  delete a prop / a world brush: the saved file is the original with exactly that block cut out;
  add a prop / a world brush / a detail brush: the saved file is the original with exactly one new block put in.
Also the instance outlines, editable pictures and fallback markers. Usage: newmap_foreign_edits.py [vmf ...]
(default: rp_duskfall, the 37 MB Hammer++ map, and the source-vmf sample with instances)."""
import os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
from newmap_foreign import GS, REG

MAPS = [GS + '/maps_src/bremergard/release_duskfall/rp_duskfall.vmf',
        REG + '/source-vmf-0.6.1/vmf_examples/complex.vmf']
OUT = W + '/foreign_edits'
PROP = 'models/props_junk/wood_crate001a.mdl'


def block_span(raw, kind, bid):
    """Byte range of the `entity` / `solid` block whose first key is `"id" "<bid>"`: from the start of its name
    line to the end of its closing brace line."""
    m = re.search(rb'(?m)^([ \t]*)' + kind.encode() + rb'\r?\n[ \t]*\{\r?\n[ \t]*"id" "' + str(bid).encode() + rb'"\r?\n', raw)
    if not m:
        return None
    ind = m.group(1)
    end = re.compile(rb'(?m)^' + re.escape(ind) + rb'\}\r?\n')
    e = end.search(raw, m.end())
    return (m.start(), e.end()) if e else None


def common(a, b):
    """Lengths of the common prefix and suffix of two byte strings (not overlapping in the shorter one)."""
    ma, mb = memoryview(a), memoryview(b)
    n = min(len(a), len(b))
    lo, hi = 0, n
    while lo < hi:
        mid = (lo + hi + 1) // 2
        if ma[:mid] == mb[:mid]:
            lo = mid
        else:
            hi = mid - 1
    p = lo
    lo, hi = 0, n - p
    while lo < hi:
        mid = (lo + hi + 1) // 2
        if ma[len(a) - mid:] == mb[len(b) - mid:]:
            lo = mid
        else:
            hi = mid - 1
    return p, lo


def ids(raw):
    return set(int(x) for x in re.findall(rb'"id" "(\d+)"', raw))


def changed_keys(a, b):
    la, lb = a.splitlines(), b.splitlines()
    if len(la) != len(lb):
        return None
    keys = set()
    for x, y in zip(la, lb):
        if x != y:
            m = re.match(rb'\s*"([^"]+)"', x)
            keys.add(m.group(1).decode() if m else x.strip()[:20].decode('latin1'))
    return keys


def first_prop(raw):
    for m in re.finditer(rb'(?m)^entity\r?\n\{\r?\n\t"id" "(\d+)"\r?\n\t"classname" "prop_static"', raw):
        return int(m.group(1))
    for m in re.finditer(rb'(?m)^entity\r?\n\{\r?\n\t"id" "(\d+)"\r?\n((?:\t"[^\n]*\n)*?)\t"classname" "prop_(?:static|dynamic|physics)"', raw):
        return int(m.group(1))
    return None


def plain_world_brush(raw):
    w = re.search(rb'(?m)^world\r?\n\{', raw)
    if not w:
        return None
    for m in re.finditer(rb'(?m)^\tsolid\r?\n\t\{\r?\n\t\t"id" "(\d+)"', raw[w.end():]):
        sid = int(m.group(1))
        s = block_span(raw, 'solid', sid)
        if s and b'dispinfo' not in raw[s[0]:s[1]]:
            return sid
    return None


class Case:
    def __init__(self, e, src, d, name):
        self.e, self.src, self.name = e, src, name
        self.mine = f'{d}/{name}_in.vmf'
        self.saved = f'{d}/{name}_out.vmf'
        shutil.copyfile(src, self.mine)

    def open(self):
        t0 = time.time()
        self.e.call(cmd='app', op='open', path=self.mine, force=True)
        while time.time() - t0 < 600:
            ok, st = self.e.try_call(cmd='status')
            a = self.e.app()
            if ok and st.get('loaded') and (a.get('map') or '').replace('\\', '/').lower() == self.mine.lower():
                return round(time.time() - t0, 1)
            time.sleep(0.5)
        raise RuntimeError('not opened: ' + self.mine)

    def save(self):
        if os.path.exists(self.saved):
            os.remove(self.saved)
        self.e.call(cmd='save_as', path=self.saved)
        return open(self.saved, 'rb').read()


def prove(raw, new, kind, span, label):
    """Checks one saved file against the original for the edit `kind` of the block at `span` (None for an add)."""
    if kind == 'move':
        p, s = common(raw, new)
        a0, a1 = span
        inside = p >= a0 and len(raw) - s <= a1
        b1 = a1 + len(new) - len(raw)
        keys = changed_keys(raw[a0:a1], new[a0:b1])
        allowed = {'origin'} if label.startswith('prop') else {'plane', 'uaxis', 'vaxis'}
        check(inside and keys is not None and keys and keys <= allowed,
              f'{label}: bytes that differ lie in its block ({p}..{len(raw) - s} in {a0}..{a1}), lines changed: {sorted(keys or [])}')
    elif kind == 'delete':
        check(new == raw[:span[0]] + raw[span[1]:], f'{label}: the file is the original without its block ({span[1] - span[0]} bytes)')
    else:
        fresh = sorted(ids(new) - ids(raw))
        found = None
        for i in fresh:
            for k in ('entity', 'solid'):
                sp = block_span(new, k, i)
                if sp and new[:sp[0]] + new[sp[1]:] == raw:
                    found = (k, i, sp)
                    break
            if found:
                break
        check(found is not None, f'{label}: the file is the original plus one new block {found and (found[0], found[1], found[2][1] - found[2][0])}')


def run_map(e, src):
    key = os.path.splitext(os.path.basename(src))[0]
    d = f'{OUT}/{key}'
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    raw = open(src, 'rb').read()
    print(f'== {key}: {len(raw) / 1e6:.1f} MB', flush=True)
    pid, bid = first_prop(raw), plain_world_brush(raw)
    print('prop', pid, 'brush', bid, flush=True)

    c = Case(e, src, d, 'outlines')
    print('opened in', c.open(), 's', flush=True)
    fo = e.call(cmd='foreign')
    pics = e.call(cmd='decal', op='info')
    print('outlines:', fo.get('outlines'), 'lines', fo.get('outline_lines'), 'missing instances', fo.get('missing_instances'), flush=True)
    for k in ('instance', 'overlay', 'decal'):
        n_file = len(re.findall(rb'"classname" "' + {'instance': b'func_instance', 'overlay': b'info_overlay', 'decal': b'infodecal'}[k] + rb'"', raw))
        outlined = (fo.get('outlines') or {}).get(k, 0)
        if k == 'instance':
            check(outlined == n_file, f'{k}: {n_file} in the file, {outlined} outlined')
        else:
            entries = pics[k + 's']
            check(len(entries) == n_file, f'{k}: {n_file} in the file, {len(entries)} in the tool')
            check(outlined <= n_file and all(i['key'] != k for i in fo['items']), f'{k}: {outlined} fallback markers, supported')
            if k == 'decal':
                check(outlined + sum(d['drawn'] for d in entries) == n_file, 'every point decal drawn or marked')
        f = (fo.get('first') or {}).get(k)
        if f:
            at = f['at']
            e.call(cmd='camera', pos=[at[0] - 300, at[1] - 300, at[2] + 220], ang=[30, 45])
            e.settle(8)
            fo2 = e.call(cmd='foreign')
            check(fo2['drawn']['lines'] > 0 and fo2['drawn']['names'] > 0, f'{k} «{f["label"]}» drawn: {fo2["drawn"]}')
            print(e.shot(f'{key}_{k}'), flush=True)
    check(c.save() == raw, 'outlines change nothing in the file')

    if pid is not None:
        c = Case(e, src, d, 'prop_move')
        c.open()
        e.call(cmd='move', ids=[pid], delta=[32, -16, 8])
        prove(raw, c.save(), 'move', block_span(raw, 'entity', pid), 'prop move')

        c = Case(e, src, d, 'prop_delete')
        c.open()
        e.call(cmd='delete', ids=[pid])
        prove(raw, c.save(), 'delete', block_span(raw, 'entity', pid), 'prop delete')

    c = Case(e, src, d, 'prop_add')
    c.open()
    ok, r = e.try_call(cmd='place', model=PROP, pos=[64, 64, 64], ground=False)
    print('place:', ok, str(r)[:160], flush=True)
    prove(raw, c.save(), 'add', None, 'prop add')

    if bid is not None:
        c = Case(e, src, d, 'brush_move')
        c.open()
        e.call(cmd='brush', op='select', brush=bid)
        e.call(cmd='brush', op='take_along', on=False)
        e.call(cmd='brush', op='move', delta=[0, 0, 16])
        prove(raw, c.save(), 'move', block_span(raw, 'solid', bid), 'brush move')

        c = Case(e, src, d, 'brush_delete')
        c.open()
        e.call(cmd='brush', op='select', brush=bid)
        e.call(cmd='brush', op='take_along', on=False)
        e.call(cmd='brush', op='delete')
        prove(raw, c.save(), 'delete', block_span(raw, 'solid', bid), 'brush delete')

    for detail in (False, True):
        c = Case(e, src, d, f'brush_add_{"detail" if detail else "world"}')
        c.open()
        ok, r = e.try_call(cmd='brush', op='box', lo=[0, 0, 0], hi=[64, 64, 64], detail=detail)
        print('box:', ok, str(r)[:160], flush=True)
        prove(raw, c.save(), 'add', None, f'brush add ({"func_detail" if detail else "world"})')


INST = REG + '/source-vmf-0.6.1/vmf_examples/instances/maps'
WORLD = ('world\n{\n\t"id" "100"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
         '\tsolid\n\t{\n\t\t"id" "101"\n' + ''.join(
             f'\t\tside\n\t\t{{\n\t\t\t"id" "{110 + k}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "TOOLS/TOOLSNODRAW"\n'
             '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n'
             '\t\t\t"smoothing_groups" "0"\n\t\t}\n' for k, p in enumerate([
                 '(-512 512 -16) (512 512 -16) (512 -512 -16)', '(-512 -512 -32) (512 -512 -32) (512 512 -32)',
                 '(-512 512 -16) (-512 -512 -16) (-512 -512 -32)', '(512 512 -32) (512 -512 -32) (512 -512 -16)',
                 '(512 512 -16) (-512 512 -16) (-512 512 -32)', '(512 -512 -32) (-512 -512 -32) (-512 -512 -16)'])) +
         '\t}\n}\n')


def run_instances(e):
    """The sample's instance files next to a map that places four of them, one whose file is not there."""
    d = f'{OUT}/instances'
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(INST, d)
    src = f'{d}/root_world.vmf'
    open(src, 'w', newline='\n').write(WORLD + open(f'{INST}/root.vmf').read())
    c = Case(e, src, d, 'inst')
    c.open()
    fo = e.call(cmd='foreign')
    print('instances:', fo.get('outlines'), fo.get('outline_lines'), fo.get('first'), flush=True)
    # tower: one brush box (12) + one entity cross (3); room twice: its one entity (3 each); missing: a 64-unit box (12)
    check((fo.get('outlines') or {}).get('instance') == 4 and fo.get('missing_instances') == 1, f'4 instances, 1 file missing: {fo.get("outlines")} {fo.get("missing_instances")}')
    check(fo.get('outline_lines') == 15 + 3 + 3 + 12, f'instance contents outlined: {fo.get("outline_lines")} lines')
    e.call(cmd='camera', pos=[-400, -500, 700], ang=[35, 50])
    e.settle(8)
    fo = e.call(cmd='foreign')
    check(fo['drawn']['lines'] >= 30 and fo['drawn']['names'] >= 3, f'drawn over the view: {fo["drawn"]}')
    print(e.shot('instances'), flush=True)
    raw = open(c.mine, 'rb').read()
    check(c.save() == raw, 'saved untouched with instances')


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    install_copy()
    e = Ed('nmfe', scale=float(os.environ.get('NM_SCALE', '1.0')))
    try:
        e.settle(10)
        if not sys.argv[1:]:
            run_instances(e)
        for src in (sys.argv[1:] or MAPS):
            run_map(e, src)
    finally:
        e.stop()
    finish()
