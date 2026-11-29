"""Faster `edits.py save` with the same results (edits.py given as argv[1], rewritten in place).

- The snapshot and the owner's file are read as text blocks; a block is parsed only when the diff reads into it,
  and blocks whose text did not change take the shortcut the full comparison would end in. A file that is not in
  the layout the editor, Hammer and the generator write is read the old way.
- The model check (VPK mount) runs only when something was placed or switched.
- FGD defaults are loaded only when an entity gained keys.
- The generator's pipeline (scipy) is imported by the build commands only; see save_speed_hcommon.py."""
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()


def rep(a, b):
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)


rep('''            e = OE.parse_entity(raw)
            ents[e.get('id')] = e
    return world, ents
''', '''            e = OE.parse_entity(raw)
            ents[e.get('id')] = e
    return world, ents


class NotCanonical(Exception):
    """The text is not in the layout the editor, Hammer and the generator write."""


_ODD_EOL = '\\r\\x0b\\x0c\\x1c\\x1d\\x1e\\x85\\u2028\\u2029'     # line breaks of str.splitlines other than \\n
_LEVEL = {}


def _level(depth):
    """Patterns of one line inside a block at `depth`: a keyvalue, or a child's name followed by its brace."""
    if depth not in _LEVEL:
        t = re.escape('\\t' * (depth + 1))
        kv = t + r'"([^"\\n]*)" "([^"\\n]*)"\\n'
        _LEVEL[depth] = (re.compile(kv), re.compile(t + r'([A-Za-z_]\\w*)\\n' + t + r'\\{\\n'),
                         '\\n' + '\\t' * (depth + 1) + '}\\n', re.compile('(?:' + kv + ')*'), '\\n' + '\\t' * (depth + 1))
    return _LEVEL[depth]


class Lazy(OE.Block):
    """A block kept as its text (from its name line to its closing brace line). Keys and children are read from
    the text when first used, the same as parse_block reads them from that layout: depth-many tabs,
    `"key" "value"` lines, a child's name line then its `{` line. Children are Lazy too."""
    __slots__ = ('raw', 'depth', '_head', '_kv', '_subs')

    def __init__(self, name, raw, depth):
        self.name, self.raw, self.depth = name, raw, depth
        self._head = self._kv = self._subs = None

    def _body(self):
        t = '\\t' * self.depth
        start = len(t) + len(self.name) + 1 + len(t) + 2
        close = t + '}\\n' if self.raw.endswith('\\n') else t + '}'
        return start, len(self.raw) - len(close)

    def _read_head(self):
        """Keyvalues before the first child: enough for ids and classes, without walking the children."""
        kv_re, run = _level(self.depth)[0], _level(self.depth)[3]
        pos, stop = self._body()
        # one C call finds the run of keyvalue lines, a second reads them
        self._head = kv_re.findall(self.raw, pos, run.match(self.raw, pos, stop).end())

    def _walk(self):
        kv_re, child_re, end, run, _ = _level(self.depth)
        raw = self.raw
        pos, stop = self._body()
        kv, subs = [], []
        while pos < stop:
            e = run.match(raw, pos, stop).end()
            if e > pos:
                kv += kv_re.findall(raw, pos, e)
                pos = e
                continue
            m = child_re.match(raw, pos)
            if not m:
                raise NotCanonical(raw[pos:pos + 80])
            e = raw.find(end, m.end() - 1)
            if e < 0 or e + len(end) > stop:
                raise NotCanonical(raw[pos:pos + 80])
            subs.append(Lazy(m.group(1), raw[pos:e + len(end)], self.depth + 1))
            pos = e + len(end)
        if pos != stop:
            raise NotCanonical(raw[stop - 80:stop])
        self._kv, self._subs = kv, subs

    @property
    def kv(self):
        if self._kv is None:
            self._walk()
        return self._kv

    @kv.setter
    def kv(self, v):
        if self._kv is None:
            self._walk()
        self._kv = v

    @property
    def subs(self):
        if self._subs is None:
            self._walk()
        return self._subs

    @subs.setter
    def subs(self, v):
        if self._subs is None:
            self._walk()
        self._subs = v

    def sub(self, name):
        # no line with that child's name at this depth: none, without walking the children
        if self._subs is None and _level(self.depth)[4] + name + '\\n' not in self.raw:
            return []
        return OE.Block.sub(self, name)

    def get(self, k, default=None):
        if self._kv is None:
            if self._head is None:
                self._read_head()
            # the head holds the first keyvalues in file order: a key found there is the one get() returns
            for a, b in self._head:
                if a == k:
                    return b
            # no line with that key at this depth (most entities have no edit mark)
            if _level(self.depth)[4] + '"' + k + '" "' not in self.raw:
                return default
        return OE.Block.get(self, k, default)


def same_text(a, b):
    """Two blocks read from identical text: whatever compares them would find them equal."""
    return isinstance(a, Lazy) and isinstance(b, Lazy) and a.raw == b.raw


def read_lazy(path):
    """read_vmf for a file in the canonical layout, as Lazy blocks; NotCanonical otherwise."""
    text = Path(path).read_text(encoding='utf-8', errors='replace')
    if any(c in text for c in _ODD_EOL):
        raise NotCanonical('line breaks')
    top = re.compile(r'([A-Za-z_]\\w*)\\n\\{\\n')
    world, ents = None, {}
    pos, n = 0, len(text)
    while pos < n:
        if text[pos] == '\\n':
            pos += 1
            continue
        m = top.match(text, pos)
        if not m:
            raise NotCanonical(text[pos:pos + 80])
        e = text.find('\\n}\\n', m.end() - 1)
        if e < 0:
            if not text.endswith('\\n}'):
                raise NotCanonical(text[pos:pos + 80])
            e = n - 2
        b = Lazy(m.group(1), text[pos:e + 3], 0)
        pos = e + 3
        if b.name == 'world':
            world = b
        elif b.name == 'entity':
            ents[b.get('id')] = b
    return world, ents


def read_pair(snap_path, own_path):
    """(snapshot world, its entities, owner's world, its entities) as Lazy blocks."""
    return (*read_lazy(snap_path), *read_lazy(own_path))
''')

rep('''def same_kv(a, b):
    """Same entity once Hammer's rewriting is taken out: number formatting, FGD defaults it adds, output separators."""
    da, db = dict(OE.content_kv(a)), dict(OE.content_kv(b))
    defaults = fgd_defaults().get((a.get('classname') or '').lower(), {})
    for k in da.keys() - db.keys():
        return False
    for k in db.keys() - da.keys():
''', '''def same_kv(a, b):
    """Same entity once Hammer's rewriting is taken out: number formatting, FGD defaults it adds, output separators."""
    da, db = dict(OE.content_kv(a)), dict(OE.content_kv(b))
    if da.keys() - db.keys():
        return False
    gained = db.keys() - da.keys()
    defaults = fgd_defaults().get((a.get('classname') or '').lower(), {}) if gained else {}
    for k in gained:
''')

rep('''def diff(snap_path, own_path, idmap, data):
    """Folds what changed between the snapshot and the owner's file into data['edits']; returns a report."""
    sw, se = read_vmf(snap_path)
    ow, oe = read_vmf(own_path)
    recs = {r['id']: r for r in data['edits']}
''', '''def diff(snap_path, own_path, idmap, data):
    """Folds what changed between the snapshot and the owner's file into data['edits']; returns a report."""
    keep = json.dumps(data)
    try:
        return _diff(*read_pair(snap_path, own_path), idmap, data)
    except NotCanonical:
        data.clear()
        data.update(json.loads(keep))
    sw, se = read_vmf(snap_path)
    ow, oe = read_vmf(own_path)
    return _diff(sw, se, ow, oe, idmap, data)


def _diff(sw, se, ow, oe, idmap, data):
    recs = {r['id']: r for r in data['edits']}
''')

rep('''    placed = []
    for eid, s in se.items():
        if not OE.is_point(s):
            continue
        k, o = owner_entity(eid, s)
''', '''    placed = []
    for eid, s in se.items():
        if not OE.is_point(s):
            continue
        if same_text(s, oe.get(eid)):
            # untouched: where the comparison below ends for an unchanged entity
            rid = idmap.get(eid) or s.get(OE.MARK)
            used.add(eid)
            if rid and (rid in recs or carried_ref(recs, rid) is not None):
                idmap_new[eid] = rid
            continue
        k, o = owner_entity(eid, s)
''')

rep('''    rep['warnings'] += model_warnings(placed)
''', '''    if placed:
        rep['warnings'] += model_warnings(placed)
''')

rep('''                    and eid in se and not same_kv(e, se[eid])]''',
    '''                    and eid in se and not same_text(e, se[eid]) and not same_kv(e, se[eid])]''')

rep('''    for sid, (owner, sa) in a.items():
        ref = smap.get(sid)
        r0 = recs.get(ref[0]) if ref else None
''', '''    for sid, (owner, sa) in a.items():
        ref = smap.get(sid)
        r0 = recs.get(ref[0]) if ref else None
        if sid in b and same_text(sa, b[sid][1]):
            # untouched brush: both comparisons below keep its link and nothing else
            if r0 is not None:
                new_map[sid] = ref
            continue
''')

rep('''def cmd_build(path=None, install=False, mode=None, box=None, spawn=None, gentle=False):
    """gentle: the tools at idle priority on half the cores, so the computer stays usable; several times slower."""
''', '''def pipeline():
    """The generator's pipeline with the map's extra content dirs; hcommon adds them on first use."""
    import hcommon
    return hcommon.SP


def cmd_build(path=None, install=False, mode=None, box=None, spawn=None, gentle=False):
    """gentle: the tools at idle priority on half the cores, so the computer stays usable; several times slower."""
    pipeline()
''')

rep('''    elif cmd == 'plan':
        import buildmodes
''', '''    elif cmd == 'plan':
        pipeline()
        import buildmodes
''')

open(p, 'w', encoding='utf-8', newline='').write(s)
print('patched', p)
