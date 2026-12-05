"""Own textures in «Онлайн», through the map's shared content, with real editors on a standing server. A makes own
textures of every kind from pictures (plain, relief, shine, glow, flowing, spinning, frames, a sky, its own water)
and puts them on blocks, the sky and the water; it hangs a mirror and a screen. B sees each of them: the files come
into its server pack byte for byte, its blocks get the textures, the sky name and the water are A's. A changes an
already sent texture: it is made anew under a free name and the map takes it everywhere, at B too. A texture over
the server's per-file limit is not sent, and the list says why and who. A viewer may not make an own texture, and the
server refuses content a viewer offers. The server keeps the map; B's draft build with the game's own compilers
carries every file that came and makes the water water (a fluid in the physics lump).

    python -I scripts/checks/server_owntex.py   (WF_COLLAB_EXE, RH_SERVER_EXE, WF_SCALE, RH_LAYOUT=full, WF_TOOLSPP=none)
"""
import glob, hashlib, json, os, re, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402
from assetslib import box, brick, bsp_pak_names, bsp_texdata_names, bsp_lump, png, WALL  # noqa: E402

L.CONTROL = range(42260, 42280)
SCALE = float(os.environ.get('WF_SCALE') or 1.0)
FULL = os.environ.get('RH_LAYOUT', '').lower() == 'full'
PW = {'a': 'хозяйка-пароль', 'b': 'петин-пароль', 'c': 'зинин-пароль'}
HERE = os.path.dirname(os.path.abspath(__file__))


def sha(b):
    return hashlib.sha256(b).hexdigest()


def code_of(text):
    return text.split('):', 1)[1].split()[0] if '):' in text else ''


def cli(f, *words):
    return subprocess.run([f.exe, *words], capture_output=True, timeout=30).stdout.decode('utf-8', 'replace')


def connect(ed, f, user, password, invite=None):
    until(f'{ed.who} up', lambda: ed.call(cmd='app', op='state') is not None, 120)
    ed.collab('server', addr=f'127.0.0.1:{f.port}', user=user, password=password, invite=invite)
    st = until(f'{ed.who} trust or live', lambda: (lambda s: s['phase'] in ('trust', 'live') and s)(ed.st()), 60)
    if st and st['phase'] == 'trust':
        ed.collab('trust', yes=True)
    until(f'{ed.who} live', lambda: ed.st()['phase'] == 'live', 120)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)


def shared(ed):
    return ed.call(cmd='assets', op='shared')


def place(ed, lo, hi, m):
    """A block with material `m`. The vmt is on disk a moment before the editor mounts it, so a fresh one may not be
    known yet."""
    def once():
        try:
            r = ed.call(cmd='brush', op='box', lo=lo, hi=hi, material=m)
            # a texture made while a block is chosen goes onto it: the next card must not repaint this one
            ed.call(cmd='brush', op='clear')
            ed.call(cmd='face', op='clear')
            return r or True
        except RuntimeError as e:
            if 'no material' in str(e):
                return None
            raise
    return until(f'a block of {m}', once, 15)


def mine_dir(ed):
    return next((p['dir'] for p in ed.call(cmd='assets', op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)


def made(ed, stem, before=()):
    """The own material whose vmt is <stem>.vmt (or <stem>_N.vmt) and was not there `before`."""
    d = mine_dir(ed)
    if not d:
        return None
    for v in sorted(glob.glob(d + f'/materials/**/{stem}*.vmt', recursive=True)):
        m = v.replace('\\', '/').split('/materials/', 1)[1][:-4]
        if m not in before and not m.endswith(('_beneath', '_normal', '_b')):
            return m
    return None


def own_files(ed, m):
    """Every file of «Мои текстуры» the material `m` is made of: its vmt and the textures named after it. `ed` is the
    editor or its «Мои текстуры» folder."""
    d = (ed if isinstance(ed, str) else mine_dir(ed)).replace('\\', '/')
    out = {}
    for p in glob.glob(d + f'/materials/{m}*'):
        p = p.replace('\\', '/')
        rel = p.split(d + '/', 1)[1]
        stem = rel[len('materials/'):].rsplit('.', 1)[0]
        if stem == m or stem.startswith(m + '_'):
            out[rel] = open(p, 'rb').read()
    return out


def card_make(ed, pictures, title, before, **card):
    """Pictures dropped on the window, the card set, «Создать» pressed: the new material's name."""
    for p in pictures:
        ed.inp({'move': [640, 400]}, {'drag_file': p}, frames=2)
    ed.inp(*({'drop': p} for p in pictures), frames=8)
    c = until(f'card for {title}', lambda: (ed.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    if not c:
        return None
    ed.call(cmd='assets', op='card', id=c['id'], title=title, **card)
    until('card:create', lambda: ed.rect('card:create'), 10)
    ed.click('card:create', frames=8)
    if card.get('usage') == 'sky':
        return until(f'{title} made', lambda: made_sky(ed, title), 90)
    return until(f'{title} made', lambda: made(ed, title, before), 90)


def made_sky(ed, title):
    """The own sky named after `title` (skybox/<own folder>_<title>, six faces), once all six are there."""
    d = mine_dir(ed)
    if not d:
        return None
    for v in sorted(glob.glob(d + f'/materials/skybox/*_{title}ft.vmt')):
        m = v.replace('\\', '/').split('/materials/', 1)[1][:-len('ft.vmt')]
        if all(os.path.isfile(f'{d}/materials/{m}{s}.vmt') for s in ('ft', 'bk', 'lf', 'rt', 'up', 'dn')):
            return m
    return None


def received(ed, files):
    pack = shared(ed).get('pack')
    if not pack:
        return None
    for rel, data in files.items():
        p = f'{pack}/{rel}'
        if not os.path.isfile(p) or sha(open(p, 'rb').read()) != sha(data):
            return None
    return pack


# A and B side by side; the viewer comes in A's slot once A has left
L.init('srv_owntex', editors=2)
t = 16
solids = [box(-t, -t, -t, 512 + t, 512 + t, 0, WALL, 2), box(-t, -t, 256, 512 + t, 512 + t, 256 + t, WALL, 3),
          box(-t, -t, 0, 0, 512 + t, 256, WALL, 4), box(512, -t, 0, 512 + t, 512 + t, 256, WALL, 5),
          box(0, -t, 0, 512, 0, 256, WALL, 6), box(0, 512, 0, 512, 512 + t, 256, WALL, 7)]
text = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(solids) + '}\n'
        'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n'
        'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "256 256 200"\n}\n')
S.SB = L.W
# the server writes its map on this clock (it has no «save» command)
F = S.Folder('server', text, map_name='svoi', autosave=10, content={'file': 1})
F.start()
owner_code = F.owner_code()
b_code = code_of(cli(F, 'invite', 'editor'))
c_code = code_of(cli(F, 'invite', 'viewer'))
check(owner_code and b_code and c_code, 'invitations')
FILES = f'{L.W}/files'
os.makedirs(FILES, exist_ok=True)
pic = lambda name, w, h, f: png(f'{FILES}/{name}.png', w, h, f)
plain = pic('plain', 128, 128, brick)
relief = pic('relief', 128, 128, lambda x, y: (120 + 60 * ((x // 16 + y // 16) % 2),) * 3)
shine = pic('shine', 128, 128, lambda x, y: (90, 100, 140))
glow = pic('glow', 128, 128, lambda x, y: (255, 200, 40) if (x // 32 + y // 32) % 2 else (10, 10, 10))
flow = pic('flow', 128, 128, lambda x, y: (30, 90 + y % 64, 200))
spin = pic('spin', 128, 128, lambda x, y: (200, x % 128, 40))
frames = [pic(f'anim{k}', 64, 64, lambda x, y, k=k: ((60 * k) % 255, 120, 255 - 60 * k)) for k in range(4)]
sky = pic('nebo', 1024, 512, lambda x, y: (80, 140, 230) if y < 256 else (60, 110, 60))
# a still picture is capped at 1024² and packed to under 1 MB; twelve 512² frames in one texture are ~2 MB,
# over the server's 1 MB a file
big = [pic(f'big{k}', 512, 512, lambda x, y, k=k: ((x * 7919 + y * 104729 + k * 37) % 251, (x * 31 + y * 17 + k) % 253, (x * y + k * 11) % 255)) for k in range(12)]

A = B = C = None
try:
    A = Ed('a', scale=SCALE)
    B = Ed('b', scale=SCALE)
    connect(A, F, 'Хозяйка', PW['a'], owner_code)
    connect(B, F, 'Петя', PW['b'], b_code)
    for e in (A, B):
        check(e.call(cmd='ui').get('simple') is (not FULL), f'{e.who}: the editor is in «{"Полный" if FULL else "Простой"}», scale {SCALE}')

    # --- A makes one own texture of each kind and puts each on a block
    names = {}
    kinds = [('plain', [plain], {}), ('relief', [relief], {'relief': True}), ('shine', [shine], {'shiny': True}),
             ('glow', [glow], {'glow': True}), ('flow', [flow], {'motion': {'kind': 'flow', 'angle': 0, 'speed': 0.5}}),
             ('spin', [spin], {'motion': {'kind': 'spin', 'speed': 45}}), ('anim', frames, {'anim': True, 'fps': 4})]
    for k, (title, pics, card) in enumerate(kinds):
        m = card_make(A, pics, title, list(names.values()), usage='wall', **card)
        check(bool(m), f'A made «{title}» in «Онлайн»: {m}')
        if not m:
            continue
        names[title] = m
        A.call(cmd='assets', op='state')
        lo = [24 + 64 * k, 24, 0]
        place(A, lo, [lo[0] + 48, 72, 48], m)
    sky_m = card_make(A, [sky], 'nebo', list(names.values()), usage='sky')
    sky_name = (sky_m or '').replace('skybox/', '')
    sky_of = lambda e: ((e.call(cmd='world', op='info') or {}).get('sky') or '').lower()
    check(bool(sky_m) and until('A\'s sky set', lambda: sky_of(A) == sky_name.lower(), 15), f'A made a sky and the map took it: {sky_m} ({sky_of(A)})')
    made_w = A.call(cmd='water', op='create', rect=[288, 288, 480, 480], level=24, depth=40)
    check(made_w.get('created'), f'A made water: {made_w.get("material")}')
    own_w = A.call(cmd='water', op='own', colour=[40, 92, 160], see=400)
    water_m = (own_w.get('made') or '')
    check(water_m.startswith('mytex_') or 'water_svoya' in water_m, f'A gave it its own look: {water_m}')
    mir = A.call(cmd='game', op='mirror', at=[0, 160, 96], normal=[1, 0, 0])
    scr = A.call(cmd='game', op='screen', at=[512, 300, 110], normal=[-1, 0, 0])
    check(bool(mir) and bool(scr), f'A hung a mirror and a screen: {str(mir)[:80]} {str(scr)[:80]}')

    # what each kind is made of, as A has it
    files = {}
    for m in list(names.values()) + [water_m, water_m + '_beneath']:
        files.update(own_files(A, m))
    if sky_m:
        for s in ('ft', 'bk', 'lf', 'rt', 'up', 'dn'):
            files.update(own_files(A, f'{sky_m}{s}'))
    check(len(files) >= 2 * len(names) + 6, f'A\'s own files: {len(files)}')

    # --- B sees them
    pack = until('B has every own file', lambda: received(B, files), 180)
    lst = {e['path']: e for e in shared(B)['list']}
    have = shared(B).get('pack') or ''
    check(bool(pack), f'every own file is in B\'s server pack, byte for byte ({len(files)} files; not there: {[r for r in files if not os.path.isfile(f"{have}/{r}")][:5]})')
    # the sky's matching sides are one file under four names: it goes once, and nothing is dropped on the way
    notes_a = ' '.join(A.st().get('notes') or [])
    check('не ждёт' not in notes_a and 'Не передано' not in notes_a, f'A is told of nothing lost on the way ({notes_a[-160:]})')
    check(all(lst.get(r, {}).get('user') == 'Хозяйка' and lst[r].get('hash') == sha(d) for r, d in files.items()), 'the server lists each by its hash and who made it')
    st_b = B.call(cmd='assets', op='state')
    used = set(st_b.get('pack') or [])
    for title, m in names.items():
        check(f'materials/{m}.vmt' in used, f'B\'s map uses A\'s «{title}» and its build will pack it ({m})')
    check(not (st_b.get('missing') or []), f'B lacks nothing the map uses: {st_b.get("missing")}')
    winfo = B.call(cmd='water', op='info').get('look') or {}
    check(B.call(cmd='water', op='select', brush=made_w['created']) and (B.call(cmd='water', op='info').get('look') or {}).get('material', '').lower() == water_m.lower(), f'B\'s water has A\'s own look ({winfo.get("material")})')
    b_mirrors = B.call(cmd='game', op='mirrors')['mirrors']
    b_screens = B.call(cmd='game', op='screens')
    check(len(b_mirrors) == 1 and len(b_screens.get('screens') or []) == 1, f'B has A\'s mirror and screen ({len(b_mirrors)}, {len(b_screens.get("screens") or [])})')
    check(bool(sky_name) and sky_of(B) == sky_name.lower(), f'B\'s map has A\'s sky ({sky_of(B)})')
    for e in (A, B):
        e.call(cmd='camera', pos=[256, 300, 90], ang=[10, -90])
        e.settle(12)
        e.shot(f'1_blocks_{int(SCALE * 100)}')

    # --- A changes a texture already sent: made anew under a free name, the map takes it, B too
    old = names['plain']
    r = A.call(cmd='assets', op='edit_own', material=old)
    c = until('the edit card', lambda: (A.call(cmd='assets', op='state').get('cards') or [None])[0], 10)
    A.call(cmd='assets', op='card', id=c['id'], shiny=True)
    until('card:create', lambda: A.rect('card:create'), 10)
    A.click('card:create', frames=8)
    new = until('the changed one', lambda: made(A, 'plain', list(names.values())), 60)
    check(bool(new) and new != old, f'the change is a new texture: {old} → {new}')
    files_new = own_files(A, new) if new else {}
    got = until('B has the changed one', lambda: received(B, files_new) and f'materials/{new}.vmt' in set(B.call(cmd='assets', op='state').get('pack') or []), 120)
    check(bool(got), 'B gets the changed texture and its block shows it')
    check(f'materials/{old}.vmt' not in set(B.call(cmd='assets', op='state').get('pack') or []), 'the old one is no longer on the map')
    # the swap is one step: undone at A, B has the old one back; done again, the new one
    b_pack = lambda: set(B.call(cmd='assets', op='state').get('pack') or [])
    A.call(cmd='undo')
    back = until('B has the old one back', lambda: f'materials/{old}.vmt' in b_pack() and f'materials/{new}.vmt' not in b_pack(), 30)
    A.call(cmd='redo')
    again = until('B has the new one again', lambda: f'materials/{new}.vmt' in b_pack() and f'materials/{old}.vmt' not in b_pack(), 30)
    check(bool(back) and bool(again), f'undo and redo of the swap at A reach B ({bool(back)}, {bool(again)})')
    names['plain'] = new

    # --- over the server's limit: not sent, and why
    big_m = card_make(A, big, 'big', list(names.values()), usage='wall', anim=True, fps=4)
    check(bool(big_m), f'A made the big texture: {big_m}')
    if big_m:
        place(A, [24, 440, 0], [72, 488, 48], big_m)
        bigs = {r: d for r, d in own_files(A, big_m).items() if len(d) > 1 << 20}
        check(bool(bigs), f'the noise texture is over 1 MB: {[(r, len(d)) for r, d in own_files(A, big_m).items()]}')
        refused = until('listed as refused', lambda: (lambda l: all('больше предела' in (l.get(r, {}).get('refused') or '') for r in bigs) and l)({e['path']: e for e in shared(B)['list']}), 60)
        check(bool(refused) and all(refused[r]['user'] == 'Хозяйка' for r in bigs), f'B\'s list says it was not sent, why and by whom')
        notes = ' '.join(A.st().get('notes') or [])
        check('больше предела' in notes, f'A is told in words ({notes[-160:]})')
        check(not any(os.path.exists(f'{shared(B)["pack"]}/{r}') for r in bigs), 'the big file does not reach B')

    # --- a viewer may not make an own texture; the server refuses content a viewer offers. A's part is done (its
    # files are read from disk below): it leaves, and the viewer starts in its slot
    A_MINE = mine_dir(A)
    A.kill()
    A = None
    C = Ed('c', scale=SCALE)
    connect(C, F, 'Зина', PW['c'], c_code)
    C.inp({'move': [640, 400]}, {'drag_file': plain}, frames=2)
    C.inp({'drop': plain}, frames=8)
    time.sleep(1)
    cards = C.call(cmd='assets', op='state').get('cards') or []
    r = C.try_call(cmd='assets', op='import', paths=[plain])
    check(not cards and not r[0], f'a viewer gets no card and its import is refused ({r[1] if not r[0] else r})')
    cl = S.Client(F.port, 'Зина', PW['c'])
    w = cl.offer([('materials/rh_viewer/x.vtf', b'x' * 100)])
    ref = (w or {}).get('refused') or []
    check(ref and ref[0].get('why') == 'role', f'the server refuses content a viewer offers: {ref[:1]}')
    cl.close()
    C.kill()
    C = None

    # --- the server keeps the map
    saved = until('the server saved it', lambda: (lambda t: all(m.upper() in t.upper() for m in names.values()) and t)(F.saved_text()), 60)
    check(bool(saved) and sky_name.lower() in saved.lower() and water_m.upper() in saved.upper(), 'the server\'s saved map names every own texture, the sky and the water')

    # --- B builds with the game's own compilers
    B.call(cmd='compile', op='start', mode='draft')
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = B.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running'):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'B\'s draft build: exit {job.get("exit")} {job.get("error")}')
    bsp = (job.get('finished') or {}).get('out')
    if bsp and os.path.isfile(bsp):
        logs = ' | '.join(open(lf, encoding='latin1', errors='replace').readline().strip() for lf in glob.glob(os.path.join(os.path.dirname(bsp), '*vbsp*.log')))
        print('build log:', logs, flush=True)
        pak = bsp_pak_names(bsp)
        all_files = {}
        for m in list(names.values()) + [water_m, water_m + '_beneath']:
            all_files.update(own_files(A_MINE, m))
        if sky_m:
            for s in ('ft', 'bk', 'lf', 'rt', 'up', 'dn'):
                all_files.update(own_files(A_MINE, f'{sky_m}{s}'))
        wrong = [r for r, d in all_files.items() if pak.get(r) != d]
        check(not wrong, f'B\'s BSP carries every own file A made, byte for byte ({wrong[:5]})')
        tex = bsp_texdata_names(bsp)
        check(all(m.lower() in tex for m in names.values()), f'the blocks\' faces use the own textures ({sorted(tex)[:12]})')
        ents = bsp_lump(open(bsp, 'rb').read(), 0).decode('latin1').lower()
        check(f'"skyname" "{sky_name.lower()}"' in ents, 'the map\'s sky is A\'s')
        classes = sorted(set(re.findall(r'"classname" "([^"]+)"', ents)))
        # the screen is hung without a camera here: its camera is put by clicks (assets_screen)
        check('func_reflective_glass' in classes and 'func_monitor' in classes, f'the mirror and the screen are in it ({classes})')
        w = json.loads(subprocess.run([sys.executable, '-I', '-X', 'utf8', HERE + '/bsp_water.py', bsp], capture_output=True, text=True, encoding='utf-8').stdout)
        check(any(f.get('surfaceprop') == 'water' for f in w['fluids']) and any(int(k, 16) & 0x20 for k in w['leaves']), f'the own water is water: {w["fluids"][:1]} {w["leaves"]}')
    else:
        check(False, f'no BSP at {bsp}')
    B.shot(f'2_built_{int(SCALE * 100)}')
finally:
    for e in (A, B, C):
        if e:
            e.kill()
    F.kill()
L.finish(f'server_owntex_{int(SCALE * 100)}{"_full" if FULL else ""}')
