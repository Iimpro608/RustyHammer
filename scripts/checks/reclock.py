"""Review #11, the recorder: while one process records owner edits, a second `edits.py save` waits for it and
then records on top, instead of both reading one snapshot. Sandbox paths only."""
import os, subprocess, sys, time

# copied alone into the run folder by run_checks.py, so it cannot import sb8lib
SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = os.environ.get('SB8_DIR') or SB + '/sb8'
FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)


def env():
    e = dict(os.environ)
    e.update({'WF_EDIT_BASE': W + '/base', 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out',
              'WF_OWNER_EDITS': W + '/owner_edits.json', 'LOCALAPPDATA': W + '/lad', 'PYTHONIOENCODING': 'utf-8'})
    return e


TOOLS = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
PY = sys.executable
env = env()
for k in ('WF_EDIT_DIR', 'WF_OWNER_EDITS'):
    assert env[k].replace('\\', '/').startswith(W.replace('\\', '/')), (k, env[k])

holder = subprocess.Popen([PY, '-c', 'import sys, time; sys.path.insert(0, sys.argv[1]); import edits\nwith edits.RecordLock():\n    print("held", flush=True); time.sleep(4)', TOOLS],
                          env=env, stdout=subprocess.PIPE, text=True)
check(holder.stdout.readline().strip() == 'held', 'a first recorder holds the lock')
t0 = time.time()
r = subprocess.run([PY, os.path.join(TOOLS, 'edits.py'), 'save'], env=env, capture_output=True, text=True, encoding='utf-8', errors='replace')
waited = time.time() - t0
holder.wait()
print('waited', round(waited, 1), 'exit', r.returncode, (r.stdout + r.stderr).strip().splitlines()[-1:])
check(waited > 2.5, f'a second save waits for it: {waited:.1f} s')
check(r.returncode == 0, f'then runs normally: exit {r.returncode}')
t0 = time.time()
r = subprocess.run([PY, os.path.join(TOOLS, 'edits.py'), 'save'], env=env, capture_output=True, text=True, encoding='utf-8', errors='replace')
check(r.returncode == 0 and time.time() - t0 < 30, 'a save with nobody else recording does not wait')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
