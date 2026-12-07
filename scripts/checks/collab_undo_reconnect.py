"""«Онлайн»: undo after the map server went down and came back. One real editor and a second participant on
the server without a window (it reads the map the way any editor that joins gets it).

- A draws two blocks and raises the ground, by real input; all three are on the server;
- the server is killed and started again; A gets back by itself, with a fresh copy of the map;
- A's undo list is as it was before the server went down;
- the second participant changes A's first block;
- A's Ctrl+Z takes the ground back and the second block away: the server has the same; the next Ctrl+Z (the first
  block, changed by someone else since) does nothing with a hint, and the other person's block stays.

    python -I scripts/checks/collab_undo_reconnect.py [scale]   (WF_COLLAB_EXE: the editor, RH_SERVER_EXE: the server)
"""
import copy, json, os, re, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault('WF_WINDOW', '1280x800')
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402
import terrain_h  # noqa: E402

SCALE = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
L.CONTROL = range(42720, 42740)
NAME = f'collab_undo_reconnect_{SCALE}'
L.init(NAME, 'ground', editors=1)
text = open(L.SB + '/sbassets/nm/maps/novaya_karta/novaya_karta.vmf', encoding='utf-8').read()
text = re.sub(r'entity\r?\n\{\r?\n\t"id" "\d+"\r?\n\t"classname" "prop_static".*?\r?\n\}\r?\n', '', text, flags=re.S)
S.SB = L.W
F = S.Folder('server', text, map_name='obschaya', autosave=600)
PW = {'a': 'анин-пароль', 'adm': 'админ-пароль'}

P = (256, 256)                                  # the raised ground
B1 = ((-896, -832), (-768, -704))               # the first block, corners on the ground
B2 = ((-512, -832), (-384, -704))               # the second block
CAM = lambda p: ([p[0], p[1] - 700, 650], [40, 90])  # noqa: E731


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
        until(f'{ed.who} window closed', lambda: not ed.rect('together:panel'), 5)
    return s


def copy_of(ed):
    p = f'{L.W}/{ed.who}_copy.vmf'
    ed.collab('save_copy', path=p)
    t = open(p, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    open(p, 'w', encoding='utf-8', newline='\n').write(t)
    return p


def server_copy():
    """The map as a participant joining now gets it."""
    c = S.Client(F.port, 'Админ', PW['adm'])
    p = f'{L.W}/second_copy.vmf'
    open(p, 'w', encoding='utf-8', newline='\n').write((c.map or '').replace('\r\n', '\n'))
    c.close()
    return p


def solids(path):
    """Solid id -> its text."""
    t = open(path, encoding='utf-8').read()
    return {int(re.search(r'"id" "(\d+)"', m.group(2)).group(1)): m.group(0) for m in re.finditer(r'\n(\t*)solid\n\1\{\n(.*?)\n\1\}', t, re.S)}


def height(path, p):
    return round(terrain_h.Terrain(path).height(*p), 2)


def undo_list(ed):
    return [g['label'] for g in ed.call(cmd='history')['undo']]


def view_mid(ed):
    v = ed.call(cmd='ui')['view_rect']
    return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]


def screen(ed, p, z=0.0):
    return ed.call(cmd='house', op='screen', pts=[[p[0], p[1], z]])['px'][0]


def look(ed, cam):
    ed.call(cmd='camera', pos=cam[0], ang=cam[1])
    ed.settle(6)


def tool(ed, group, name):
    ed.key('Escape')
    if not ed.rect(name):
        ed.click(group, frames=6)
    if not ed.rect(name) and ed.rect(f'{group[:6]}more:{group[6:]}'):
        ed.click(f'{group[:6]}more:{group[6:]}', frames=6)
    if not until(name, lambda: ed.rect(name), 5):
        return False
    ed.click(name, frames=6)
    ed.settle(6)
    return True


def block(ed, corners, z):
    """A block drawn by a drag of «Блок» over the ground: its id."""
    before = set(solids(copy_of(ed)))
    if not tool(ed, 'group:build', 'tool:Блок'):
        return None
    mid = ((corners[0][0] + corners[1][0]) / 2, (corners[0][1] + corners[1][1]) / 2)
    look(ed, CAM(mid))
    ed.click('daylight:offer_no') if ed.rect('daylight:offer_no') else None
    a, b = screen(ed, corners[0], z), screen(ed, corners[1], z)
    n0 = len(undo_list(ed))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    until(f'{ed.who} block step', lambda: len(undo_list(ed)) == n0 + 1, 10)
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    new = set(solids(copy_of(ed))) - before
    return min(new) if len(new) == 1 else None


def raise_ground(ed, at, z):
    if not tool(ed, 'group:ground', 'tool:Лепить'):
        return False
    until(f'{ed.who} brush card', lambda: ed.rect('terrain:brush:raise'), 10)
    ed.click('terrain:brush:raise')
    look(ed, CAM(at))
    ed.click('daylight:offer_no') if ed.rect('daylight:offer_no') else None
    p = screen(ed, at, z)
    n0 = len(undo_list(ed))
    ed.inp(*([{'move': p}, {'wait': 3}, {'press': 'left'}] + [s for k in range(30) for s in ({'move': [p[0] + 4 * (k % 8), p[1] - 2 * (k % 3)]}, {'wait': 1})] + [{'release': 'left'}]), frames=10)
    ok = until(f'{ed.who} stroke step', lambda: len(undo_list(ed)) == n0 + 1, 10)
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    return ok


def ctrl_z(ed):
    ed.inp({'move': view_mid(ed)}, frames=2)
    ed.ctrl('Z')
    ed.settle(6)


def other_changes(sid):
    """The second participant gives solid `sid` another material, as a whole change of the block."""
    c = S.Client(F.port, 'Админ', PW['adm'])
    key = {'k': 'solid', 'v': sid}
    st = c.facts([key])[0]['state']
    after = copy.deepcopy(st)

    def swap(v):
        if isinstance(v, str) and '"material"' in v:
            return re.sub(r'"material" "[^"]*"', '"material" "DEV/DEV_MEASUREGENERIC01B"', v)
        if isinstance(v, list):
            return [swap(x) for x in v]
        if isinstance(v, dict):
            return {k: swap(x) for k, x in v.items()}
        return v
    after = swap(after)
    r = c.op([{'key': key, 'before': st, 'after': after}])
    c.close()
    return r and r['t'] == 'ack'


F.start()
owner_code = F.owner_code()
adm_code = code_of(cli('invite', 'owner'))
check(bool(owner_code and adm_code), 'server: owner invitations')
S.Client(F.port, 'Админ', PW['adm'], invite=adm_code).close()
A = None
try:
    A = Ed('a', scale=SCALE)
    sa = connect(A, 'Аня', PW['a'], owner_code)
    check(bool(sa), 'A is on the server')
    c0 = copy_of(A)
    h0 = height(c0, P)
    z1 = height(c0, B1[0])
    z2 = height(c0, B2[0])

    # ---------------------------------------------------------------- A's work before the server goes down
    b1 = block(A, B1, z1)
    b2 = block(A, B2, z2)
    check(b1 is not None and b2 is not None, f'A draws two blocks with «Блок» ({b1}, {b2})')
    check(raise_ground(A, P, h0), 'A raises the ground with «Лепить»: one step')
    check(A.quiet(15), 'all of it is taken by the server')
    before = undo_list(A)
    srv = server_copy()
    hp = height(srv, P)
    check(b1 in solids(srv) and b2 in solids(srv) and hp > h0 + 4, f'the server has both blocks and the raised ground ({h0} -> {hp})')
    A.shot('1_before_restart')

    # ---------------------------------------------------------------- the server is killed and started again
    F.kill()
    until('A notices', lambda: A.st()['phase'] != 'live', 30)
    F.start()
    check(until('A back', lambda: A.st()['phase'] == 'live' and A.call(cmd='status').get('loaded'), 120) is not None, 'server killed and started: A gets back by itself')
    A.quiet(10)
    after = undo_list(A)
    check(after == before, f'after the return A\'s undo list is what it was ({len(before)} -> {len(after)}: {after[-3:]})')
    A.shot('2_after_restart')

    # ---------------------------------------------------------------- someone else changes the first block
    check(other_changes(b1), 'the second participant changes A\'s first block')
    check(until('A has it', lambda: 'DEV/DEV_MEASUREGENERIC01B' in solids(copy_of(A)).get(b1, ''), 15) is not None, 'A sees that change')

    # ---------------------------------------------------------------- A's Ctrl+Z after the return
    look(A, CAM(P))
    ctrl_z(A)
    A.quiet(10)
    srv = server_copy()
    hs, ha = height(srv, P), height(copy_of(A), P)
    check(abs(hs - h0) < 0.5 and abs(ha - h0) < 0.5, f'Ctrl+Z takes the raised ground back, in A and on the server ({hp} -> A {ha}, server {hs}, start {h0})')
    ctrl_z(A)
    A.quiet(10)
    srv = server_copy()
    check(b2 not in solids(srv) and b2 not in solids(copy_of(A)), 'the next Ctrl+Z takes the second block away, in A and on the server')
    A.shot('3_undone')
    n = len(undo_list(A))
    ctrl_z(A)
    A.quiet(10)
    A.shot('4_refused_hint')
    srv = server_copy()
    kept = solids(srv).get(b1, '')
    check(n > 0 and len(undo_list(A)) == n and'DEV/DEV_MEASUREGENERIC01B' in kept, f'Ctrl+Z on the block someone changed since does nothing: the step stays, the other person\'s block is whole ({n} -> {len(undo_list(A))})')
    check(solids(copy_of(A)).get(b1) is not None, 'A still has that block')
finally:
    if A:
        A.kill()
    F.kill()
L.finish(NAME)
