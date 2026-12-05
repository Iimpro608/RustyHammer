"""The standing server (rh-server) in a sandbox folder of its own, and a headless client that speaks its protocol
over TLS: what the server checks need without an editor. The server is our own process, stopped by its pid."""
import atexit, hashlib, json, os, queue, shutil, socket, ssl, struct, subprocess, sys, threading, time

sys.stdout.reconfigure(encoding='utf-8', errors='replace')

SB = os.environ.get('RH_SANDBOX') or os.path.join(os.environ.get('TEMP', '.'), 'rh-server-checks').replace('\\', '/')
EXE = os.environ.get('RH_SERVER_EXE') or 'C:/Users/user/Desktop/RustyHammer/target-server/debug/rh-server.exe'
PORTS = range(42200, 42240)
PROTO = 4
FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


def until(what, fn, timeout=20, step=0.1):
    t0 = time.time()
    while time.time() - t0 < timeout:
        try:
            v = fn()
        except (OSError, KeyError, IndexError, TypeError, ValueError):
            v = None
        if v:
            return v
        time.sleep(step)
    print(f'     (waited {timeout} s for {what})', flush=True)
    return None


def free_port():
    for p in PORTS:
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError('no free port')


def lamp(i, origin, name=None):
    kv = f'\t"id" "{i}"\n\t"classname" "light"\n\t"origin" "{origin}"\n'
    if name:
        kv += f'\t"targetname" "{name}"\n'
    return 'entity\n{\n' + kv + '}\n'


def vmf(ents):
    return ('versioninfo\n{\n\t"editorversion" "400"\n\t"mapversion" "1"\n}\n'
            'world\n{\n\t"id" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n}\n' + ''.join(ents))


STARTED = []


@atexit.register
def _kill_ours():
    # a check that dies half way must not leave its servers running
    for p in STARTED:
        if p.poll() is None:
            p.kill()


class Folder:
    """One server folder: the program, server.toml, data/."""

    def __init__(self, name, map_text=None, map_name='poligon', save_every=0, autosave=60, content=None):
        self.dir = f'{SB}/{name}'
        if os.path.exists(self.dir):
            shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(self.dir + '/data/map')
        self.exe = self.dir + ('/rh-server.exe' if os.name == 'nt' else '/rh-server')
        shutil.copy2(EXE, self.exe)
        self.port = free_port()
        open(self.dir + '/server.toml', 'w', encoding='utf-8').write(
            f'name = "Проверка"\naddress = "127.0.0.1"\nport = {self.port}\ndata = "data"\n'
            f'autosave_seconds = {autosave}\nsave_every_changes = {save_every}\nbackups_keep = 5\n'
            + ''.join(f'content_{k}_mb = {v}\n' for k, v in (content or {}).items()))
        self.map = f'{self.dir}/data/map/{map_name}.vmf'
        if map_text is not None:
            open(self.map, 'w', newline='\r\n', encoding='utf-8').write(map_text)
        self.proc = None
        self.err = None
        self.runs = 0

    def start(self):
        self.runs += 1
        self.err = f'{self.dir}/run{self.runs}.err'
        self.proc = subprocess.Popen([self.exe], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                     stderr=open(self.err, 'w', encoding='utf-8'), creationflags=0x4000 if os.name == 'nt' else 0)
        STARTED.append(self.proc)
        ok = until('the server to listen', lambda: 'Сервер работает' in self.text() or self.proc.poll() is not None, 60)
        if not ok or self.proc.poll() is not None:
            raise RuntimeError('server did not start:\n' + self.text())
        return self

    def text(self):
        try:
            return open(self.err, encoding='utf-8', errors='replace').read()
        except OSError:
            return ''

    def stop(self, timeout=60):
        """`stop` on the console: saves and ends. Returns the exit code."""
        try:
            self.proc.stdin.write(b'stop\n')
            self.proc.stdin.flush()
        except OSError:
            pass
        try:
            return self.proc.wait(timeout)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            return None

    def term(self, timeout=60):
        """SIGTERM, as systemd stops a service (Linux only: on Windows this would be a hard kill)."""
        self.proc.terminate()
        try:
            return self.proc.wait(timeout)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            return None

    def kill(self):
        """As a crash or a power cut would end it: no save, no last words."""
        self.proc.kill()
        self.proc.wait(10)

    def console(self, line):
        self.proc.stdin.write((line + '\n').encode('utf-8'))
        self.proc.stdin.flush()

    def owner_code(self):
        t = until('owner-invite.txt', lambda: open(self.dir + '/data/owner-invite.txt', encoding='utf-8').read(), 10)
        if not t:
            return None
        return t.split('Код приглашения хозяина:')[1].split()[0]

    def fingerprint(self):
        return open(self.dir + '/data/tls/fingerprint.txt', encoding='utf-8').read().split()[-1]

    def saved_text(self):
        return open(self.map, encoding='utf-8').read()

    def remove(self):
        shutil.rmtree(self.dir, ignore_errors=True)


def tls_socket(port, timeout=10):
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.check_hostname = False
    ctx.verify_mode = ssl.CERT_NONE
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.set_alpn_protocols(['rusty-hammer'])
    raw = socket.create_connection(('127.0.0.1', port), timeout=timeout)
    s = ctx.wrap_socket(raw, server_hostname='rusty-hammer.server')
    return s, hashlib.sha256(s.getpeercert(binary_form=True)).hexdigest()


def read_exact(s, n):
    b = b''
    while len(b) < n:
        c = s.recv(n - len(b))
        if not c:
            raise ConnectionError('closed')
        b += c
    return b


def write_frame(s, msg, kind=0):
    body = msg if kind == 1 else json.dumps(msg, ensure_ascii=False).encode('utf-8')
    s.sendall(struct.pack('<I', len(body) + 1) + bytes([kind]) + body)


def read_frame(s):
    n = struct.unpack('<I', read_exact(s, 4))[0]
    kind = read_exact(s, 1)[0]
    body = read_exact(s, n - 1)
    if kind == 1:
        return ('map', body)
    if kind == 2:
        return ('part', body)
    return ('msg', json.loads(body))


def part_frame(h, offset, data):
    body = bytes.fromhex(h) + struct.pack('<Q', offset) + data
    return struct.pack('<I', len(body) + 1) + bytes([2]) + body


def sha(data):
    return hashlib.sha256(data).hexdigest()


PART = 256 << 10


class Client:
    """A logged-in (or refused) connection. Messages land in a queue; `wait` takes the first that fits."""

    def __init__(self, port, user, password, invite=None, session=None, proto=PROTO, resume=None):
        self.sock, self.fp = tls_socket(port)
        self.sock.settimeout(None)
        self.q = queue.Queue()
        self.seen = []
        self.session = session or hashlib.sha1(os.urandom(8)).hexdigest()[:24]
        self.map = None
        self.alive = True
        self.parts = queue.Queue()
        kind, ch = read_frame(self.sock)
        self.challenge = ch
        write_frame(self.sock, {'t': 'hello', 'proto': proto, 'build': 'check', 'name': user, 'proof': '', 'session': self.session,
                                'resume': resume, 'login': {'user': user, 'password': password, 'invite': invite}})
        threading.Thread(target=self._read, daemon=True).start()
        self.first = self.wait(lambda m: m['t'] in ('welcome', 'refuse', 'no_map'), 30)
        self.welcome = self.first if self.first and self.first['t'] == 'welcome' else None
        if self.welcome and not self.welcome.get('caught_up'):
            m = self.wait(lambda m: m['t'] == 'map', 60)
            self.map = until('map text', lambda: getattr(self, '_map', None), 60)
            self.seq = m['seq'] if m else None
        self.next_op = 1
        self.lease = self.welcome['lease'] if self.welcome else None

    def _read(self):
        try:
            while True:
                kind, m = read_frame(self.sock)
                if kind == 'map':
                    self._map = m.decode('utf-8')
                    continue
                if kind == 'part':
                    self.parts.put(m)
                    continue
                if m.get('t') == 'ping':
                    try:
                        write_frame(self.sock, {'t': 'ping'})
                    except OSError:
                        pass
                    continue
                self.q.put(m)
        except Exception as e:  # noqa: BLE001
            self.alive = False
            self.q.put({'t': '_lost', 'why': str(e)})

    def wait(self, pred, timeout=15):
        t0 = time.time()
        for m in self.seen:
            if pred(m):
                self.seen.remove(m)
                return m
        while time.time() - t0 < timeout:
            try:
                m = self.q.get(timeout=0.2)
            except queue.Empty:
                continue
            if m['t'] == '_lost':
                self.seen.append(m)
                if pred(m):
                    return m
                continue
            if pred(m):
                return m
            self.seen.append(m)
        return None

    def send(self, msg):
        write_frame(self.sock, msg)

    def facts(self, keys):
        self.send({'t': 'facts', 'keys': keys})
        m = self.wait(lambda m: m['t'] == 'facts', 15)
        return m['facts'] if m else None

    def ent(self, i):
        f = self.facts([{'k': 'ent', 'v': i}])
        return f[0]['state'] if f else None

    def op(self, items, base=0):
        op = self.next_op
        self.next_op += 1
        self.send({'t': 'op', 'op': op, 'items': items, 'base': base})
        return self.wait(lambda m: m['t'] in ('ack', 'reject') and m['op'] == op, 20)

    def move(self, i, origin):
        """Sets the origin of entity `i`; returns the answer."""
        st = self.ent(i)
        after = json.loads(json.dumps(st))
        after['v']['kv'] = [[k, origin if k == 'origin' else v] for k, v in after['v']['kv']]
        return self.op([{'key': {'k': 'ent', 'v': i}, 'before': st, 'after': after}])

    def admin(self, act, timeout=20):
        self.send({'t': 'admin', 'act': act})
        return self.wait(lambda m: m['t'] == 'admin_done', timeout)

    def journal(self, **kw):
        self.send(dict({'t': 'journal'}, **kw))
        return self.wait(lambda m: m['t'] == 'journal', 15)

    def offer(self, files, missing=()):
        """`files`: [(path, bytes)]. Returns the `wanted` answer."""
        self.send({'t': 'offer', 'files': [{'path': p, 'hash': sha(d), 'bytes': len(d)} for p, d in files], 'missing': list(missing)})
        return self.wait(lambda m: m['t'] == 'wanted', 20)

    def send_parts(self, data, start=0, stop=None):
        h = sha(data)
        end = len(data) if stop is None else stop
        for at in range(start, end, PART):
            self.sock.sendall(part_frame(h, at, data[at:min(at + PART, end)]))

    def share(self, files, missing=()):
        """Offers and sends what is wanted; returns (wanted, stored answers)."""
        w = self.offer(files, missing)
        if not w:
            return None, []
        by = {sha(d): d for _, d in files}
        done = []
        for want in w['want']:
            self.send_parts(by[want['hash']], want['from'])
            done.append(self.wait(lambda m, h=want['hash']: m['t'] == 'stored' and m['hash'] == h, 30))
        return w, done

    def download(self, h, size):
        """The whole file by fetches of 1 MB; None when the server says no."""
        out = bytearray()
        while len(out) < size:
            self.send({'t': 'fetch', 'hash': h, 'from': len(out), 'len': 1 << 20})
            want = min(1 << 20, size - len(out))
            got = 0
            while got < want:
                try:
                    body = self.parts.get(timeout=15)
                except queue.Empty:
                    return None
                off = struct.unpack('<Q', body[32:40])[0]
                if body[:32].hex() != h or off != len(out):
                    return None
                out += body[40:]
                got += len(body) - 40
        return bytes(out)

    def close(self):
        try:
            write_frame(self.sock, {'t': 'bye'})
        except OSError:
            pass
        try:
            self.sock.close()
        except OSError:
            pass


def origin_of(state):
    return dict(state['v']['kv']).get('origin') if state and state['v'] else None


def finish(name, folders):
    if FAILS:
        print(f'{len(FAILS)} FAILED:', *FAILS, sep='\n  ')
        print('sandbox kept:', ', '.join(f.dir for f in folders))
        sys.exit(1)
    for f in folders:
        f.remove()
    print('all ok')
