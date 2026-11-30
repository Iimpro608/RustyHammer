"""Runs the check scripts against the sandbox editor (sb8), a fresh working copy for each. usage: run_checks.py [name ...]"""
import json, os, re, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import sb8lib
from sb8lib import W, SB

# the scripts of the checkout this runner lives in, so each worktree runs its own versions
CHECKS = os.path.dirname(os.path.abspath(__file__)).replace('\\', '/')
UXOVL = 'C:/Users/user/Desktop/RustyHammer/qa_1129/scripts/uxovl.py'
PY = sys.executable
GEN = W + '/base/rp_widowsfield_a1.gen.vmf'
# python-only fixtures, then scripts that need a running editor
PURE = ['review1', 'brush_rt', 'carry', 'ent18', 'reclock']
LIVE = ['uxovl', 'hd', 'simple', 'fc', 'qa4', 'qa3', 'cx34', 'cx7', 'cx8', 'cx2']
OWN = ['mm_check', 'q67', 'b2', 'l3', 's4', 'q8', 'q9', 'q10', 'q18', 'q17', 'q20', 'q23', 'q29', 'q16', 'q14', 'q12', 'cx10', 'cx11', 'cx11b', 'cx22', 'cx24', 'cx27', 'cx19', 'cx17', 'cx9', 'cx25', 'cx21', 'cx23', 'cx21t', 's6c1', 's6c2', 's6c3', 's6c4', 's6c5', 's6c6', 's6c7', 's6c8', 's6c9', 's6c10', 's6c11', 's6c12', 's6c13', 's6c14', 's6c15', 's6c16']


def fresh():
    for p in ['owner_edits.json', 'owner_edits_history', 'edit', 'autosave', 'out', 'variants']:
        q = f'{W}/{p}'
        if os.path.isdir(q):
            shutil.rmtree(q)
        elif os.path.exists(q):
            os.remove(q)
    os.makedirs(W + '/edit')
    shutil.copy2(GEN, W + '/edit/rp_widowsfield_a1.vmf')
    shutil.copy2(GEN, W + '/edit/.snapshot.vmf')
    open(W + '/edit/.snapshot.json', 'w').write('{\n "_solids": {},\n "_stale": []\n}')
    shutil.copy2(CHECKS + '/fixtures/settings.json', W + '/settings.json')
    if os.path.exists(W + '/prefs.json'):
        os.remove(W + '/prefs.json')
    # a check that switched layers off must not leave them off for the next one
    proj = W + '/widows_field.rhproj'
    if os.path.exists(proj):
        j = json.load(open(proj, encoding='utf-8'))

        def clear(x):
            if isinstance(x, dict):
                for k, v in x.items():
                    if k == 'layers_off':
                        x[k] = []
                    else:
                        clear(v)
            elif isinstance(x, list):
                for v in x:
                    clear(v)
        clear(j)
        json.dump(j, open(proj, 'w', encoding='utf-8'), ensure_ascii=False, indent=2)


def prepared(name):
    src = UXOVL if name == 'uxovl' else f'{CHECKS}/{name}.py'
    s = open(src, encoding='utf-8').read()
    # the older scripts name the first sandbox and its port outright: point them at this one
    s = s.replace("SB + '/sb7/", f"'{W}' + '/").replace("SB + '/sb3/shots'", f"'{W}/shots'").replace('27735', str(sb8lib.PORT))
    s = s.replace('/sb7/', '/sb8/').replace("'/sb7'", "'/sb8'").replace('/sb3/shots', '/sb8/shots')
    s = s.replace('27760', str(sb8lib.PORT))
    out = f'{W}/run/{name}.py'
    os.makedirs(W + '/run', exist_ok=True)
    open(out, 'w', encoding='utf-8').write(s)
    return out


def run_py(path, *args, timeout=900, ed=None):
    env = sb8lib.env()
    if ed:
        # uxlib drives only the editor whose stderr says it holds the port
        env['WF_EDITOR_ERR'] = f'{W}/{ed.tag}.err'
    try:
        r = subprocess.run([PY, path, *args], capture_output=True, text=True, encoding='utf-8', errors='replace', env=env, timeout=timeout)
        return r.returncode, r.stdout + r.stderr
    except subprocess.TimeoutExpired as e:
        return -1, (e.stdout or '') + '\nTIMEOUT'


def summary(out):
    lines = [l for l in out.splitlines() if re.search(r'FAIL|ALL OK|Traceback|Error|TIMEOUT', l)]
    return lines[:12]


def main(names):
    results = {}
    for name in names:
        t0 = time.time()
        if name in PURE:
            code, out = run_py(prepared(name))
        elif name in OWN:
            fresh()
            code, out = run_py(f'{CHECKS}/{name}.py')
        elif name == 'cx2':
            fresh()
            ed = sb8lib.Ed('chk_cx2a')
            ed.sock.close()
            p = prepared(name)
            run_py(p, 'crash', timeout=300, ed=ed)
            try:
                ed.proc.wait(60)
            except subprocess.TimeoutExpired:
                ed.stop()
            ed = sb8lib.Ed('chk_cx2b')
            ed.sock.close()
            code, out = run_py(p, 'check', ed=ed)
            ed.stop()
        else:
            fresh()
            ed = sb8lib.Ed('chk_' + name)
            ed.wait_loaded()
            ed.sock.close()
            code, out = run_py(prepared(name), ed=ed)
            ed.stop()
        open(f'{W}/run/{name}.out', 'w', encoding='utf-8').write(out)
        s = summary(out)
        bad = code != 0 or any(('FAIL' in l and 'FAILS: []' not in l) or 'Traceback' in l or 'TIMEOUT' in l for l in s)
        results[name] = (not bad, round(time.time() - t0), s)
        print(f"=== {name}: {'PASS' if not bad else 'FAIL'} ({results[name][1]} s, exit {code})", flush=True)
        for l in s:
            print('   ', l, flush=True)
    print('\nSUMMARY:', ' '.join(f"{n}={'ok' if r[0] else 'FAIL'}" for n, r in results.items()))


if __name__ == '__main__':
    main(sys.argv[1:] or PURE + LIVE + OWN)
