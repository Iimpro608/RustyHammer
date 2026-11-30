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
the video driver. A slot is a file gpu_slots/slot<N>.lock made with exclusive create before the editor starts
and holding its pid and creation time once it has. The slot is free again when that process is gone; nothing
has to release it. A build the editor starts (vbsp/vvis/vrad++) runs in the editor's slot. Libraries take one
through launch() or start(); a shell launcher uses `python ownport.py start --err E --out O -- exe args...`,
which prints the editor's pid.
"""
import ctypes
import json
import os
import re
import sys
import time

SLOTS = os.environ.get('WF_GPU_SLOTS') or 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/gpu_slots'
MAX = int(os.environ.get('WF_GPU_MAX') or 3)
# a slot file whose holder has not written itself in yet; older than this it is a leftover
FRESH_S = 15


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
        h = json.loads(txt)
    except ValueError:
        return time.time() - st.st_mtime < FRESH_S
    return _created(h['pid']) == h['created']


def _write(path, pid, tag):
    tmp = f'{path}.{os.getpid()}.tmp'
    with open(tmp, 'w', encoding='utf-8') as f:
        json.dump({'pid': pid, 'created': _created(pid), 'tag': tag, 'since': time.strftime('%H:%M:%S')}, f)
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
    def __init__(self, path, tag):
        self.path, self.tag = path, tag

    def bind(self, proc):
        _write(self.path, proc.pid, self.tag)

    def release(self):
        try:
            os.remove(self.path)
        except OSError:
            pass


def holders():
    out = []
    for i in range(1, MAX + 1):
        p = f'{SLOTS}/slot{i}.lock'
        if _holder_alive(p):
            try:
                out.append(json.load(open(p, encoding='utf-8')))
            except (OSError, ValueError):
                out.append({'slot': i, 'starting': True})
    return out


def take(tag='', timeout=3 * 3600):
    """Waits by wall clock until fewer than MAX editors run, then holds a slot for this process."""
    os.makedirs(SLOTS, exist_ok=True)
    t0 = last = time.time()
    said = False
    while True:
        for i in range(1, MAX + 1):
            p = f'{SLOTS}/slot{i}.lock'
            if os.path.exists(p) and not _holder_alive(p):
                # only one taker wins the rename of a dead holder's file
                dead = f'{p}.dead.{os.getpid()}'
                try:
                    os.rename(p, dead)
                    os.remove(dead)
                except OSError:
                    pass
            try:
                fd = os.open(p, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
            except FileExistsError:
                continue
            os.close(fd)
            _write(p, os.getpid(), tag)
            if said:
                print(f'  got GPU slot {i} after {int(time.time() - t0)} s', flush=True)
            return Slot(p, tag)
        if not said or time.time() - last > 60:
            print(f'  waiting for a GPU slot ({MAX} editors run: {holders()})', flush=True)
            said, last = True, time.time()
        if time.time() - t0 > timeout:
            raise RuntimeError(f'no GPU slot in {timeout} s')
        time.sleep(1.0)


class gpu:
    """`with ownport.gpu('vrad++ map'):` around a GPU job run outside an editor; the slot is held by this process."""

    def __init__(self, tag=''):
        self.tag = tag

    def __enter__(self):
        self.slot = take(self.tag)
        return self.slot

    def __exit__(self, *exc):
        self.slot.release()


def start(popen, tag=''):
    """popen() -> Popen of an editor, started only once a GPU slot is ours; the slot follows that process."""
    slot = take(tag)
    try:
        proc = popen()
    except BaseException:
        slot.release()
        raise
    slot.bind(proc)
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


def launch(spawn, pick, err, tries=3, timeout=180):
    """spawn(port) -> Popen writing stderr to err; pick() -> a port. Retries on another port while the chosen one is taken."""
    last = None
    for _ in range(tries):
        port = pick()
        proc = start(lambda: spawn(port), f'port {port}')
        try:
            wait(proc, port, err, timeout)
            return proc, port
        except Taken as e:
            print(f'  {e}; trying another port', flush=True)
            last = e
            time.sleep(1.0)
    raise last


def _cli(argv):
    """start --err E --out O [--tag T] -- exe args...: an editor in a GPU slot for a shell launcher; prints its pid."""
    import subprocess
    if not argv or argv[0] != 'start' or '--' not in argv:
        sys.exit('usage: ownport.py start --err FILE --out FILE [--tag T] -- exe args...')
    i = argv.index('--')
    opts, cmd = argv[1:i], argv[i + 1:]
    o = dict(zip(opts[::2], opts[1::2]))
    proc = start(lambda: subprocess.Popen(cmd, stdout=open(o['--out'], 'w'), stderr=open(o['--err'], 'w'),
                                          creationflags=0x4000 | 0x200), o.get('--tag', cmd[0]))  # below normal, own group
    print(proc.pid, flush=True)


if __name__ == '__main__':
    _cli(sys.argv[1:])