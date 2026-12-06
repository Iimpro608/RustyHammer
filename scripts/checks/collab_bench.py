"""How long the shared-editing server stops everyone on a Widows Field-sized map: a save, a snapshot for a joining
editor, the room-code check and one change, measured with a small client written here (no editor, no GPU).
The map is a sandbox copy; nothing of the owner's is touched.

    python -I scripts/checks/collab_bench.py [map.vmf]
"""
import hashlib, json, os, re, shutil, socket, struct, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Server, check  # noqa: E402

SRC = sys.argv[1] if len(sys.argv) > 1 else L.SB + '/sbter/pristine/rp_widowsfield_a1.vmf'
L.init('sbcollab_bench', 'wf', editors=0)
shutil.copy2(SRC, L.MAP)
print(f'map {os.path.getsize(L.MAP) / 1e6:.1f} MB', flush=True)


def norm(code):
    return ''.join({'O': '0', 'I': '1', 'L': '1'}.get(c.upper(), c.upper()) for c in code if c.isalnum())


def proof(nonce, code):
    code = norm(code).encode()
    d = hashlib.sha256(b'rusty-hammer room\0' + nonce.encode() + b'\0' + code).digest()
    for _ in range(100_000):
        d = hashlib.sha256(d + code).digest()
    return d.hex()


class Client:
    def __init__(self, port):
        self.s = socket.create_connection(('127.0.0.1', port), timeout=120)

    def send(self, m):
        b = json.dumps(m, ensure_ascii=False).encode()
        self.s.sendall(struct.pack('<I', len(b) + 1) + b'\0' + b)

    def read(self):
        n = struct.unpack('<I', self._exact(4))[0]
        kind = self._exact(1)[0]
        body = self._exact(n - 1)
        return (json.loads(body) if kind == 0 else body)

    def _exact(self, n):
        out = bytearray()
        while len(out) < n:
            c = self.s.recv(min(1 << 20, n - len(out)))
            if not c:
                raise RuntimeError('closed')
            out += c
        return bytes(out)

    def until(self, t):
        while True:
            m = self.read()
            if isinstance(m, dict) and m.get('t') == t:
                return m
            if isinstance(m, dict) and m.get('t') == 'refuse':
                raise RuntimeError(f'refused: {m}')


SERVER = Server()
try:
    c = Client(SERVER.port)
    ch = c.until('challenge')
    t0 = time.time()
    c.send({'t': 'hello', 'proto': ch['proto'], 'build': ch['build'], 'name': 'bench', 'proof': proof(ch['nonce'], L.CODE), 'session': 'benchsession01'})
    w = c.until('welcome')
    t_in = time.time() - t0
    m = c.until('map')
    body = c.read()
    t_map = time.time() - t0
    check(len(body) == m['bytes'], f'the whole map came: {len(body) / 1e6:.1f} MB, in {t_map:.2f} s from hello ({t_in:.2f} s to be let in)')
    text = body.decode('utf-8')
    ids = [int(x) for x in re.findall(r'entity\r?\n\{\r?\n\t"id" "(\d+)"\r?\n\t"classname" "(?:light|prop_static|info_player_start)"', text)]
    check(bool(ids), f'a point thing to move: {ids[:1]}')
    eid = ids[0]
    c.send({'t': 'facts', 'keys': [{'k': 'ent', 'v': eid}]})
    f = c.until('facts')['facts'][0]
    before = f['state']
    after = json.loads(json.dumps(before))
    kv = after['v']['kv']
    for p in kv:
        if p[0] == 'origin':
            x, y, z = (float(v) for v in p[1].split())
            p[1] = f'{x + 8:g} {y:g} {z:g}'
    t0 = time.time()
    c.send({'t': 'op', 'op': 1, 'items': [{'key': {'k': 'ent', 'v': eid}, 'before': before, 'after': after}], 'base': w['seq']})
    a = c.until('ack')
    check(True, f'one change judged, applied and journalled in {(time.time() - t0) * 1000:.0f} ms (seq {a["seq"]})')
    t0 = time.time()
    c.send({'t': 'save'})
    s = c.until('saved')
    t_save = time.time() - t0
    check(s['ok'], f'save asked by an editor: answered in {t_save * 1000:.0f} ms ({s["text"] or "ok"})')
    took = re.findall(r'сохранено \(по просьбе bench\) за (\d+) мс', SERVER.text())
    check(bool(took), f'the server\'s own measure of the save (everyone waits this long): {took} ms')
    # a second editor joining while the first works: how long the first waits behind the snapshot
    c2 = Client(SERVER.port)
    ch2 = c2.until('challenge')
    c2.send({'t': 'hello', 'proto': ch2['proto'], 'build': ch2['build'], 'name': 'bench2', 'proof': proof(ch2['nonce'], L.CODE), 'session': 'benchsession02'})
    time.sleep(0.05)
    t0 = time.time()
    c.send({'t': 'facts', 'keys': [{'k': 'ent', 'v': eid}]})
    c.until('facts')
    t_wait = time.time() - t0
    c2.until('map')
    c2.read()
    check(True, f'a change-sized request from the first editor while a second joins: answered in {t_wait * 1000:.0f} ms')
finally:
    SERVER.kill()
L.finish('collab_bench')
