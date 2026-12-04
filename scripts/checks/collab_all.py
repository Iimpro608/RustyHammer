"""«Онлайн»: the rows of the shared-editing matrix in one run, a headless server and two editors on a small
map with ground, everything on 127.0.0.1 and ports above 42000.

Real input in both editors; every row is asserted in the other editor's document (by fingerprint and by what the
row is about), and at the end in the file the server saved:
- a lamp put down with L and a click in A shows in B; A's Ctrl+Z takes it away in B, Ctrl+Y brings it back;
- a sculpt stroke in A («Рельеф», «Поднять») raises B's ground; one in B lowers A's elsewhere; A's Ctrl+Z
  lowers it back in B;
- a build area drawn in B («Оптимизация», «Нарисовать область») is in A's panel and in the saved file;
- Ctrl+S in A: the server saves; A's undo after that save still works and reaches B;
- B loses the network, puts a lamp down meanwhile; A moves on; B comes back and both hold the same map;
- the room code is in no log or settings file; a client speaking another protocol is refused in plain words;
- the server stops; the file it wrote opens to exactly the map both editors had.

    python -I scripts/checks/collab_all.py          (WF_COLLAB_EXE: the editor to test)
"""
import json, os, re, shutil, socket, struct, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, Server, check, same, until  # noqa: E402
import terrain_h  # noqa: E402

L.CONTROL = range(42140, 42160)
L.SERVE = range(42160, 42180)
L.init('sbtogether/all', 'ground')
GROUND_SRC = L.SB + '/sbassets/nm/maps/novaya_karta/novaya_karta.vmf'
text = open(GROUND_SRC, encoding='utf-8').read()
# the props need game content this sandbox has not got; the ground is what the run is about
text = re.sub(r'entity\r?\n\{\r?\n\t"id" "\d+"\r?\n\t"classname" "prop_static".*?\r?\n\}\r?\n', '', text, flags=re.S)
open(L.MAP, 'w', encoding='utf-8', newline='').write(text)
json.dump({'format': 1, 'name': 'ground', 'game_content': True, 'mounts': [], 'output': 'out'}, open(os.path.dirname(L.MAP) + '/ground.rhproj', 'w'), indent=1)

SERVER = Server()
A = B = None


def lamps(ed):
    return {e['id']: [round(v, 1) for v in e['origin']] for e in ed.call(cmd='list', **{'class': 'light'})['entities']}


def height_in(ed, x, y):
    """Ground height at (x, y) in the map as this editor holds it, written out and read back from the text."""
    p = f'{L.W}/{ed.who}_copy.vmf'
    ed.collab('save_copy', path=p)
    t = open(p, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    open(p, 'w', encoding='utf-8', newline='\n').write(t)
    return terrain_h.Terrain(p).height(x, y)


def file_height(path, x, y):
    t = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    q = f'{L.W}/file_h.vmf'
    open(q, 'w', encoding='utf-8', newline='\n').write(t)
    return terrain_h.Terrain(q).height(x, y)


def undo_n(ed):
    return len(ed.call(cmd='history')['undo'])


def screen(ed, p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def view_mid(ed):
    v = ed.call(cmd='ui')['view_rect']
    return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]


def place_lamp(ed):
    """L and a click in the middle of the view, in the mode where everything is at hand (Alt+1); the new lamp's id."""
    ed.key('Escape')
    ed.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=8)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    b0 = set(lamps(ed))
    m = view_mid(ed)
    ed.key('L')
    ed.inp({'move': [m[0], m[1] + 40]}, {'wait': 3}, {'click': 'left'}, {'wait': 3}, frames=6)
    ed.key('Escape')
    new = until(f'a lamp in {ed.who}', lambda: set(lamps(ed)) - b0, 10)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    return min(new) if new else None


def stroke(ed, brush, at, cam):
    # «Рельеф» through the command finder, as a person without the toolbar in view would
    ed.inp({'move': view_mid(ed)}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    ed.inp({'text': 'Рельеф: лепить'}, frames=4)
    ed.inp({'key': 'Enter'}, frames=10)
    until(f'{ed.who} terrain panel', lambda: ed.rect(f'terrain:brush:{brush}'), 10)
    ed.click(f'terrain:brush:{brush}')
    ed.call(cmd='camera', pos=cam[0], ang=cam[1])
    ed.settle(8)
    sp = screen(ed, at)
    n0 = undo_n(ed)
    ed.inp({'move': sp}, {'wait': 3}, {'press': 'left'}, *[{'move': [sp[0] + 4 * (k % 4), sp[1] - 2 * (k % 3)]} for k in range(30)], {'release': 'left'}, frames=10)
    ed.settle(10)
    ok = until(f'{ed.who} stroke step', lambda: undo_n(ed) == n0 + 1, 10)
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    return ok


def saved_upto(ed, seq):
    return until('the server saved', lambda: (lambda s: s and s['ok'] and s['seq'] >= seq and s)(ed.st().get('saved')), 30)


def proof(nonce, code):
    """The editor's answer to the server's challenge, as proto::proof makes it."""
    import hashlib
    c = ''.join(ch for ch in code.upper() if ch.isalnum()).replace('O', '0').replace('I', '1').replace('L', '1').encode()
    d = hashlib.sha256(b'rusty-hammer room\0' + nonce.encode() + b'\0' + c).digest()
    for _ in range(100_000):
        d = hashlib.sha256(d + c).digest()
    return d.hex()


def proto_refusal(port):
    """A client of another build: frames are a u32 length and a kind byte; JSON messages are kind 0."""
    s = socket.create_connection(('127.0.0.1', port), timeout=10)
    f = s.makefile('rwb')

    def read():
        n = struct.unpack('<I', f.read(4))[0]
        body = f.read(n)
        return json.loads(body[1:].decode('utf-8'))
    ch = read()
    msg = json.dumps({'t': 'hello', 'proto': 999, 'build': 'old', 'name': 'Старый', 'proof': proof(ch['nonce'], L.CODE), 'session': 'x', 'resume': None}).encode()
    f.write(struct.pack('<I', len(msg) + 1) + b'\0' + msg)
    f.flush()
    try:
        r = read()
    except (OSError, struct.error, ValueError):
        r = None
    s.close()
    return ch, r


try:
    A = Ed('a')
    B = Ed('b')
    A.join('Аня', SERVER.port)
    B.join('Боря', SERVER.port)
    check(same(A, B, timeout=20), 'both start from the same map')

    # ---------------------------------------------------------------- a point thing, both ways, undo and redo
    A.call(cmd='camera', pos=[256, -300, 400], ang=[40, 90])
    A.settle(6)
    lamp = place_lamp(A)
    check(lamp is not None and until('the lamp in B', lambda: lamps(B).get(lamp) == lamps(A).get(lamp), 10), f'point thing: A puts a lamp down, B has it ({lamp})')
    A.inp({'move': view_mid(A)}, frames=2)
    A.shot('before_undo')
    A.ctrl('Z')
    gone = until('gone in B', lambda: lamp not in lamps(B), 10)
    if not gone:
        print('     why:', A.try_call(cmd='undo'), flush=True)
    check(gone, f'point thing: A\'s Ctrl+Z takes it away in B (A has it: {lamp in lamps(A)}; notes: {A.st().get("notes", [])[-2:]}; undo: {[g.get("label") for g in A.call(cmd="history")["undo"][-3:]]})')
    A.ctrl('Y')
    check(until('back in B', lambda: lamp in lamps(B), 10), 'point thing: A\'s Ctrl+Y brings it back in B')
    check(same(A, B), 'point thing: same map in both')

    # ---------------------------------------------------------------- ground: sculpt in A, then in B
    P, Q = (256, 256, 0), (-1280, -1280, 0)
    h0p, h0q = height_in(B, *P[:2]), height_in(A, *Q[:2])
    check(stroke(A, 'raise', P, ([256, -500, 600], [40, 90])), 'ground: «Рельеф» is open in shared editing and a stroke in A is one step')
    A.shot('ground_raised')
    check(A.quiet(10) and same(A, B), 'ground: after A\'s stroke both hold the same map')
    hp = height_in(B, *P[:2])
    check(hp > h0p + 4, f'ground: A raised it and B\'s ground is up at the stroke ({h0p:.1f} -> {hp:.1f})')
    B.shot('ground_raised_seen')
    check(stroke(B, 'lower', Q, ([-1280, -1780, 600], [40, 90])), 'ground: a stroke in B is one step of B\'s')
    check(B.quiet(10) and same(A, B), 'ground: after B\'s stroke both hold the same map')
    hq = height_in(A, *Q[:2])
    check(hq < h0q - 4, f'ground: B lowered it and A\'s ground is down there ({h0q:.1f} -> {hq:.1f})')
    A.ctrl('Z')
    check(until('A\'s stroke undone in B', lambda: abs(height_in(B, *P[:2]) - h0p) < 0.5, 10), 'ground: A\'s Ctrl+Z puts its stroke back in B; B\'s own stroke stays')
    check(abs(height_in(B, *Q[:2]) - hq) < 0.5 and same(A, B), 'ground: B\'s stroke is still there and the maps agree')
    A.ctrl('Y')
    check(until('A\'s stroke again in B', lambda: height_in(B, *P[:2]) > h0p + 4, 10), 'ground: Ctrl+Y in A raises it in B again')

    # ---------------------------------------------------------------- a build area drawn in B
    B.call(cmd='settings', set={'simple': False})
    B.call(cmd='camera', pos=[300, -900, 1900], ang=[62, 90])
    B.settle(10)
    B.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
    btn = until('cordon:edit', lambda: B.rect('cordon:edit'), 8)
    tools = B.rect('opt:tools')
    # a mark keeps its rect when the panel has scrolled it out of sight, as in a 1280x800 window
    if not btn or (tools and btn[3] > tools[3]):
        if tools:
            B.inp({'move': [(tools[0] + tools[2]) / 2, (tools[1] + tools[3]) / 2]}, *[{'wheel': -3.0} for _ in range(4)], frames=6)
            B.settle(6)
        btn = until('cordon:edit in sight', lambda: (lambda r: r if r and (not tools or r[3] <= tools[3]) else None)(B.rect('cordon:edit')), 8)
    if check(bool(btn), 'build area: «Нарисовать область» in B'):
        B.click('cordon:edit', frames=8)
        vr = B.call(cmd='ui')['view_rect']
        cx, cy = (vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2
        B.inp({'move': [cx - 170, cy - 90]}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': [cx + 120, cy + 130], 'frames': 20}}, {'wait': 2}, {'release': 'left'}, frames=8)
        B.key('Escape', frames=6)
    cb = until('an area in B', lambda: (B.call(cmd='ui').get('cordon') or {}).get('list'), 8)
    check(bool(cb), f'build area: B drew one ({cb and cb[0]})')
    ca = until('the area in A', lambda: (A.call(cmd='ui').get('cordon') or {}).get('list'), 10)
    check(bool(cb) and ca == cb, f'build area: A has the same area in its panel ({ca and ca[0]})')
    B.shot('area_drawn')
    A.shot('area_seen')
    check(same(A, B), 'build area: same map in both')

    # ---------------------------------------------------------------- save, then undo past it
    A.inp({'move': view_mid(A)}, frames=2)
    A.ctrl('S')
    sv = saved_upto(A, A.st()['seq'])
    check(bool(sv), f'Ctrl+S in A: the server saved ({sv})')
    if sv:
        t = open(L.MAP, encoding='utf-8').read()
        check(re.search(r'\ncordons\r?\n\{', t) is not None and 'cordon' in t, 'saved file: the build area B drew is in it')
        check(f'"id" "{lamp}"' in t, 'saved file: A\'s lamp is in it')
        check(file_height(L.MAP, *P[:2]) > h0p + 4 and file_height(L.MAP, *Q[:2]) < h0q - 4, 'saved file: both strokes are in the ground')
    n = undo_n(A)
    A.ctrl('Z')
    A.ctrl('Z')
    check(until('undone after save', lambda: abs(height_in(B, *P[:2]) - h0p) < 0.5 and lamp not in lamps(B), 10), f'undo after the save: A\'s last two steps ({n} kept) are taken back in B')
    A.ctrl('Y')
    A.ctrl('Y')
    check(until('redone', lambda: lamp in lamps(B) and height_in(B, *P[:2]) > h0p + 4, 10), 'and done again')

    # ---------------------------------------------------------------- B loses the network and works on
    B.collab('drop')
    until('B off', lambda: B.st()['phase'] != 'live', 10)
    B.call(cmd='camera', pos=[-600, -900, 400], ang=[40, 90])
    B.settle(6)
    blamp = place_lamp(B)
    check(blamp is not None, f'cut off: B still puts a lamp down ({blamp})')
    B.shot('offline_banner')
    A.call(cmd='select', ids=[lamp])
    A.settle(4)
    A.ctrl('D')
    A.call(cmd='select', ids=[])
    A.settle(4)
    check(until('B back', lambda: B.st()['phase'] == 'live', 30) is not None, 'reconnect: B gets back by itself')
    check(blamp is not None and until('B lamp in A', lambda: blamp in lamps(A), 15), f'reconnect: the lamp B put down while cut off reaches A ({blamp})')
    check(same(A, B, timeout=15), 'reconnect: both hold the same map')

    # ---------------------------------------------------------------- the server dies; A works on; it comes back
    port = SERVER.port
    SERVER.kill()
    until('A off', lambda: A.st()['phase'] != 'live', 15)
    A.call(cmd='camera', pos=[900, -900, 400], ang=[40, 90])
    A.settle(6)
    alamp = place_lamp(A)
    check(alamp is not None, f'server down: A still puts a lamp down ({alamp})')
    cp = until('the copy offered', lambda: A.rect('together:banner:copy'), 20)
    check(bool(cp), 'server down: after a while the line at the top offers «Сохранить копию себе»')
    A.shot('server_down')
    SERVER = Server(port)
    check(until('both back', lambda: A.st()['phase'] == 'live' and B.st()['phase'] == 'live', 40) is not None, 'server back: both editors get back by themselves')
    check(alamp is not None and until('A lamp in B', lambda: alamp in lamps(B), 15), 'server back: the lamp A put down meanwhile reaches B')
    check(same(A, B, timeout=15), 'server back: both hold the same map')
    check(until('banner gone', lambda: not A.rect('together:banner'), 10) is not None, 'server back: the line goes')

    # ---------------------------------------------------------------- safety: the code and another build
    ch, r = proto_refusal(SERVER.port)
    txt = json.dumps(r, ensure_ascii=False) if r else ''
    check(r is not None and ('верси' in txt.lower()), f'another build is refused in plain words: {txt[:160]}')
    leaks = []
    for root, _, files in os.walk(L.W):
        for fn in files:
            # a server started by hand shows the code on its own console (server_*.err here) to whoever started it
            if fn.endswith(('.log', '.err', '.json', '.txt')) and not fn.startswith('server_'):
                try:
                    if L.CODE in open(os.path.join(root, fn), encoding='utf-8', errors='replace').read():
                        leaks.append(os.path.relpath(os.path.join(root, fn), L.W))
                except OSError:
                    pass
    check(not leaks, f'the room code is in no log or settings file: {leaks}')

    # ---------------------------------------------------------------- stop: the file is the map both have
    dig = A.digest()
    check(dig == B.digest(), 'before the stop both editors agree')
    code = SERVER.stop()
    check(code == 0, f'the server stops cleanly ({code})')
    A.collab('leave')
    A.call(cmd='app', op='open', path=L.MAP, force=True)
    until('A reopened', lambda: A.call(cmd='status').get('loaded') and os.path.samefile(A.call(cmd='status').get('map'), L.MAP), 60)
    A.settle(10)
    check(A.digest() == dig, 'save -> reopen: the server\'s file opens in A to the same map both had')
    check(blamp is not None and blamp in lamps(A), 'save -> reopen: the lamp B put down while cut off is there')
    check((A.call(cmd='ui').get('cordon') or {}).get('list') == cb, 'save -> reopen: B\'s build area is there')
    A.shot('reopened')
finally:
    for e in (A, B):
        if e:
            e.kill()
    SERVER.kill()

L.finish('sbtogether/all')
