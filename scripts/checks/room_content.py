"""The map's shared content in a room started inside an editor (no standing server). A has a model and a material in a
pack of its own library that B lacks; A starts the room from the menu, B joins by address and code, A puts the model
and a block of the material down: B gets the files in its room pack, byte for byte, draws the model itself, the list
names who added each file, and B's build would pack them.

    python -I scripts/checks/room_content.py      (WF_COLLAB_EXE: the editor)
"""
import hashlib, json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
from assetslib import box, hl2_file, WALL  # noqa: E402

L.CONTROL = range(42280, 42300)
L.SERVE = range(42300, 42320)
MODEL = 'models/rh_room/crate.mdl'
SRC = 'models/props_junk/wood_crate001a'
MAT = 'rh_room/wall'


def sha(b):
    return hashlib.sha256(b).hexdigest()


def a_pack(base):
    files = {}
    for ext in ('mdl', 'vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy'):
        b = bytearray(hl2_file(f'{SRC}.{ext}'))
        if ext == 'mdl':
            b[12:76] = MODEL[len('models/'):].encode().ljust(64, b'\0')
        files[f'models/rh_room/crate.{ext}'] = bytes(b)
    files[f'materials/{MAT}.vtf'] = hl2_file('materials/brick/brickwall001a.vtf')
    files[f'materials/{MAT}.vmt'] = f'"LightmappedGeneric"\n{{\n\t"$basetexture" "{MAT}"\n}}\n'.encode()
    root = f'{base}/packs/rh-room'
    for rel, data in files.items():
        os.makedirs(os.path.dirname(f'{root}/{rel}'), exist_ok=True)
        open(f'{root}/{rel}', 'wb').write(data)
    json.dump({'name': 'Ящики Ани', 'uid': 'rh-room', 'source': 'проверка', 'added': 1, 'on': True}, open(f'{root}/pack.json', 'w', encoding='utf-8'))
    return files


def shared(ed):
    return ed.call(cmd='assets', op='shared')


def received(ed, files):
    s = shared(ed)
    pack = s.get('pack')
    if not pack:
        return None
    for n, data in files.items():
        p = f'{pack}/{n}'
        if not os.path.isfile(p) or sha(open(p, 'rb').read()) != sha(data):
            return None
    return pack


L.init('room_content', 'dvor')
L.write_map([box(-16, -16, -16, 528, 528, 0, WALL, 2)],
            'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n')
files = a_pack(f'{L.W}/a')
A = B = None
room_pid = None
try:
    A = Ed('a')
    until('A up', lambda: A.call(cmd='app', op='state') is not None, 120)
    A.call(cmd='open', path=L.MAP, force=True)
    until('A map', lambda: A.call(cmd='status').get('loaded'), 120)
    A.click('menu:Править вместе')
    A.click('together:start')
    A.click('together:start:go')
    h = until('A hosting', lambda: (lambda s: s['phase'] == 'live' and (s.get('room') or {}).get('hosting') and s)(A.st()), 90)
    check(bool(h), 'A runs a room from its own editor')
    host = A.st()['room']['hosting']
    room_pid = host['pid']

    B = Ed('b')
    until('B up', lambda: B.call(cmd='app', op='state') is not None, 120)
    B.collab('join', addr=f'127.0.0.1:{host["port"]}', code=host['code'], name='Боря')
    check(bool(until('B live', lambda: B.st()['phase'] == 'live', 120)), 'B is in the room')
    until('B scene', lambda: B.call(cmd='status').get('loaded'), 120)

    A.call(cmd='place', model=MODEL, pos=[256, 256, 0])
    A.call(cmd='brush', op='box', lo=[64, 64, 0], hi=[160, 160, 96], material=MAT)
    pack = until('B has the files', lambda: received(B, files), 60)
    check(bool(pack) and '/b/packs/server-room-' in pack, f'the files come to B\'s room pack, byte for byte ({pack})')
    real = until('B has the model', lambda: (lambda m: m and m['ok'] and m)((shared(B).get('models') or {}).get(MODEL)), 60)
    check(bool(real) and real['tris'] > 12, f'B draws the model itself ({real})')
    lst = {e['path']: e for e in shared(B)['list']}
    me = A.st().get('name') or (h.get('me') or {}).get('name')
    check(all(lst.get(n, {}).get('hash') == sha(files[n]) and lst[n].get('user') for n in files),
          f'the list names each file and who added it ({sorted({e.get("user") for e in lst.values()})}, A is {me})')
    packed = set(B.call(cmd='assets', op='state').get('pack') or [])
    check({MODEL, f'materials/{MAT}.vmt', f'materials/{MAT}.vtf'} <= packed, 'B\'s build would pack them')
    B.call(cmd='focus', ids=[e['id'] for e in B.call(cmd='list', model=MODEL)['entities']])
    B.settle(10)
    B.shot('1_room_model')
    B.click('menu:Править вместе')
    B.click('together:content')
    check(bool(until('list window', lambda: B.rect('content:list'), 8)), 'B opens «Общее содержимое…» in a room')
    B.settle(6)
    B.shot('2_room_list')
finally:
    for e in (A, B):
        if e:
            e.kill()
    # the room's server is A's child: stopped by its own PID when A did not take it along
    if room_pid:
        subprocess.run(['taskkill', '/PID', str(room_pid), '/F'], capture_output=True)
L.finish('room_content')
