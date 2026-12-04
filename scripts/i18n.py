"""Russian interface text and its English dictionary (assets/lang/en.json).

The Russian text stays in the code and is the source; English comes from the dictionary, keyed by the Russian
string as the editor builds it. This tool finds every Russian string that can reach the screen and says which
of them the dictionary does not cover yet.

  i18n.py static  [--json out.json]     every Russian literal of src/ and of the lessons, with where it is
  i18n.py missing [--src DIR]           literals the dictionary has no entry for (new text after a merge)
  i18n.py painted LINES.json ...        texts a walk in English painted with Russian letters left (from
                                        text_fit.py with WF_LANG=en, file WF_SHOTS/cyrillic.json)
  i18n.py stats                         counts for the status file

A literal counts when it holds a Cyrillic letter and is not in a test module, a comment or a log line. One
with `{}` / `{name}` / `{:.1}` in it is a pattern: the dictionary keeps it with the same placeholders, and the
editor matches whole painted lines against it.
"""
import json, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DICT = os.path.join(ROOT, 'assets', 'lang', 'en.json')
CYR = re.compile('[Ѐ-ӿ]')

# calls whose text never reaches the screen
LOG = {'wlog', 'info', 'warn', 'error', 'debug', 'trace', 'println', 'eprintln', 'print', 'eprint', 'panic',
       'assert', 'assert_eq', 'assert_ne', 'debug_assert', 'debug_assert_eq', 'unreachable', 'todo', 'expect',
       'unimplemented', 'dbg', 'log'}
# lesson fields that are prose; the rest (point, done, hand…) are marks and names the editor matches on
LESSON_TEXT = {'title', 'about', 'part', 'say', 'learned', 'note', 'why', 'tip', 'hint'}


def unescape(body):
    out, i = [], 0
    while i < len(body):
        c = body[i]
        if c != '\\':
            out.append(c)
            i += 1
            continue
        n = body[i + 1] if i + 1 < len(body) else ''
        if n == '\n' or n == '\r':
            i += 1
            while i < len(body) and body[i] in ' \t\r\n':
                i += 1
            continue
        simple = {'n': '\n', 't': '\t', 'r': '\r', '0': '\0', '\\': '\\', '"': '"', "'": "'"}
        if n in simple:
            out.append(simple[n])
            i += 2
        elif n == 'u':
            j = body.index('}', i)
            out.append(chr(int(body[i + 3:j], 16)))
            i = j + 1
        elif n == 'x':
            out.append(chr(int(body[i + 2:i + 4], 16)))
            i += 4
        else:
            out.append(n)
            i += 2
    return ''.join(out)


def lex(src):
    """Yields (line, text, callers): every string literal with the calls it sits in, innermost last.
    Test modules (#[cfg(test)] mod …) and comments are skipped."""
    i, n, line = 0, len(src), 1
    stack = []          # (callee, depth) of open parentheses
    depth = 0           # braces
    skip_until = None   # brace depth at which a test module ends
    pending_test = False
    last_ident = ''
    last_bang = False
    while i < n:
        c = src[i]
        if c == '\n':
            line += 1
            i += 1
            continue
        if src.startswith('//', i):
            j = src.find('\n', i)
            i = n if j < 0 else j
            continue
        if src.startswith('/*', i):
            d, j = 1, i + 2
            while j < n and d:
                if src.startswith('/*', j):
                    d, j = d + 1, j + 2
                elif src.startswith('*/', j):
                    d, j = d - 1, j + 2
                else:
                    j += 1
            line += src.count('\n', i, j)
            i = j
            continue
        if src.startswith('#[cfg(test)]', i):
            pending_test = True
            i += 12
            continue
        m = re.compile(r'b?r(#*)"').match(src, i) if c in 'rb' and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == '_')) else None
        if m:
            hashes = m.group(1)
            end = src.index('"' + hashes, m.end())
            body = src[m.end():end]
            if not src.startswith('b', i) and skip_until is None:
                yield line, body, [s[0] for s in stack]
            line += body.count('\n')
            i = end + 1 + len(hashes)
            last_ident = ''
            continue
        if c == '"' or (c == 'b' and src.startswith('b"', i) and not (src[i - 1].isalnum() or src[i - 1] == '_')):
            byte = c == 'b'
            j = i + (2 if byte else 1)
            while src[j] != '"':
                j += 2 if src[j] == '\\' else 1
            body = src[i + (2 if byte else 1):j]
            if not byte and skip_until is None:
                yield line, unescape(body), [s[0] for s in stack]
            line += body.count('\n')
            i = j + 1
            last_ident = ''
            continue
        if c == "'":
            # char literal or lifetime
            m = re.compile(r"'(\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\'])'").match(src, i)
            if m:
                i = m.end()
                continue
            i += 1
            continue
        if c.isalpha() or c == '_':
            m = re.compile(r'[A-Za-z_][A-Za-z0-9_]*').match(src, i)
            word = m.group(0)
            i = m.end()
            last_bang = i < n and src[i] == '!'
            last_ident = word
            if pending_test and word == 'mod':
                skip_until = depth if skip_until is None else skip_until
            if pending_test and word in ('fn', 'impl', 'use', 'struct', 'const', 'static'):
                pending_test = False
            continue
        if c == '!':
            i += 1
            continue
        if c == '(' or c == '[':
            stack.append((last_ident, c))
            last_ident = ''
            i += 1
            continue
        if c == ')' or c == ']':
            if stack:
                stack.pop()
            i += 1
            continue
        if c == '{':
            depth += 1
            if pending_test and skip_until is not None and skip_until == depth - 1:
                pending_test = False
            i += 1
            continue
        if c == '}':
            depth -= 1
            if skip_until is not None and depth == skip_until:
                skip_until = None
            i += 1
            continue
        if c == ';' and pending_test:
            # `#[cfg(test)] mod tests;` — the module is another file
            pending_test = False
            if skip_until == depth:
                skip_until = None
        if not c.isspace():
            last_ident = '' if c not in ':.' else last_ident
        i += 1


PLACEHOLDER = re.compile(r'\{\{|\}\}|\{[^{}]*\}')


def is_pattern(s, callers):
    """A format string: its `{}` are filled at run time."""
    if not callers:
        return False
    fmt = {'format', 'write', 'writeln', 'format_args', 'anyhow', 'bail', 'ensure'}
    return callers[-1] in fmt and any(m.group(0) not in ('{{', '}}') and not m.group(0).startswith(('{key:', '{mouse:')) for m in PLACEHOLDER.finditer(s))


def norm_pattern(s):
    """`{}`, `{name}`, `{:.1}`, `{0:>3}` → `{}`; `{{`/`}}` → braces. Tokens stay."""
    def rep(m):
        t = m.group(0)
        if t == '{{':
            return '{'
        if t == '}}':
            return '}'
        if t.startswith(('{key:', '{mouse:')):
            return t
        return '{}'
    return PLACEHOLDER.sub(rep, s)


def rust_files(src_dir):
    for d, _, fs in os.walk(src_dir):
        if os.path.basename(d) == 'bin':
            continue
        for f in sorted(fs):
            if f.endswith('.rs'):
                yield os.path.join(d, f)


def lesson_strings(root):
    d = os.path.join(root, 'assets', 'lessons')
    if not os.path.isdir(d):
        return
    for f in sorted(os.listdir(d)):
        if not f.endswith('.json'):
            continue
        p = os.path.join(d, f)
        data = json.load(open(p, encoding='utf-8'))

        def walk(v, key):
            if isinstance(v, str):
                if CYR.search(v) and key in LESSON_TEXT:
                    yield v
            elif isinstance(v, list):
                for x in v:
                    yield from walk(x, key)
            elif isinstance(v, dict):
                for k, x in v.items():
                    yield from walk(x, k)
        for s in walk(data, ''):
            yield os.path.relpath(p, root).replace('\\', '/'), s


PLURAL_CALL = re.compile(r'\b(?:plural|count)\(\s*[^,;]+?,\s*"([^"]*)",\s*"([^"]*)",\s*"([^"]*)"\s*\)', re.S)


def plurals(root=ROOT):
    """{"one|few|many": where} for every call of the Russian plural helpers with three literal forms."""
    out = {}
    for p in rust_files(os.path.join(root, 'src')):
        src = open(p, encoding='utf-8').read()
        rel = os.path.relpath(p, root).replace('\\', '/')
        for m in PLURAL_CALL.finditer(src):
            if CYR.search(m.group(1)):
                out.setdefault('|'.join(m.groups()), f"{rel}:{src.count(chr(10), 0, m.start()) + 1}")
    return out


def collect(root=ROOT):
    """{key: {"where": [...], "pattern": bool, "log": bool}} for every Russian literal; the forms given to
    `plural` are in [`plurals`] instead."""
    out = {}
    for p in rust_files(os.path.join(root, 'src')):
        src = open(p, encoding='utf-8').read()
        rel = os.path.relpath(p, root).replace('\\', '/')
        for line, s, callers in lex(src):
            if not CYR.search(s) or (callers and callers[-1] in ('plural', 'count')):
                continue
            log = any(c in LOG for c in callers)
            pat = is_pattern(s, callers)
            key = norm_pattern(s) if pat else s
            e = out.setdefault(key, {'where': [], 'pattern': pat, 'log': True})
            e['where'].append(f'{rel}:{line}')
            e['log'] = e['log'] and log
    for rel, s in lesson_strings(root):
        e = out.setdefault(s, {'where': [], 'pattern': False, 'log': False})
        e['where'].append(rel)
        e['log'] = False
    return out


def load_file(path=DICT):
    if not os.path.exists(path):
        return {'plural': {}, 'text': {}}
    return json.load(open(path, encoding='utf-8'))


def load_dict(path=DICT):
    return load_file(path).get('text', {})


def ui_strings(root=ROOT):
    return {k: v for k, v in collect(root).items() if not v['log']}


def cmd_static(args):
    all_ = collect(ROOT if '--src' not in args else args[args.index('--src') + 1])
    if '--json' in args:
        json.dump(all_, open(args[args.index('--json') + 1], 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    ui = {k: v for k, v in all_.items() if not v['log']}
    print(f"literals {sum(len(v['where']) for v in all_.values())}, distinct {len(all_)}, "
          f"ui {len(ui)} (patterns {sum(v['pattern'] for v in ui.values())}), log-only {len(all_) - len(ui)}")


def side_by_side_ok(key, en):
    """Blanks side by side in a key load only when the English keeps them together, {1}{2}, as in lang.rs."""
    pieces = key.split('{}')
    while True:
        m = next((m for m in range(len(pieces) - 2, 0, -1) if pieces[m] == ''), None)
        if m is None:
            return True
        a, b = m - 1, m
        pair = '{%d}{%d}' % (a, b)
        if '{}' in en or en.count(pair) != 1:
            return False
        en = en.replace(pair, '{%d}' % a)
        if '{%d}' % b in en or '{%d|' % b in en:
            return False
        for j in range(b + 1, len(pieces) - 1):
            en = en.replace('{%d}' % j, '{%d}' % (j - 1)).replace('{%d|' % j, '{%d|' % (j - 1))
        del pieces[m]


def cmd_missing(args):
    root = ROOT if '--src' not in args else args[args.index('--src') + 1]
    d = load_dict()
    ui = ui_strings(root)
    miss = [(k, v) for k, v in ui.items() if k not in d or (d.get(k) and not side_by_side_ok(k, d[k]))]
    pl = load_file().get('plural', {})
    miss += [(k, {'where': [w], 'plural': True}) for k, w in plurals(root).items() if k not in pl]
    for k, v in sorted(miss, key=lambda kv: kv[1]['where'][0]):
        print(f"{v['where'][0]}\t{json.dumps(k, ensure_ascii=False)}")
    print(f'-- {len(miss)} of {len(ui)} interface strings have no English entry', file=sys.stderr)
    if '--json' in args:
        json.dump({k: None for k, _ in miss}, open(args[args.index('--json') + 1], 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    return 1 if miss and '--strict' in args else 0


def cmd_painted(args):
    lines = {}
    for p in args:
        for where, texts in json.load(open(p, encoding='utf-8')).items():
            for t in texts:
                lines.setdefault(t, where)
    for t, w in sorted(lines.items(), key=lambda kv: kv[1]):
        print(f'{w}\t{json.dumps(t, ensure_ascii=False)}')
    print(f'-- {len(lines)} painted texts with Russian letters', file=sys.stderr)


def cmd_stats(args):
    all_ = collect()
    d = load_dict()
    ui = {k: v for k, v in all_.items() if not v['log']}
    done = [k for k in ui if d.get(k)]
    skip = [k for k in ui if k in d and d[k] is None]
    sites = sum(len(v['where']) for v in ui.values())
    files = {}
    for v in ui.values():
        for w in v['where']:
            f = w.split(':')[0]
            files[f] = files.get(f, 0) + 1
    pl, pd = plurals(), load_file().get('plural', {})
    print(json.dumps({'plural_forms': len(pl), 'plural_translated': sum(1 for k in pl if pd.get(k)), 'ui_distinct': len(ui), 'ui_sites': sites, 'patterns': sum(v['pattern'] for v in ui.values()),
                      'log_only': len(all_) - len(ui), 'translated': len(done), 'kept_russian': len(skip),
                      'missing': len(ui) - len(done) - len(skip),
                      'top_files': sorted(files.items(), key=lambda kv: -kv[1])[:15]}, ensure_ascii=False, indent=1))


if __name__ == '__main__':
    a = sys.argv[1:]
    if not a:
        print(__doc__)
        sys.exit(2)
    sys.exit({'static': cmd_static, 'missing': cmd_missing, 'painted': cmd_painted, 'stats': cmd_stats}[a[0]](a[1:]) or 0)
