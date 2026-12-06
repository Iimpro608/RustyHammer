"""Drive only the editor this check started.

Another program (an editor of another agent or tester, a bench) can take the port between choosing it and the
editor's start; connecting then drives that program. The editor writes «порт управления 127.0.0.1:<port>» to
its stderr once it holds the port and «… не открыт: <why>» when it could not take it. The stderr file belongs
to this one process, so the line there is proof; the shared rusty-hammer.log is not (another editor with the
same LOCALAPPDATA writes there too).

    proc, port = ownport.launch(lambda port: subprocess.Popen([..., '--control', str(port), ...], stderr=open(err, 'w')),
                                free_port, err)
    sock = socket.create_connection(('127.0.0.1', port))

Connect only after launch() returns: a connection to a port nobody has proved is ours is already the mistake.

GPU slots: at most WF_GPU_MAX (3) editors run on this machine at once, whoever starts them; more of them reset
the video driver. Two nets count them:
- lock files in LOCKS, one per editor started through this module, holding its pid and creation time; a file
  is free again when that process is gone, nothing has to release it;
- a scan of running processes: anything started with `--control <port>` (the checks copy the exe under any
  name) or whose image is rusty-hammer*.exe (the owner's editor, a published build, an agent's own rig that
  started an editor without this module).
An editor seen by both nets counts once. The count and the new lock are made under one mutex, so two checks
starting at the same moment cannot both take the last slot. A build the editor starts (vbsp/vvis/vrad++) runs
in the editor's slot. Libraries take one through launch() or start(); a shell launcher uses
`python ownport.py start --err E --out O -- exe args...`, which prints the editor's pid.

A check that runs several editors side by side calls reserve(n) before the first: n slots in one go or none.
Taken one by one, two such checks each held one and waited for the other's. A check that holds a slot and has
waited BACKOFF_S for one more gives way: its editors end, its slots are freed and it runs again from the start.
"""
import ctypes
import json
import os
import re
import subprocess
import sys
import time

LOCKS = os.environ.get('WF_GPU_SLOTS') or 'C:/Users/user/Desktop/RustyHammer/qa_cmp/locks'
SLOTS = LOCKS
# branches that have not merged this file yet still write their slots here
LEGACY = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/gpu_slots'
MAX = int(os.environ.get('WF_GPU_MAX') or 3)
# a lock whose holder has not written itself in yet; older than this it is a leftover
FRESH_S = 15
# a mutex older than this was left by a killed taker
MUTEX_S = 20


def _created(pid):
    """Creation time of a live process (100 ns ticks), or None when there is no such process."""
    k = ctypes.windll.kernel32
    h = k.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        return None
    try:
        code = ctypes.c_ulong()
        if not k.GetExitCodeProcess(h, ctypes.byref(code)) or code.value != 259:  # STILL_ACTIVE
            return None
        t = [ctypes.c_ulonglong() for _ in range(4)]
        if not k.GetProcessTimes(h, *[ctypes.byref(x) for x in t]):
            return None
        return t[0].value
    finally:
        k.CloseHandle(h)


def _owner(txt):
    """(pid, creation time) written in a lock file. Older copies of this file wrote the bare pid, without the
    time: then it is None. ValueError for an empty or half-written file."""
    txt = txt.strip()
    if txt.isdigit():
        return int(txt), None
    h = json.loads(txt)
    if not isinstance(h, dict) or not isinstance(h.get('pid'), int):
        raise ValueError(f'no pid in {txt[:60]!r}')
    return h['pid'], h.get('created')


def _owner_alive(pid, created):
    # a bare pid can only be checked for a live process of that number
    now = _created(pid)
    return now is not None and (created is None or now == created)


def _holder_alive(path):
    try:
        st = os.stat(path)
        with open(path, encoding='utf-8') as f:
            txt = f.read()
    except FileNotFoundError:
        return False
    except OSError:
        return True
    try:
        pid, created = _owner(txt)
    except ValueError:
        return time.time() - st.st_mtime < FRESH_S
    if _owner_alive(pid, created):
        return True
    # a reserved slot stays taken while the check that reserved it lives, between its editors too
    r = json.loads(txt).get('reserve') if not txt.strip().isdigit() else None
    return isinstance(r, dict) and isinstance(r.get('pid'), int) and _owner_alive(r['pid'], r.get('created'))


def _me():
    return {'pid': os.getpid(), 'created': _created(os.getpid())}


def _write(path, pid, tag, reserve=None):
    tmp = f'{path}.{os.getpid()}.tmp'
    h = {'pid': pid, 'created': _created(pid), 'tag': tag, 'since': time.strftime('%H:%M:%S'), 'by': _me()}
    if reserve:
        h['reserve'] = reserve
    with open(tmp, 'w', encoding='utf-8') as f:
        json.dump(h, f)
    # a reader holding the file for a moment makes the replace fail on Windows
    for i in range(50):
        try:
            os.replace(tmp, path)
            return
        except PermissionError:
            if i == 49:
                raise
            time.sleep(0.05)


class Slot:
    def __init__(self, path, tag, reserve=None):
        self.path, self.tag, self.reserve = path, tag, reserve

    def bind(self, proc):
        _write(self.path, proc.pid, self.tag, self.reserve)

    def release(self):
        if self.reserve:
            # back to the check that reserved it, still its own
            _write(self.path, os.getpid(), self.tag, self.reserve)
            return
        try:
            os.remove(self.path)
        except OSError:
            pass


EDITOR_IMAGE = re.compile(r'^rusty-hammer(?!-launcher)[^\\/]*\.exe$', re.I)
# python3.13.exe is what the Store python runs as
LAUNCHER = re.compile(r'(?i)^(python[\d.]*w?|py|powershell|pwsh|cmd|bash|sh|conhost)\.exe$')
CONTROL_ARG = re.compile(r'(^|\s|")--control(\s|=|"|$)')


class _Unread(Exception):
    pass


def _scan_psutil():
    """Services of other accounts hide their command lines and are no editors of ours; a process of this
    account that hides it makes the scan incomplete (_Unread)."""
    import psutil
    try:
        me = psutil.Process().username()
    except Exception:
        me = None
    out = {}
    for p in psutil.process_iter(['pid', 'name']):
        name = p.info['name'] or ''
        if EDITOR_IMAGE.match(name):
            out[p.pid] = name
            continue
        if LAUNCHER.match(name):
            continue  # a launcher holding `--control` among its own arguments is not an editor
        try:
            cmd = p.cmdline()
        except psutil.NoSuchProcess:
            continue
        except Exception:
            try:
                mine = me is not None and p.username() == me
            except Exception:
                mine = False
            if mine:
                raise _Unread(f'pid {p.pid} {name}')
            continue
        if '--control' in cmd or any(a.startswith('--control=') for a in cmd):
            out[p.pid] = name
    return out


def _scan_cim():
    ps = ("Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match '--control' -or "
          "$_.Name -match '^rusty-hammer' } | ForEach-Object { \"$($_.ProcessId)`t$($_.Name)`t$($_.CommandLine)\" }")
    r = subprocess.run(['powershell', '-NoProfile', '-Command', ps], capture_output=True, text=True,
                       encoding='utf-8', errors='replace', timeout=60)
    out = {}
    for line in r.stdout.splitlines():
        parts = line.split('\t', 2)
        if len(parts) < 2 or not parts[0].strip().isdigit():
            continue
        pid, name, cmd = int(parts[0]), parts[1], parts[2] if len(parts) > 2 else ''
        if EDITOR_IMAGE.match(name):
            out[pid] = name
        elif not LAUNCHER.match(name) \
                and CONTROL_ARG.search(cmd):
            out[pid] = name
    return out


def editors():
    """pid -> image name of every editor running on this machine, however it was started."""
    try:
        return _scan_psutil()
    except (ImportError, _Unread):
        return _scan_cim()


def _locks(d):
    """Live lock files in d as (path, holder); dead ones are removed on the way."""
    out = []
    try:
        names = os.listdir(d)
    except OSError:
        return out
    for n in names:
        if not n.endswith('.lock') or n == 'take.lock':
            continue
        p = os.path.join(d, n)
        if not _holder_alive(p):
            if d == LOCKS:
                try:
                    os.remove(p)
                except OSError:
                    pass
            continue
        try:
            with open(p, encoding='utf-8') as f:
                txt = f.read()
            pid, _ = _owner(txt)
            h = json.loads(txt) if not txt.strip().isdigit() else {}
            out.append((p, dict(h, pid=pid)))
        except (OSError, ValueError):
            out.append((p, {'pid': None, 'starting': True}))
    return out


def holders():
    """Everything that holds a GPU slot now: running editors, plus locks whose process is not an editor yet
    (a check between taking its slot and starting the editor, or a GPU job run under gpu())."""
    eds = editors()
    out = [{'pid': pid, 'editor': name} for pid, name in sorted(eds.items())]
    for d in (LOCKS, LEGACY):
        for p, h in _locks(d):
            if h.get('pid') in eds:
                for o in out:
                    if o['pid'] == h['pid']:
                        o['tag'] = h.get('tag', '')
                continue
            out.append({'pid': h.get('pid'), 'tag': h.get('tag', ''), 'lock': os.path.basename(p),
                        'starting': True})
    return out


class _Mutex:
    """take.lock holds its owner's pid and creation time: it is taken over only when that process is gone, however
    long a live owner keeps it (a slow scan, a paused check), and an owner removes it only while it is still its own."""

    def __init__(self):
        self.path = os.path.join(LOCKS, 'take.lock')
        self.me = json.dumps({'pid': os.getpid(), 'created': _created(os.getpid())})

    def _dead_owner(self):
        """The text of take.lock when its owner is gone, else None."""
        try:
            st = os.stat(self.path)
            with open(self.path, encoding='utf-8') as f:
                txt = f.read()
        except OSError:
            return None
        try:
            pid, created = _owner(txt)
        except ValueError:
            # created but not written yet; a file left half-written by a killed owner goes after a while
            return txt if time.time() - st.st_mtime > MUTEX_S else None
        # this process never holds it twice: a file of its own here is one its exit failed to remove
        if pid == os.getpid() and txt == self.me:
            return txt
        return None if _owner_alive(pid, created) else txt

    def __enter__(self):
        t0 = last = time.time()
        while True:
            try:
                fd = os.open(self.path, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
                os.write(fd, self.me.encode())
                os.close(fd)
                return self
            # Windows refuses the open while another taker is removing the file: the same as taken
            except (FileExistsError, PermissionError):
                old = self._dead_owner()
                if old is not None:
                    dead = f'{self.path}.dead.{os.getpid()}'
                    try:
                        os.rename(self.path, dead)
                        with open(dead, encoding='utf-8') as f:
                            got = f.read()
                        # another taker cleared the dead file first and took the mutex in between: give it back
                        if got != old:
                            os.rename(dead, self.path)
                        else:
                            os.remove(dead)
                    except OSError:
                        pass
                    continue
            if time.time() - last > 60:
                print(f'  {self.path} is held by a live process for {int(time.time() - t0)} s', flush=True)
                last = time.time()
            time.sleep(0.1)

    def __exit__(self, *exc):
        # on Windows a remove fails while another taker has the file open to read it: try again, never leave it
        t0 = time.time()
        while True:
            try:
                with open(self.path, encoding='utf-8') as f:
                    mine = f.read() == self.me
                if mine:
                    os.remove(self.path)
                return
            except FileNotFoundError:
                return
            except OSError:
                if time.time() - t0 > 10:
                    print(f'  could not remove {self.path}; the next take here clears it', flush=True)
                    return
                time.sleep(0.05)


_seq = 0
# slots this process reserved at once for all the editors it runs side by side (reserve())
_pool = []
# a check holding a slot of its own waits no longer than this for one more: two such checks would wait forever
BACKOFF_S = int(os.environ.get('WF_GPU_BACKOFF_S') or 300)
RESTARTS = 3


# A check waiting for several slots at once leaves want-<pid>.json: single takes queue behind it, or a stream of
# one-editor checks would keep it waiting forever. A want of a dead process or older than this does not count,
# so a hung check cannot hold everyone up.
WANT_S = int(os.environ.get('WF_GPU_WANT_S') or 2700)


def _wants():
    """Live wants, oldest first: (path, {pid, created, n, tag, at}). Dead or expired ones are removed."""
    out = []
    try:
        names = os.listdir(LOCKS)
    except OSError:
        return out
    for name in names:
        if not (name.startswith('want-') and name.endswith('.json')):
            continue
        p = os.path.join(LOCKS, name)
        try:
            with open(p, encoding='utf-8') as f:
                w = json.load(f)
            live = _owner_alive(w['pid'], w.get('created')) and time.time() - w['at'] < WANT_S
        except FileNotFoundError:
            continue
        except (OSError, ValueError, KeyError, TypeError):
            # half-written by a taker this moment, or junk left by a killed one
            try:
                live = time.time() - os.stat(p).st_mtime < FRESH_S
            except OSError:
                continue
            w = None
        if not live:
            try:
                os.remove(p)
            except OSError:
                pass
        elif w:
            out.append((p, w))
    return sorted(out, key=lambda x: x[1]['at'])


def _want_path():
    return os.path.join(LOCKS, f'want-{os.getpid()}.json')


def _first_want():
    """The oldest live want of another process, or None."""
    for _, w in _wants():
        if w['pid'] != os.getpid():
            return w
    return None


def reserve(n, tag='', timeout=3 * 3600):
    """Takes n slots in one go under the mutex, or none: a check that runs n editors side by side calls it before
    its first editor. Its editors then start in these slots without waiting; the slots stay this process's
    between them and are free again when it ends. While it waits, single takes queue behind it (_wants)."""
    global _seq
    if n > MAX:
        raise RuntimeError(f'{n} editors at once, but WF_GPU_MAX is {MAX}')
    os.makedirs(LOCKS, exist_ok=True)
    me = _me()
    t0 = last = time.time()
    said = False
    want = _want_path()
    try:
        while True:
            with _Mutex():
                now = holders()
                ahead = _first_want()
                # an older want goes first, unless both fit
                if len(now) + n + (ahead['n'] if ahead and ahead['at'] < t0 else 0) <= MAX:
                    for _ in range(n):
                        _seq += 1
                        p = os.path.join(LOCKS, f'ed-{os.getpid()}-{_seq}.lock')
                        _write(p, os.getpid(), tag, me)
                        _pool.append(p)
                    print(f'  reserved {n} GPU slots' + (f' after {int(time.time() - t0)} s' if said else ''), flush=True)
                    return list(_pool)
                if not os.path.exists(want):
                    with open(want + '.tmp', 'w', encoding='utf-8') as f:
                        json.dump(dict(me, n=n, tag=tag, at=t0), f)
                    os.replace(want + '.tmp', want)
            if not said or time.time() - last > 60:
                print(f'  waiting for {n} GPU slots at once: {len(now)} of {MAX} taken (WF_GPU_MAX), single takes '
                      f'wait behind this one; editors on this machine: {now}', flush=True)
                said, last = True, time.time()
            if time.time() - t0 > timeout:
                raise RuntimeError(f'no {n} GPU slots in {timeout} s')
            time.sleep(2.0)
    finally:
        try:
            os.remove(want)
        except OSError:
            pass


def _reserved_free():
    """A reserved slot whose editor is gone or never was, or None."""
    for p in _pool:
        try:
            with open(p, encoding='utf-8') as f:
                pid, created = _owner(f.read())
        except (OSError, ValueError):
            continue
        if pid == os.getpid() or not _owner_alive(pid, created):
            return p
    return None


def _own_slots():
    """Slots taken by this process for editors still running (outside a reservation)."""
    out = []
    for p, h in _locks(LOCKS):
        by = h.get('by') or {}
        if by.get('pid') == os.getpid() and p not in _pool and h.get('pid') != os.getpid():
            out.append((p, h.get('pid')))
    return out


def _give_way(own, waited):
    """Ends this check's editors and everything else it started, frees its slots and runs the check over."""
    n = int(os.environ.get('WF_GPU_RESTART') or 0)
    if n >= RESTARTS:
        raise RuntimeError(f'gave way {n} times waiting for a GPU slot; not starting over again')
    print(f'GIVING WAY: this check holds {len(own)} GPU slot(s) (editors {[p for _, p in own]}) and waited '
          f'{waited} s for one more while others wait for its: ending its editors and starting the check over '
          f'({n + 1} of {RESTARTS})', flush=True)
    kids = subprocess.run(['powershell', '-NoProfile', '-Command',
                           f'Get-CimInstance Win32_Process -Filter "ParentProcessId={os.getpid()}" | % ProcessId'],
                          capture_output=True, text=True, timeout=60).stdout.split()
    for pid in {*(k for k in kids if k.isdigit()), *(str(p) for _, p in own if p)}:
        subprocess.run(['taskkill', '/T', '/F', '/PID', pid], capture_output=True)
    # this process lives on while the new run goes: its reserved slots would stay taken
    for p in [x for x, _ in own] + _pool:
        try:
            os.remove(p)
        except OSError:
            pass
    _pool.clear()
    # not in step with whoever gave way at the same moment
    import random
    time.sleep(random.uniform(10, 60))
    sys.stdout.flush()
    sys.exit(subprocess.call([sys.executable, *sys.argv], env=dict(os.environ, WF_GPU_RESTART=str(n + 1))))


def take(tag='', timeout=3 * 3600):
    """Waits by wall clock until fewer than MAX editors run machine-wide, then holds a slot for this process.
    Inside a reservation a free reserved slot is taken at once."""
    global _seq
    os.makedirs(LOCKS, exist_ok=True)
    if _pool:
        with _Mutex():
            p = _reserved_free()
            if p:
                return Slot(p, tag, _me())
        print(f'  more editors at once than the {len(_pool)} reserved: waiting for one more slot', flush=True)
    t0 = last = time.time()
    said = False
    while True:
        with _Mutex():
            now = holders()
            ahead = _first_want()
            if len(now) + 1 + (ahead['n'] if ahead else 0) <= MAX:
                _seq += 1
                p = os.path.join(LOCKS, f'ed-{os.getpid()}-{_seq}.lock')
                _write(p, os.getpid(), tag)
                if said:
                    print(f'  got a GPU slot after {int(time.time() - t0)} s', flush=True)
                return Slot(p, tag)
        if not said or time.time() - last > 60:
            queued = f'; behind a check waiting for {ahead["n"]} at once ({ahead.get("tag", "")})' if ahead else ''
            print(f'  waiting for a GPU slot: {len(now)} of {MAX} taken (WF_GPU_MAX){queued}, '
                  f'editors on this machine: {now}', flush=True)
            said, last = True, time.time()
        waited = int(time.time() - t0)
        if waited > BACKOFF_S:
            own = _own_slots()
            if own or _pool:
                _give_way(own, waited)
        if time.time() - t0 > timeout:
            raise RuntimeError(f'no GPU slot in {timeout} s')
        time.sleep(2.0)


class gpu:
    """`with ownport.gpu('vrad++ map'):` around a GPU job run outside an editor; the slot is held by this process."""

    def __init__(self, tag=''):
        self.tag = tag

    def __enter__(self):
        self.slot = take(self.tag)
        return self.slot

    def __exit__(self, *exc):
        self.slot.release()


# Copies an editor leaves when it is killed (*.crash.vmf/.delta, *.autosave.vmf) make the next editor on the same
# sandbox open with «Несохранённая работа» over everything, and the check's clicks land on that window. Copies
# older than this check's start came from an earlier check and are removed before an editor starts; copies made
# by this check's own editors stay, so a check that kills an editor and expects the offer still gets it.
CHECK_T0 = time.time()
STALE = ('.crash.vmf', '.crash.delta', '.autosave.vmf')


def autosave_dir(env):
    """Where an editor started with env keeps its copies (WF_AUTOSAVE_DIR, else data dir/autosave)."""
    if env.get('WF_AUTOSAVE_DIR'):
        return env['WF_AUTOSAVE_DIR']
    if env.get('WF_DATA_DIR'):
        return os.path.join(env['WF_DATA_DIR'], 'autosave')
    if env.get('LOCALAPPDATA'):
        return os.path.join(env['LOCALAPPDATA'], 'RustyHammer', 'autosave')
    return None


def _owners(d):
    real = os.path.join(os.environ.get('USERPROFILE') or os.path.expanduser('~'), 'AppData', 'Local')
    d = os.path.normcase(os.path.abspath(d))
    return any(d.startswith(os.path.normcase(os.path.join(real, n))) for n in ('RustyHammer', 'wfedit'))


def clear_stale(env, since=None):
    """Removes copies older than since (default: this check's start) from the sandbox's autosave folder."""
    if env.get('WF_KEEP_AUTOSAVE') == '1':
        return []
    d = autosave_dir(env)
    if not d or not os.path.isdir(d) or _owners(d):
        return []
    since = CHECK_T0 if since is None else since
    gone = []
    for n in os.listdir(d):
        p = os.path.join(d, n)
        try:
            if n.endswith(STALE) and os.path.getmtime(p) < since:
                os.remove(p)
                gone.append(n)
        except OSError:
            pass
    if gone:
        print(f'  removed {len(gone)} copies left by an earlier check in {d}: {", ".join(gone)}', flush=True)
    return gone


# the editor takes input only from its port: its window is an ordinary one on a desktop someone works at.
# Only the child's own environment gets it, never this process's or the shell's.
PORT_ONLY = {'WF_CHECK_INPUT_ONLY': '1'}


def _real_maps():
    home = os.environ.get('USERPROFILE') or os.path.expanduser('~')
    return os.path.normcase(os.path.abspath(os.path.join(home, 'Documents', 'RustyHammer')))


def maps_dir(env):
    """Where an editor started with env puts new maps («Новая карта», lessons). Without WF_MAPS_DIR it would be the
    owner's Documents/RustyHammer/maps, so a sandbox folder is chosen beside the sandbox's other data; with no
    sandbox at all the check may not start an editor."""
    d = env.get('WF_MAPS_DIR')
    if not d:
        base = env.get('WF_EDIT_DIR') or env.get('WF_DATA_DIR') or env.get('WF_AUTOSAVE_DIR')
        lad = env.get('LOCALAPPDATA')
        if not base and lad and not _owners(os.path.join(lad, 'RustyHammer')):
            base = lad
        if not base:
            raise NotOurs('the editor would put new maps into Documents/RustyHammer: set WF_MAPS_DIR to the sandbox')
        d = os.path.join(os.path.dirname(os.path.abspath(base)), 'maps')
    if os.path.normcase(os.path.abspath(d)).startswith(_real_maps()):
        raise NotOurs(f'WF_MAPS_DIR {d} is the owner\'s folder: a check keeps its maps in its sandbox')
    return d


def _env_of(popen, clear=True, watch=True):
    """Runs popen() with the port-only input flag added to its env; unless not clear, stale copies are cleared
    just before the real start. With watch, the editor ends itself once this process is gone."""
    import subprocess
    real = subprocess.Popen

    def spy(*a, **kw):
        env = dict(kw.get('env') or os.environ)
        env.update({k: v for k, v in PORT_ONLY.items() if k not in env})
        env['WF_MAPS_DIR'] = maps_dir(env)
        if watch:
            env.setdefault('WF_CHECK_PARENT', str(os.getpid()))
        kw['env'] = env
        if clear:
            clear_stale(env)
        return real(*a, **kw)

    subprocess.Popen = spy
    try:
        return popen()
    finally:
        subprocess.Popen = real


def start(popen, tag='', keep_autosave=False, watch=True):
    """popen() -> Popen of an editor, started only once a GPU slot is ours; the slot follows that process.
    Unless keep_autosave, copies left in the sandbox's autosave folder by an earlier check go first. With watch,
    the editor ends itself when this process does."""
    slot = take(tag)
    try:
        proc = _env_of(popen, clear=not keep_autosave, watch=watch)
    except BaseException:
        slot.release()
        raise
    try:
        slot.bind(proc)
    except BaseException:
        proc.kill()
        proc.wait(90)
        slot.release()
        raise
    return proc


class NotOurs(RuntimeError):
    pass


class Taken(NotOurs):
    pass


def _read(path):
    try:
        with open(path, encoding='utf-8', errors='replace') as f:
            return f.read()
    except OSError:
        return ''


LINE = re.compile(r'порт управления 127\.0\.0\.1:(\d+)(.*)$')


def held(port, err):
    """True once the editor writing err holds port; False while it has not said; Taken when it could not open it."""
    for line in _read(err).splitlines():
        m = LINE.search(line.rstrip())
        if not m or int(m.group(1)) != port:
            continue
        if not m.group(2).strip():
            return True
        raise Taken(f'port {port} did not open for the editor writing {err}: {line.strip()}')
    return False


def _verdict(proc, port, err):
    try:
        return held(port, err)
    except Taken:
        proc.kill()
        proc.wait(30)
        raise


def wait(proc, port, err, timeout=180):
    t0 = time.time()
    while True:
        if _verdict(proc, port, err):
            return
        if proc.poll() is not None:
            if _verdict(proc, port, err):
                return
            raise NotOurs(f'editor pid {proc.pid} exited {proc.returncode} before it held port {port}')
        if time.time() - t0 > timeout:
            proc.kill()
            proc.wait(30)
            raise NotOurs(f'editor pid {proc.pid} never said it holds port {port} ({timeout} s)')
        time.sleep(0.2)


def launch(spawn, pick, err, tries=3, timeout=180, keep_autosave=False):
    """spawn(port) -> Popen writing stderr to err; pick() -> a port. Retries on another port while the chosen one is taken."""
    last = None
    for _ in range(tries):
        port = pick()
        proc = start(lambda: spawn(port), f'port {port}', keep_autosave)
        try:
            wait(proc, port, err, timeout)
            return proc, port
        except Taken as e:
            print(f'  {e}; trying another port', flush=True)
            last = e
            time.sleep(1.0)
    raise last


def _cli(argv):
    """start --err E --out O [--tag T] [--keep-autosave] -- exe args...: an editor in a GPU slot for a shell
    launcher; prints its pid."""
    import subprocess
    if not argv or argv[0] != 'start' or '--' not in argv:
        sys.exit('usage: ownport.py start --err FILE --out FILE [--tag T] [--keep-autosave] -- exe args...')
    i = argv.index('--')
    opts, cmd = argv[1:i], argv[i + 1:]
    keep = '--keep-autosave' in opts
    opts = [x for x in opts if x != '--keep-autosave']
    o = dict(zip(opts[::2], opts[1::2]))
    proc = start(lambda: subprocess.Popen(cmd, stdout=open(o['--out'], 'w'), stderr=open(o['--err'], 'w'),
                                          creationflags=0x4000 | 0x200), o.get('--tag', cmd[0]), keep, watch=False)  # below normal, own group; this process ends at once
    print(proc.pid, flush=True)


if __name__ == '__main__':
    _cli(sys.argv[1:])