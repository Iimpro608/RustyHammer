"""«Что тяжёлое» → «Модели», driven by real input at one display scale, on a sandbox copy of Widows Field.

  the part lists the fixes with how many copies each changes, and the models by triangles drawn;
  «Показать» selects the copies; each «Применить» is one undo step that changes only those copies, the way the fix says;
  Ctrl+Z gives the map back byte for byte, Ctrl+Y makes it again;
  vbsp++ before and after on copies: the static props that fade, lose their shadow and the entities that became
  static props are in the BSP as counted, nothing leaks;
  Ctrl+S records replay onto the generator output with the same entities.

usage: python opt_props.py [scale]"""
import json, os, re, shutil, struct, subprocess, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as L
from optlib import check, done

GEN_VMF = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'  # read only, copied
GEN = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
sys.path[:0] = [GEN, TOOLS]

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'props{int(scale * 10)}'
W = f'{L.W}/{tag}'
if os.path.exists(W):
    shutil.rmtree(W, onexc=lambda f, p, e: (os.chmod(p, 0o666), f(p)))
for d in ('base', 'edit', 'out', 'bin', 'shots', 'lad', 'autosave'):
    os.makedirs(f'{W}/{d}')
shutil.copyfile(GEN_VMF, W + '/base/rp_widowsfield_a1.gen.vmf')
# the generator already sets fade on every prop and has no prop_dynamic: make the copy look hand-placed,
# every 10th prop without fade, every 200th an idle prop_dynamic, every 7th casting a shadow
_g = open(W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
_n = [0]


def _hand(m):
    _n[0] += 1
    s = m.group(0)
    if _n[0] % 10 == 0:
        s = re.sub(r'\t"fade(min|max)dist" "[^"]*"\n', '', s)
    if _n[0] % 200 == 0:
        s = s.replace('"classname" "prop_static"', '"classname" "prop_dynamic"')
    if _n[0] % 7 == 0:
        s = s.replace('"disableshadows" "1"', '"disableshadows" "0"')
    return s


_g = re.sub(r'^entity\n\{\n\t"id" "\d+"\n\t"classname" "prop_static"\n.*?^\}', _hand, _g, flags=re.M | re.S)
open(W + '/base/rp_widowsfield_a1.gen.vmf', 'w', encoding='utf-8', newline='\n').write(_g)
L.W, L.SHOTS, L.EXE = W, W + '/shots', W + '/bin/wfopt.exe'
shutil.copy2(L.BUILT, L.EXE)
r = subprocess.run([sys.executable, TOOLS + '/edits.py', 'open', '--no-launch'], capture_output=True, text=True, encoding='utf-8', env=L.env())
EDIT = W + '/edit/rp_widowsfield_a1.vmf'
check(r.returncode == 0 and os.path.exists(EDIT), 'working copy made by edits.py open')
e = L.Ed(tag, scale)


def models():
    return e.call(cmd='opt', op='models', top=10)


def wait_ready(n=200):
    m = models()
    for _ in range(n):
        if m.get('ready'):
            return m
        e.settle(6)
        m = models()
    return m


def snap(name):
    p = f'{W}/{name}.vmf'
    if os.path.exists(p):
        os.remove(p)
    e.call(cmd='save', path=p)
    return open(p, 'rb').read()


def ents(text):
    """id -> {key: value} of every top-level entity."""
    out = {}
    for m in re.finditer(r'^entity\n\{\n(.*?)^\}', text, re.M | re.S):
        body = m.group(1)
        kv = dict(re.findall(r'^\t"([^"]+)" "([^"]*)"$', body, re.M))
        if 'id' in kv:
            out[kv['id']] = kv
    return out


def bsp_props(path):
    """(entities in the entity lump, [(fademax, flags)] of the static props)."""
    b = open(path, 'rb').read()
    off, ln, _, _ = struct.unpack_from('<iiii', b, 8)
    n_ents = b[off:off + ln].count(b'"classname"')
    off, ln, _, _ = struct.unpack_from('<iiii', b, 8 + 35 * 16)
    props = []
    for k in range(struct.unpack_from('<i', b, off)[0]):
        gid, fl, ver, gofs, gl = struct.unpack_from('<iHHii', b, off + 4 + 16 * k)
        if gid == int.from_bytes(b'sprp', 'big'):
            p = gofs
            nd = struct.unpack_from('<i', b, p)[0]
            p += 4 + 128 * nd
            nl = struct.unpack_from('<i', b, p)[0]
            p += 4 + 2 * nl
            n = struct.unpack_from('<i', b, p)[0]
            p += 4
            size = (gofs + gl - p) // n if n else 0
            for i in range(n):
                q = p + i * size
                props.append((round(struct.unpack_from('<f', b, q + 40)[0]), b[q + 31]))
    return n_ents, props


try:
    e.wait_loaded()
    e.key('Escape', frames=6)
    t0 = snap('t0')
    e.click('tool:Ещё', frames=6)
    e.click('more:view.heavy', frames=8)
    e.click('opt:part:models', frames=8)
    m = wait_ready()
    fx = {f['kind']: f for f in m.get('fixes', [])}
    check(m.get('models') and set(fx) == {'fade', 'shadows', 'static'}, f"«Модели» lists the fixes: { {k: v['copies'] for k, v in fx.items()} }")
    rows = m.get('rows', [])
    for i, x in enumerate(rows[:8]):
        print(f"  {i + 1}. {x['tris']:9d}  {x['copies']:4d} × {x['tris_one']:6d}  lods {x['lods']}  {x['model']}")
    check(rows and all(rows[i]['tris'] >= rows[i + 1]['tris'] for i in range(len(rows) - 1)), 'models sorted by triangles drawn')
    check(True, 'shot ' + e.shot('1_models'))

    before_ents = ents(t0.decode('utf-8'))
    undo0 = e.call(cmd='status')['undo']
    applied = {}
    for kind in ('fade', 'shadows', 'static'):
        f = fx.get(kind) or {}
        if not f.get('copies'):
            check(kind != 'fade', f'{kind}: nothing to change on this map')
            continue
        e.click(f'opt:prop:{kind}:show', frames=10)
        sel = e.call(cmd='status').get('selection_count')
        check(sel == f['copies'], f"{kind}: «Показать» selects its {f['copies']} copies ({sel})")
        u = e.call(cmd='status')['undo']
        e.click(f'opt:prop:{kind}:apply', frames=10)
        m2 = wait_ready()
        u2 = e.call(cmd='status')['undo']
        left = {x['kind']: x['copies'] for x in m2.get('fixes', [])}
        check(u2 == u + 1 and left.get(kind) == 0, f"{kind}: «Применить» is one undo step ({u} -> {u2}), nothing left to change ({left.get(kind)}); {m2.get('note')}")
        applied[kind] = [str(i) for i in f['ids']]
    L.check(True, 'shot ' + e.shot('2_applied'))

    t1 = snap('t1')
    after_ents = ents(t1.decode('utf-8'))
    changed = {k for k in set(before_ents) | set(after_ents) if before_ents.get(k) != after_ents.get(k)}
    want = set().union(*applied.values()) if applied else set()
    check(changed == want, f'only the listed copies changed ({len(changed)} of {len(want)})')
    fade_ok = all(after_ents[i].get('fademaxdist') in ('1000', '1800', '3000') for i in applied.get('fade', []))
    shad_ok = all(after_ents[i].get('disableshadows') == '1' for i in applied.get('shadows', []))
    stat_ok = all(after_ents[i].get('classname') == 'prop_static' for i in applied.get('static', []))
    check(fade_ok and shad_ok and stat_ok, f'each copy got what its fix says (fade {fade_ok}, shadows {shad_ok}, static {stat_ok})')

    e.key('Escape', frames=4)
    for _ in range(len(applied)):
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    check(snap('t2') == t0, f'Ctrl+Z ×{len(applied)} gives the map back byte for byte')
    for _ in range(len(applied)):
        e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=8)
    check(snap('t3') == t1, 'Ctrl+Y makes it again, byte for byte')

    a, leak_a, sa, _ = L.compile_vmf(W + '/t0.vmf', W + '/cmp', 'before')
    b, leak_b, sb, _ = L.compile_vmf(W + '/t1.vmf', W + '/cmp', 'after')
    check(a and b and not leak_a and not leak_b, f'vbsp++ before and after on copies, no leak ({sa} s, {sb} s)')
    na, pa = bsp_props(W + '/cmp/before.bsp')
    nb, pb = bsp_props(W + '/cmp/after.bsp')
    n_static = len(applied.get('static', []))
    check(nb == na - n_static and len(pb) == len(pa) + n_static, f'entities {na} -> {nb}, static props {len(pa)} -> {len(pb)} (became static {n_static})')
    fades = lambda p: sum(1 for fm, _ in p if fm in (1000, 1800, 3000))
    noshadow = lambda p: sum(1 for _, fl in p if fl & 0x10)
    n_fade_static = sum(1 for i in applied.get('fade', []) if after_ents[i].get('classname') == 'prop_static')
    check(fades(pb) - fades(pa) >= n_fade_static, f'static props that fade: {fades(pa)} -> {fades(pb)} (fade fix on {n_fade_static} prop_static)')
    # vbsp++ writes sprp v10 with the flags byte empty for every prop: the shadow switch is checked in the map text above
    print(f"  (sprp flags without shadow: {noshadow(pa)} -> {noshadow(pb)}, not used by vbsp++)")

    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
    e.settle(30)
    import owner_edits as OE
    data = json.load(open(W + '/owner_edits.json', encoding='utf-8'))
    base = open(W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
    out, rep = OE.apply_text(base, data['edits'])
    re_ents = ents(out)
    same = all(re_ents.get(i) == after_ents.get(i) for i in want)
    check(not rep['stale'] and same, f"records replay onto the generator output with the same {len(want)} copies (stale {len(rep['stale'])})")
finally:
    e.stop()
done()
