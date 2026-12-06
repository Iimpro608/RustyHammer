"""The map's shared content with real editors (started through ownport.py) on a standing server. A has a model and
a material in a pack of its own library that B and C lack: A puts the model and a block of the material down, B sees a
«загружается…» box and then the model itself, the block gets its texture, the files sit in B's server pack with the
server's hash; B restarts and still has them; C comes late and gets them the same way. A file over the server's limit
is not sent, and everyone is told why and who placed it. B's draft build carries in one BSP both the files that came
from the server and the ceiling material of an addon only B has mounted. The server killed in the middle of a
download: B goes on from where it stopped once the server is back.

    python -I scripts/checks/server_content_eds.py      (WF_COLLAB_EXE: the editor, RH_SERVER_EXE: the server)
"""
import glob, hashlib, json, os, struct, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402
from assetslib import box, bsp_lump, bsp_pak_names, bsp_static_props, bsp_texdata_names, hl2_file, WALL  # noqa: E402

L.CONTROL = range(42200, 42220)
PW = {'a': 'хозяйка-пароль', 'b': 'петин-пароль', 'c': 'зинин-пароль'}
MODEL = 'models/rh_share/crate.mdl'
SRC = 'models/props_junk/wood_crate001a'
MAT = 'rh_share/wall'
HUGE = 'rh_share/huge'
# the ceiling's material: only in an addon B mounts through a project beside its copy of the server's map
ADDON_MAT = 'rh_addon_b/ceiling'
# B's draft build: tools++ from WF_TOOLSPP, or with WF_TOOLSPP=none the game's own compilers (in a stand-in game folder)
_tp = os.environ.get('WF_TOOLSPP')
BUILD = 'game compilers' if _tp == 'none' else 'tools++' if _tp else None


def sha(b):
    return hashlib.sha256(b).hexdigest()


def pack_files(root, files):
    for rel, data in files.items():
        p = f'{root}/{rel}'
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'wb').write(data)


def a_pack(base):
    """A's own pack: the crate under a name of its own, a brick material under another, a huge texture."""
    files = {}
    for ext in ('mdl', 'vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy'):
        b = bytearray(hl2_file(f'{SRC}.{ext}'))
        if ext == 'mdl':
            b[12:76] = MODEL[len('models/'):].encode().ljust(64, b'\0')
        files[f'models/rh_share/crate.{ext}'] = bytes(b)
    # a second model made long by bytes after its end (the reader stops at its own sizes): a download long enough to break
    b = bytearray(files['models/rh_share/crate.mdl'])
    b[12:76] = b'rh_share/big.mdl'.ljust(64, b'\0')
    b += hashlib.shake_256(b'big model').digest(60_000_000)
    b[76:80] = struct.pack('<i', len(b))
    files['models/rh_share/big.mdl'] = bytes(b)
    for ext in ('vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy'):
        files[f'models/rh_share/big.{ext}'] = files[f'models/rh_share/crate.{ext}']
    files[f'materials/{MAT}.vtf'] = hl2_file('materials/brick/brickwall001a.vtf')
    files[f'materials/{MAT}.vmt'] = f'"LightmappedGeneric"\n{{\n\t"$basetexture" "{MAT}"\n}}\n'.encode()
    # a VTF head and 85 MB after it: over the server's 80 MB limit
    files[f'materials/{HUGE}.vtf'] = hl2_file('materials/brick/brickwall001a.vtf')[:80] + hashlib.shake_256(b'huge').digest(85_000_000)
    files[f'materials/{HUGE}.vmt'] = f'"LightmappedGeneric"\n{{\n\t"$basetexture" "{HUGE}"\n}}\n'.encode()
    root = f'{base}/packs/rh-share'
    pack_files(root, files)
    json.dump({'name': 'Мои ящики', 'uid': 'rh-share', 'source': 'проверка', 'added': 1, 'on': True}, open(f'{root}/pack.json', 'w', encoding='utf-8'))
    return files


def b_addon(base):
    """An addons folder with one loose addon holding the ceiling material, and a project that mounts it. B keeps
    its copy of the server's map under base/data/together/<session>/, and the editor takes the first .rhproj up to
    five folders above a map: base itself."""
    root = f'{base}/addons_b'
    files = {f'materials/{ADDON_MAT}.vtf': hl2_file('materials/brick/brickwall001a.vtf'),
             f'materials/{ADDON_MAT}.vmt': f'"LightmappedGeneric"\n{{\n\t"$basetexture" "{ADDON_MAT}"\n\t"$surfaceprop" "concrete"\n}}\n'.encode()}
    pack_files(f'{root}/rh_addon_b', files)
    os.makedirs(f'{base}/out', exist_ok=True)
    json.dump({'format': 1, 'name': 'b', 'game_content': True, 'mounts': [{'kind': 'addons', 'path': root, 'on': True}], 'output': 'out'},
              open(f'{base}/b.rhproj', 'w', encoding='utf-8'), indent=1)
    return files


def connect(ed, f, user, password, invite=None):
    until(f'{ed.who} up', lambda: ed.call(cmd='app', op='state') is not None, 120)
    ed.collab('server', addr=f'127.0.0.1:{f.port}', user=user, password=password, invite=invite)
    st = until(f'{ed.who} trust or live', lambda: (lambda s: s['phase'] in ('trust', 'live') and s)(ed.st()), 60)
    if st and st['phase'] == 'trust':
        ed.collab('trust', yes=True)
    s = until(f'{ed.who} live', lambda: (lambda s: s['phase'] == 'live' and s)(ed.st()), 120)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)
    return s


def shared(ed):
    return ed.call(cmd='assets', op='shared')


def model_state(ed):
    return (shared(ed).get('models') or {}).get(MODEL)


def code_of(text):
    return text.split('):', 1)[1].split()[0] if '):' in text else ''


def cli(f, *words):
    import subprocess
    r = subprocess.run([f.exe, *words], capture_output=True, timeout=30)
    return r.stdout.decode('utf-8', 'replace')


def received(ed, files, names):
    """Each named file in the editor's server pack, byte for byte as A has it."""
    s = shared(ed)
    pack = s.get('pack')
    if not pack:
        return None
    for n in names:
        p = f'{pack}/{n}'
        if not os.path.isfile(p) or sha(open(p, 'rb').read()) != sha(files[n]):
            return None
    return pack


L.init('srv_content', editors=3)
t = 16
# a closed room, so that a draft build has no leak
solids = [box(-t, -t, -t, 512 + t, 512 + t, 0, WALL, 2), box(-t, -t, 256, 512 + t, 512 + t, 256 + t, ADDON_MAT.upper(), 3),
          box(-t, -t, 0, 0, 512 + t, 256, WALL, 4), box(512, -t, 0, 512 + t, 512 + t, 256, WALL, 5),
          box(0, -t, 0, 512, 0, 256, WALL, 6), box(0, 512, 0, 512, 512 + t, 256, WALL, 7)]
text = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(solids) + '}\n'
        'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n')
S.SB = L.W
F = S.Folder('server', text, map_name='sklad', autosave=600, content={'file': 80})
F.start()
owner_code = F.owner_code()
b_code = code_of(cli(F, 'invite', 'editor'))
c_code = code_of(cli(F, 'invite', 'viewer'))
check(owner_code and b_code and c_code, 'invitations')
files = a_pack(f'{L.W}/a')
model_files = [n for n in files if n.startswith('models/rh_share/crate.')]
mat_files = [f'materials/{MAT}.vmt', f'materials/{MAT}.vtf']
addon_files = b_addon(f'{L.W}/b')

A = Ed('a')
B = Ed('b')
C = None
try:
    connect(A, F, 'Хозяйка', PW['a'], owner_code)
    connect(B, F, 'Петя', PW['b'], b_code)
    ms = model_state(B)
    check(ms is None, f'B has no such model before ({ms})')

    # --- A puts its model and a block of its material down
    r = A.call(cmd='place', model=MODEL, pos=[256, 256, 0])
    A.call(cmd='brush', op='box', lo=[64, 64, 0], hi=[160, 160, 96], material=MAT)
    A.call(cmd='brush', op='box', lo=[320, 64, 0], hi=[416, 160, 96], material=HUGE)
    ms = None
    boxed = until('B shows the box', lambda: MODEL in shared(B)['boxed'] and shared(B), 20)
    check(bool(boxed), f'B draws a «загружается…» box while the model comes ({boxed and boxed["boxed"]})')
    if boxed:
        ids = [e['id'] for e in B.call(cmd='list', model=MODEL)['entities']]
        B.call(cmd='focus', ids=ids)
        label = until('the label', lambda: any(k.startswith('content:loading:') for k in (B.call(cmd='ui').get('rects') or {})), 10, step=0.05)
        check(bool(label), 'with the label over it')
        B.shot('1_loading')
        ms = (boxed.get('models') or {}).get(MODEL)
        check(ms and not ms['ok'] and ms['error'] == 'загружается…', f'the box is a stand-in, not the model ({ms})')
    real = until('B has the real model', lambda: (lambda m: m and m['ok'] and m)(model_state(B)), 90)
    check(bool(real) and real['tris'] > 12, f'then B draws the model itself, without a restart ({real})')
    stand = boxed and ms
    if stand and real:
        size = lambda m: [hi - lo for lo, hi in zip(m['min'], m['max'])]
        check(all(abs(a - b) <= max(8.0, 0.3 * b) for a, b in zip(size(stand), size(real))), f'the box was the model\'s size ({size(stand)} vs {size(real)})')
    pack = until('B has the files', lambda: received(B, files, model_files + mat_files), 60)
    check(bool(pack) and '/b/packs/server-' in pack, f'the model and material files are in B\'s server pack, byte for byte ({pack})')
    lst = {e['path']: e for e in shared(B)['list']}
    check(all(lst.get(n, {}).get('hash') == sha(files[n]) and lst[n]['user'] == 'Хозяйка' for n in model_files + mat_files),
          'the list names each file by its hash and who added it')
    huge = lst.get(f'materials/{HUGE}.vtf', {})
    check('больше предела' in (huge.get('refused') or '') and huge.get('user') == 'Хозяйка', f'a file over the limit is listed as not sent, why and by whom ({huge})')
    notes = ' '.join(A.st().get('notes') or [])
    check('Не передано' in notes and 'больше предела' in notes, f'A is told in words ({notes[-200:]})')
    check(not os.path.exists(f'{pack}/materials/{HUGE}.vtf'), 'the huge file does not reach B')
    st = B.call(cmd='assets', op='state')
    packed = set(st.get('pack') or [])
    want = {MODEL, f'materials/{MAT}.vmt', f'materials/{MAT}.vtf', 'models/rh_share/crate.vvd'}
    check(want <= packed, f'B\'s build packs the received files into the map like its own ({sorted(want - packed)} missing)')
    until('B quiet', lambda: shared(B)['fetch_total'] == shared(B)['fetch_done'] and not shared(B)['boxed'], 30)
    ui = B.call(cmd='ui').get('rects') or {}
    check(not any(k.startswith('content:loading:') for k in ui), 'the label is gone')
    B.shot('2_real')
    A.shot('2_real')
    for e in (A, B):
        e.call(cmd='camera', pos=[112, 420, 70], ang=[8, -90])
        e.settle(10)
        e.shot('2_wall')

    # --- B builds a draft with the files it got only from the server
    if BUILD:
        B.call(cmd='compile', op='start', mode='draft')
        job = {}
        t0 = time.time()
        while time.time() - t0 < 900:
            job = B.call(cmd='compile', op='status').get('job') or {}
            if job and not job.get('running'):
                break
            time.sleep(1)
        check(job.get('exit') == 0, f'B\'s draft build ({BUILD}): exit {job.get("exit")} {job.get("error")}')
        B.settle(6)
        B.shot('2_built')
        bsp = (job.get('finished') or {}).get('out')
        if bsp and os.path.isfile(bsp):
            for lf in sorted(glob.glob(os.path.join(os.path.dirname(bsp), '*.log'))):
                head = [l.strip() for l in open(lf, encoding='latin1', errors='replace').read().splitlines() if l.strip()][:2]
                print(f'build log {os.path.basename(lf)}: {" | ".join(head)}', flush=True)
            pak = bsp_pak_names(bsp)
            for n in model_files + mat_files:
                check(pak.get(n) == files[n], f'the BSP carries {n} as it came from the server')
            for n, d in addon_files.items():
                check(pak.get(n) == d, f'the same BSP carries {n} from B\'s addon, byte for byte')
            said = json.dumps(job.get('pak'), ensure_ascii=False)
            print(f'build pak: {said[:600]}', flush=True)
            check('rh_addon_b' in said, f'the build names the addon it took the ceiling from ({said[:300]})')
            check(f'materials/{HUGE}.vtf' not in pak, 'the file that never came is not in the BSP')
            props = bsp_static_props(bsp)
            ents = bsp_lump(open(bsp, 'rb').read(), 0).decode('latin1').lower()
            check(MODEL in props or f'"{MODEL}"' in ents, f'the crate is in the map (static props {props}, else the entity lump)')
            tex = bsp_texdata_names(bsp)
            check(MAT in tex, f'the block\'s faces use the received material ({sorted(tex)})')
        else:
            check(False, f'no BSP at {bsp}')
    else:
        print('not run: B\'s build (no compilers: set WF_TOOLSPP to tools++ or to none)', flush=True)

    # --- B restarts: nothing comes again, the model is there
    B.kill()
    B = Ed('b')
    connect(B, F, 'Петя', PW['b'])
    real = until('B has the model after restart', lambda: (lambda m: m and m['ok'] and m)(model_state(B)), 60)
    s = shared(B)
    check(bool(real) and s['fetch_total'] == 0, f'after a restart B has the model at once and fetches nothing ({real}, {s["fetch_total"]})')
    B.shot('3_restart')

    # --- C comes late
    C = Ed('c')
    connect(C, F, 'Зина', PW['c'], c_code)
    real = until('C has the model', lambda: (lambda m: m and m['ok'] and m)(model_state(C)), 90)
    check(bool(real), f'a late joiner gets the model too ({real})')
    check(bool(until('C has the files', lambda: received(C, files, model_files + mat_files), 30)), 'and the files, byte for byte')
    C.call(cmd='focus', ids=[e['id'] for e in C.call(cmd='list', model=MODEL)['entities']])
    C.settle(10)
    C.shot('4_late')

    # --- the server killed in the middle of a download, then back
    C.kill()
    C = None
    # a second model, 60 MB, that A has and the others lack
    stem = 'models/rh_share/big'

    big = {n: d for n, d in files.items() if n.startswith(stem + '.')}

    A.call(cmd='place', model=f'{stem}.mdl', pos=[100, 400, 0])
    until('server has the big model', lambda: any(e['path'] == f'{stem}.mdl' and not e.get('coming') and e.get('hash') for e in shared(A)['list']), 60)
    B.kill()
    B = Ed('b')
    # B comes back and starts fetching; the server is killed while it does
    connect(B, F, 'Петя', PW['b'])
    part = until('B has part of it', lambda: (lambda f: f and f['hash'] == sha(big[f'{stem}.mdl']) and 0 < f['have'] < f['bytes'] and f)(shared(B)['fetching']), 30, step=0.02)
    F.kill()
    have = part['have'] if part else 0
    check(bool(part), f'B is in the middle of the file when the server is killed ({part})')
    F.start()
    back = until('B back', lambda: B.st()['phase'] == 'live', 120)
    check(bool(back), 'B comes back on its own')
    again = until('B fetching again', lambda: shared(B)['fetching'] or received(B, big, [f'{stem}.mdl']), 30, step=0.02)
    check(isinstance(again, str) or (again and again['have'] >= have), f'and goes on from {have} bytes, not from the start ({again})')
    done = until('B has the big model', lambda: received(B, big, [f'{stem}.mdl']), 60)
    check(bool(done), 'and finishes the file, byte for byte')
    B.shot('5_resumed')
finally:
    for e in (A, B, C):
        if e:
            e.kill()
    F.kill()
L.finish('server_content_eds')
