"""«Онлайн» and ground blends with normals and texture sets: a standing server (rh-server in the sandbox) and two
real editors (host A and guest B) on a grass map.

- Stage 1: A makes an own texture with relief, adds it to the ground palette and paints the ground; B gets the
  same ground materials and byte-identical blend .vmt, layer normal and flat normal (if used);
- Stage 2: A makes an own texture from a set of maps (diffuse, OpenGL normal, roughness, AO, height), adds it and
  paints another spot on the ground; B gets the same ground materials and byte-identical stock blend .vmt,
  PBR_Brush _pbr.vmt companion, layer normals (_normal, _normalh), MRAO texture and flat normal (if used);
- Stage 3: A overwrites Stage 1's blend .vmt on host disk with old colour-only text and paints that spot again;
  the refreshed blend is written under a new content-addressed path (leaving the old path untouched so one path
  never holds two different contents in the room), both maps move their ground sides to it, and B's bytes for
  the refreshed blend match A's byte-for-byte.

    python -I scripts/checks/collab_ground_normal.py [scale]   (WF_COLLAB_EXE, RH_SERVER_EXE)
"""
import glob, math, os, re, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault('WF_WINDOW', '1280x800')
import collablib as L  # noqa: E402
from collablib import Ed, check, same, until  # noqa: E402
import srvlib as S  # noqa: E402
import terrain_h  # noqa: E402
from assetslib import brick, dirt, png  # noqa: E402

SCALE = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
L.CONTROL = range(42720, 42740)
NAME = f'collab_ground_normal_{SCALE}'
L.init(NAME, 'ground_normal')
GROUND_SRC = L.SB + '/sbassets/nm/maps/novaya_karta/novaya_karta.vmf'
text = open(GROUND_SRC, encoding='utf-8').read()
text = re.sub(r'entity\r?\n\{\r?\n\t"id" "\d+"\r?\n\t"classname" "prop_static".*?\r?\n\}\r?\n', '', text, flags=re.S)
S.SB = L.W
F = S.Folder('server', text, map_name='obschaya', autosave=600)
PW = {'a': 'анин-пароль', 'b': 'борин-пароль'}


def cli(*words):
    return subprocess.run([F.exe, *words], capture_output=True, timeout=30).stdout.decode('utf-8', 'replace')


def code_of(t):
    return t.split('):', 1)[1].split()[0] if '):' in t else ''


def connect(ed, user, password, invite):
    until(f'{ed.who} up', lambda: ed.call(cmd='app', op='state') is not None, 120)
    ed.collab('server', addr=f'127.0.0.1:{F.port}', user=user, password=password, invite=invite)
    until(f'{ed.who} asks to trust', lambda: ed.st()['phase'] in ('trust', 'live'), 60)
    if ed.st()['phase'] == 'trust':
        ed.collab('trust', yes=True)
    s = until(f'{ed.who} live', lambda: (lambda s: s['phase'] == 'live' and s)(ed.st()), 120)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)
    r = until(f'{ed.who} server window', lambda: ed.rect('together:panel'), 10)
    if r:
        ed.inp({'move': [r[2] - 22, r[1] + 21]}, {'wait': 2}, {'click': 'left'}, frames=6)
        check(until(f'{ed.who} window closed', lambda: not ed.rect('together:panel'), 5) is not None, f'{ed.who}: the server window closes with its cross')
    return s


def copy_of(ed):
    p = f'{L.W}/{ed.who}_copy.vmf'
    ed.collab('save_copy', path=p)
    t = open(p, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    open(p, 'w', encoding='utf-8', newline='\n').write(t)
    return p


def heights(ed, pts):
    t = terrain_h.Terrain(copy_of(ed))
    return [round(t.height(x, y), 2) for x, y in pts]


def blend(path):
    """Every displacement's alpha rows, in file order."""
    text = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    return [terrain_h._rows(b, 'alphas') for b in terrain_h._blocks(text)]


def undo_n(ed):
    return len(ed.call(cmd='history')['undo'])


def view_mid(ed):
    v = ed.call(cmd='ui')['view_rect']
    return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]


def screen(ed, p):
    x, y = p[0], p[1]
    return ed.call(cmd='house', op='screen', pts=[[x, y, h0.get((x, y), 0)]])['px'][0]


def take(ed, tool):
    ed.key('Escape')
    if not ed.rect(tool):
        ed.click('group:ground')
    if not until(tool, lambda: ed.rect(tool), 5):
        return False
    ed.click(tool)
    ed.settle(6)
    return ed.call(cmd='ui').get('tool') == 'Terrain'


def look(ed, cam):
    ed.call(cmd='camera', pos=cam[0], ang=cam[1])
    ed.settle(6)


def drag(at, n=30, dx=4):
    return [{'move': at}, {'wait': 3}, {'press': 'left'}] + [s for k in range(n) for s in ({'move': [at[0] + dx * (k % 8), at[1] - 2 * (k % 3)]}, {'wait': 1})] + [{'release': 'left'}]


def card_box(ed):
    return ed.rect('terrain:brush:raise')


def pick_swatch(ed, pick, top):
    r = ed.rect(pick)
    for _ in range(16):
        r = ed.rect(pick)
        if not (r and top) or top[1] - 2 <= r[1] <= top[1] + 30:
            break
        ed.inp({'move': [(top[0] + top[2]) / 2, top[3]]}, {'wheel': -1.0 if r[1] > top[1] else 1.0}, frames=4)
    if not r:
        raise RuntimeError(f'no rect {pick}')
    ed.inp({'move': [(r[0] + r[2]) / 2, r[1] + min(18, (r[3] - r[1]) / 2)]}, {'wait': 2}, {'click': 'left'}, frames=6)


def mats(path):
    """The material of every displaced side, in file order."""
    text = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    return [re.search(r'"material" "([^"]+)"', b).group(1).upper() for b in terrain_h._blocks(text)]


def mine_dir(ed):
    return next((p['dir'] for p in ed.call(cmd='assets', op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)


def made(ed, stem):
    d = mine_dir(ed)
    for v in sorted(glob.glob((d or '?') + f'/materials/**/{stem}*.vmt', recursive=True)):
        m = v.replace('\\', '/').split('/materials/', 1)[1][:-4]
        if not m.endswith(('_beneath', '_normal', '_normalh', '_mrao', '_pbr', '_b')):
            return m
    return None


def host_path(ed, rel):
    roots = [ed.call(cmd='assets', op='state').get('root'), mine_dir(ed)]
    for r in roots:
        if r:
            p = os.path.join(r, rel)
            if os.path.isfile(p):
                return p
    return None


def guest_bytes(ed, rel):
    sh = ed.call(cmd='assets', op='shared') or {}
    for key in ('pack', 'alt_pack'):
        d = sh.get(key)
        if d:
            p = os.path.join(d, rel)
            if os.path.isfile(p):
                return open(p, 'rb').read()
    return None


def check_transferred(host, guest, rel, label):
    hp = until(f'host file {rel}', lambda: host_path(host, rel), 20)
    check(bool(hp), f'host has {label}: {rel}')
    if not hp:
        return None
    hb = open(hp, 'rb').read()
    gb = until(f'guest receives {rel}', lambda: guest_bytes(guest, rel), 90)
    check(gb == hb, f'guest received byte-identical {label}: {rel} (host {len(hb)} B, guest {len(gb) if gb is not None else None} B)')
    return hb


def vmt_kv(text):
    raw = re.sub(r'//[^\n]*', '', text.lstrip('\ufeff'))
    return {k.lower(): v for k, v in re.findall(r'"([^"]+)"\s+"([^"]+)"', raw)}


def height_pattern(x, y):
    v = 0.5 + 0.35 * math.sin(2.0 * math.pi * y / 64.0) + 0.15 * math.cos(2.0 * math.pi * x / 64.0)
    return max(0, min(255, round(v * 255.0)))


def normal_from_height(x, y, w, h, opengl, strength=2.4):
    hx0 = height_pattern((x - 1) % w, y) / 255.0
    hx1 = height_pattern((x + 1) % w, y) / 255.0
    hy0 = height_pattern(x, (y - 1) % h) / 255.0
    hy1 = height_pattern(x, (y + 1) % h) / 255.0
    dhdx = (hx1 - hx0) * 0.5 * strength
    dhdy = (hy1 - hy0) * 0.5 * strength
    nx = -dhdx
    ny = dhdy if opengl else -dhdy
    nz = 1.0
    ln = math.sqrt(nx * nx + ny * ny + nz * nz)
    enc = lambda c: max(0, min(255, round((c / ln * 0.5 + 0.5) * 255.0)))
    return (enc(nx), enc(ny), enc(nz))


def rough_grad(x, y):
    v = max(0, min(255, round(30 + 190 * x / 127.0)))
    return (v, v, v)


def ao_brick(x, y):
    row = y // 24
    off = 24 if row % 2 else 0
    mortar = y % 24 < 3 or (x + off) % 48 < 3
    v = 135 if mortar else 245
    return (v, v, v)


def disp_px(x, y):
    v = height_pattern(x, y)
    return (v, v, v)


T1 = (-1280, -256)   # Stage 1 & Stage 3: relief own texture
T2 = (768, -768)     # Stage 2: texture-set own texture
CAM = lambda p: ([p[0], p[1] - 700, 650], [40, 90])  # noqa: E731

h0 = {}
F.start()
owner_code = F.owner_code()
ed_code = code_of(cli('invite', 'editor'))
check(bool(owner_code and ed_code), 'server: owner and editor invitations')
A = B = None
try:
    A = Ed('a', scale=SCALE)
    B = Ed('b', scale=SCALE)
    sa = connect(A, 'Аня', PW['a'], owner_code)
    sb = connect(B, 'Боря', PW['b'], ed_code)
    check(sa and sb and sb.get('role') == 'editor', f'A and B live ({sa and sa.get("role")}, {sb and sb.get("role")})')
    check(same(A, B, timeout=20), 'both start from the same map')
    h0.update(zip([T1, T2], heights(B, [T1, T2])))

    # ---------------------------------------------------------------- Stage 1: own texture with relief
    pic1 = f'{L.W}/redtile.png'
    png(pic1, 128, 128, brick)
    A.inp({'move': view_mid(A)}, {'drag_file': pic1}, frames=2)
    A.inp({'drop': pic1}, frames=8)
    card1 = until('relief card', lambda: (A.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    own1 = None
    if card1:
        A.call(cmd='assets', op='card', id=card1['id'], title='redtile', usage='wall', relief=True)
        A.click('card:create', frames=8)
        own1 = until('relief own texture made', lambda: made(A, 'redtile'), 90)
        until('A asset worker idle (stage 1)', lambda: A.call(cmd='assets', op='state').get('busy', 0) == 0, 30)
    check(bool(own1), f'stage 1: A created relief own texture: {own1}')
    A.call(cmd='brush', op='clear')
    A.call(cmd='face', op='clear')
    A.key('Escape')

    blend1 = None
    if own1 and take(A, 'tool:Красить'):
        A.call(cmd='disp', op='paint_add', material=own1)
        check(until('stage 1 tile in B', lambda: own1.lower() in str(B.call(cmd='disp', op='palette').get('extras') or '').lower(), 20) is not None, 'stage 1: tile reaches B')
        tiles = [s[0] for s in (A.call(cmd='ui').get('terrain_tool') or {}).get('swatches') or []]
        i1 = next((k for k, t in enumerate(tiles) if t.lower() == own1.lower()), None)
        if i1 is not None:
            pick_swatch(A, f'paint:swatch:{i1}', card_box(A))
            look(A, CAM(T1))
            n0 = undo_n(A)
            A.inp(*drag(screen(A, T1)), frames=10)
            until('stage 1 paint step', lambda: undo_n(A) == n0 + 1, 10)
            A.quiet(15)
            A.shot('1_a_relief_paint')
            A.key('Escape')
            A.call(cmd='tool', name='select')
            blend1 = next((m for m in mats(copy_of(A)) if m.startswith('RH_')), None)
    check(bool(blend1), f'stage 1: relief blend laid on ground ({blend1})')
    check(A.quiet(15) and same(A, B, timeout=20), 'stage 1: both maps agree')
    if blend1:
        check(mats(copy_of(B)) == mats(copy_of(A)), 'stage 1: B has the exact same ground materials')
        b1_bytes = check_transferred(A, B, f'materials/{blend1.lower()}.vmt', 'stage 1 blend .vmt')
        check_transferred(A, B, f'materials/{own1.lower()}.vtf', 'stage 1 colour .vtf')
        check_transferred(A, B, f'materials/{own1.lower()}_normal.vtf', 'stage 1 own normal .vtf')
        if b1_bytes:
            b1_text = b1_bytes.decode('utf-8')
            kv1 = vmt_kv(b1_text)
            check('$bumpmap' in kv1 and '$bumpmap2' in kv1, f'stage 1 blend names both bumps: {kv1}')
            check('$ssbump' not in b1_text.lower(), 'stage 1 blend has no $ssbump')
            for k in ('$bumpmap', '$bumpmap2'):
                val = kv1.get(k, '').lower()
                if 'flat_normal' in val:
                    check_transferred(A, B, f'materials/{val}.vtf', f'stage 1 flat normal ({val})')
    look(B, CAM(T1))
    B.shot('1_b_relief_paint')

    # ---------------------------------------------------------------- Stage 2: own texture from a set of maps
    set_dir = f'{L.W}/set1'
    wall_diff = png(f'{set_dir}/wallset_diff.png', 128, 128, dirt)
    png(f'{set_dir}/wallset_nor_gl.png', 128, 128, lambda x, y: normal_from_height(x, y, 128, 128, True))
    png(f'{set_dir}/wallset_rough.png', 128, 128, rough_grad)
    png(f'{set_dir}/wallset_ao.png', 128, 128, ao_brick)
    png(f'{set_dir}/wallset_disp.png', 128, 128, disp_px)
    A.inp({'move': view_mid(A)}, {'drag_file': wall_diff}, frames=2)
    A.inp({'drop': wall_diff}, frames=8)
    card2 = until('set card', lambda: (A.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    check(bool(card2 and card2.get('set')), f'stage 2: set card detected sibling maps: {card2 and card2.get("set")}')
    own2 = None
    if card2:
        A.call(cmd='assets', op='card', id=card2['id'], title='wallset', usage='wall')
        A.click('card:create', frames=8)
        own2 = until('set own texture made', lambda: made(A, 'wallset'), 90)
        until('A asset worker idle (stage 2)', lambda: A.call(cmd='assets', op='state').get('busy', 0) == 0, 30)
    check(bool(own2), f'stage 2: A created set own texture: {own2}')
    A.call(cmd='brush', op='clear')
    A.call(cmd='face', op='clear')
    A.key('Escape')

    blend2 = None
    if own2 and take(A, 'tool:Красить'):
        A.call(cmd='disp', op='paint_add', material=own2)
        check(until('stage 2 tile in B', lambda: own2.lower() in str(B.call(cmd='disp', op='palette').get('extras') or '').lower(), 20) is not None, 'stage 2: tile reaches B')
        tiles = [s[0] for s in (A.call(cmd='ui').get('terrain_tool') or {}).get('swatches') or []]
        i2 = next((k for k, t in enumerate(tiles) if t.lower() == own2.lower()), None)
        if i2 is not None:
            pick_swatch(A, f'paint:swatch:{i2}', card_box(A))
            look(A, CAM(T2))
            n0 = undo_n(A)
            A.inp(*drag(screen(A, T2)), frames=10)
            until('stage 2 paint step', lambda: undo_n(A) == n0 + 1, 10)
            A.quiet(15)
            A.shot('2_a_set_paint')
            A.key('Escape')
            A.call(cmd='tool', name='select')
            blend2 = next((m for m in mats(copy_of(A)) if m.startswith('RH_') and m != blend1), None)
    check(bool(blend2), f'stage 2: set blend laid on ground ({blend2})')
    check(A.quiet(15) and same(A, B, timeout=20), 'stage 2: both maps agree')
    if blend2:
        check(mats(copy_of(B)) == mats(copy_of(A)), 'stage 2: B has the exact same ground materials')
        b2_bytes = check_transferred(A, B, f'materials/{blend2.lower()}.vmt', 'stage 2 stock blend .vmt')
        pbr2_bytes = check_transferred(A, B, f'materials/{blend2.lower()}_pbr.vmt', 'stage 2 companion _pbr.vmt')
        check_transferred(A, B, f'materials/{own2.lower()}.vtf', 'stage 2 colour .vtf')
        check_transferred(A, B, f'materials/{own2.lower()}_normal.vtf', 'stage 2 stock normal .vtf')
        check_transferred(A, B, f'materials/{own2.lower()}_normalh.vtf', 'stage 2 height normal .vtf')
        check_transferred(A, B, f'materials/{own2.lower()}_mrao.vtf', 'stage 2 MRAO .vtf')
        if b2_bytes and pbr2_bytes:
            b2_text = b2_bytes.decode('utf-8')
            pbr2_text = pbr2_bytes.decode('utf-8')
            kv2 = vmt_kv(b2_text)
            check('$bumpmap' in kv2 and '$bumpmap2' in kv2, f'stage 2 stock blend has both bumps: {kv2}')
            check('$ssbump' not in b2_text.lower() and '$mraotexture' not in b2_text.lower(), 'stage 2 stock blend has no $ssbump or $mraotexture')
            check(
                b2_text.replace('\r\n', '\n').lower().endswith(f'\t">=dx120"\n\t{{\n\t\t"$fallbackmaterial" "{blend2.lower()}_pbr"\n\t}}\n}}\n'),
                f'stage 2 stock blend ends with >=DX120 fallback to {blend2.lower()}_pbr',
            )
            check('pbr_brush' in pbr2_text.lower() and f'{own2.lower()}_mrao' in pbr2_text.lower(), 'stage 2 companion is PBR_Brush with MRAO')
            for k in ('$bumpmap', '$bumpmap2'):
                val = kv2.get(k, '').lower()
                if 'flat_normal' in val:
                    check_transferred(A, B, f'materials/{val}.vtf', f'stage 2 flat normal ({val})')
    look(B, CAM(T2))
    B.shot('2_b_set_paint')

    # ---------------------------------------------------------------- Stage 3: stale blend brought up to date in room
    if blend1 and own1:
        b1_host_path = host_path(A, f'materials/{blend1.lower()}.vmt')
        check(bool(b1_host_path), f'stage 3: host blend path found: {b1_host_path}')
        if b1_host_path:
            orig_text = open(b1_host_path, encoding='utf-8', newline='').read()
            strip_keys = (
                '"$bumpmap"', '"$bumpmap2"', '"$bumptransform"', '"$bumptransform2"', '"$ssbump"',
                '"$envmap"', '"$envmaptint"', '"$normalmapalphaenvmapmask"', '"$basealphaenvmapmask"',
                '"$basetexturenoenvmap"', '"$basetexture2noenvmap"',
            )
            legacy = ''.join(l for l in orig_text.splitlines(True) if not any(k in l.lower() for k in strip_keys))
            open(b1_host_path, 'wb').write(legacy.encode('utf-8'))
            check('$bumpmap' not in open(b1_host_path, encoding='utf-8').read().lower(), 'stage 3: blend1 overwritten with old colour-only text')
            al_before3 = blend(copy_of(A))

            if take(A, 'tool:Красить'):
                tiles = [s[0] for s in (A.call(cmd='ui').get('terrain_tool') or {}).get('swatches') or []]
                i1 = next((k for k, t in enumerate(tiles) if t.lower() == own1.lower()), None)
                if i1 is not None:
                    pick_swatch(A, f'paint:swatch:{i1}', card_box(A))
                    look(A, CAM(T1))
                    A.inp(*drag(screen(A, T1)), frames=10)
                    A.quiet(15)
                    A.shot('3_a_refreshed')
                    A.key('Escape')
                    A.call(cmd='tool', name='select')

            blend1_new = until(
                'stage 3 refreshed blend replaces blend1 on ground',
                lambda: next((m for m in mats(copy_of(A)) if m.startswith('RH_') and m not in (blend1, blend2)), None),
                20,
            )
            check(bool(blend1_new), f'stage 3: refreshed blend moved ground to new path ({blend1} -> {blend1_new})')
            check(A.quiet(15) and same(A, B, timeout=20), 'stage 3: both maps agree after refresh')
            check(open(b1_host_path, encoding='utf-8', newline='').read() == legacy, 'stage 3: old blend file was left untouched on disk')
            if blend1_new:
                pa3 = copy_of(A)
                pb3 = copy_of(B)
                ma3 = mats(pa3)
                mb3 = mats(pb3)
                al3_a = blend(pa3)
                al3_b = blend(pb3)
                new_idx = [i for i, m in enumerate(ma3) if m == blend1_new]
                check(mb3 == ma3 and bool(new_idx), f'stage 3: B ground sides under stroke match A ({blend1_new}, {len(new_idx)} sides)')
                delta_a = sum(abs(x - y) for i in new_idx for ra, rb in zip(al3_a[i], al_before3[i]) for x, y in zip(ra, rb))
                delta_b = sum(abs(x - y) for i in new_idx for ra, rb in zip(al3_b[i], al_before3[i]) for x, y in zip(ra, rb))
                max_a = max((x for i in new_idx for r in al3_a[i] for x in r), default=0.0)
                max_b = max((x for i in new_idx for r in al3_b[i] for x in r), default=0.0)
                check(delta_a > 1.0 and max_a > 0.0, f'stage 3: painted alpha landed on host ({blend1_new}, delta={delta_a:.1f}, max={max_a:.1f})')
                check(
                    delta_b > 1.0 and max_b > 0.0 and [al3_b[i] for i in new_idx] == [al3_a[i] for i in new_idx],
                    f'stage 3: painted alpha landed on guest ({blend1_new}, delta={delta_b:.1f}, max={max_b:.1f})',
                )
                refreshed_bytes = check_transferred(A, B, f'materials/{blend1_new.lower()}.vmt', 'stage 3 refreshed blend .vmt')
                if refreshed_bytes:
                    rt = refreshed_bytes.decode('utf-8')
                    rkv = vmt_kv(rt)
                    check('$bumpmap' in rkv and '$bumpmap2' in rkv, f'stage 3: guest received refreshed blend with bumps: {rkv}')
                    check('$ssbump' not in rt.lower(), 'stage 3: refreshed blend has no $ssbump')
finally:
    for e in (A, B):
        if e:
            e.kill()
    if F.proc and F.proc.poll() is None:
        F.kill()

L.finish(NAME)
