"""Drive only the editor this check started.

Another program (an editor of another runner or tester, a bench) can take the port between choosing it and the
editor's start; connecting then drives that program. The editor writes «порт управления 127.0.0.1:<port>» to
its stderr once it holds the port and «… не открыт: <why>» when it could not take it. The stderr file belongs
to this one process, so the line there is proof; the shared rusty-hammer.log is not (another editor with the
same LOCALAPPDATA writes there too).

    proc, port = ownport.launch(lambda port: subprocess.Popen([..., '--control', str(port), ...], stderr=open(err, 'w')),
                                free_port, err)
    sock = socket.create_connection(('127.0.0.1', port))

Connect only after launch() returns: a connection to a port nobody has proved is ours is already the mistake.
"""
import re
import time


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
        proc = spawn(port)
        try:
            wait(proc, port, err, timeout)
            return proc, port
        except Taken as e:
            print(f'  {e}; trying another port', flush=True)
            last = e
            time.sleep(1.0)
    raise last
