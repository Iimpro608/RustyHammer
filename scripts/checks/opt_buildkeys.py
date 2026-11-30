"""What the Widows Field build reuses, judged on what the builds really do. No editor: buildmodes.build of a sandbox
copy of buildmodes.py with scripts/py/build_resources.py applied (left as it is when the owner's file already has
the patch), on a sandbox copy of the working map, the project's content folder a sandbox folder.

  1  full; one static prop model's files laid into the project's content (a folder ahead of the shared one);
     draft: the props go in again without relighting; full: vrad runs again;
  2  draft (packs as draft); a WAV the map names and the last pack took from a shared folder is put, with other
     bytes, into the project's content; draft: packs again, the pak holds the new bytes;
  3  an .ani beside a packed model in the project's content; draft: packs again, the .ani is in the pak;
  4  nothing changed; draft: nothing runs.
Before builds 5-7 the plan the F9 window gets names the same stages the build then runs.

The map copy gets one ambient_generic naming a loose WAV of the shared folders that clients do not have: the
working map packs no sound of its own.
Compilers at 6 threads, below normal priority. OPT_PY=old runs the previous version of the patch (from git) to
show the faults.

usage: python opt_buildkeys.py"""
import io, json, os, random, shutil, subprocess, sys, time, zipfile
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as O
from optlib import check

W = O.SB + '/sbkeys'
PY, OUT, OWN = W + '/py', W + '/out', W + '/content'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
RAW, FINAL = OUT + '/rp_wf_edit.bsp', OUT + '/final/rp_wf_edit.bsp'
RAD = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.rad'
# a loose WAV of the shared folders (server/garrysmod) that is not in what clients have
WAV = 'sound/darkfantasy/death/miss.wav'
LOGS = O.SB + '/sbopt/logs'

if os.path.isdir(W):
    shutil.rmtree(W)
free = shutil.disk_usage(O.SB).free / 2 ** 30
if free < 20:
    sys.exit(f'{free:.0f} GB free: not copying the map')
for d in (PY, OUT, OWN, W + '/edit', LOGS):
    os.makedirs(d, exist_ok=True)
text = open(O.REAL_EDIT, encoding='utf-8', errors='replace').read()
text += ('entity\n{\n\t"id" "99999001"\n\t"classname" "ambient_generic"\n\t"message" "' + WAV[len('sound/'):] +
         '"\n\t"health" "10"\n\t"radius" "512"\n\t"spawnflags" "16"\n\t"origin" "0 0 64"\n}\n')
open(VMF, 'w', encoding='utf-8', newline='').write(text)

shutil.copy2(O.TOOLS + '/buildmodes.py', PY + '/buildmodes.py')
src = open(PY + '/buildmodes.py', encoding='utf-8').read()
if 'def resources(' not in src:
    if os.environ.get('OPT_PY') == 'old':
        old = subprocess.run(['git', '-C', os.path.join(HERE, '..', '..'), 'show', '242e2ed:scripts/py/build_resources.py'], capture_output=True, text=True, encoding='utf-8').stdout
        open(PY + '/build_resources_old.py', 'w', encoding='utf-8').write(old)
        patch = PY + '/build_resources_old.py'
    else:
        patch = os.path.join(HERE, '..', 'py', 'build_resources.py')
    r = subprocess.run([sys.executable, patch, PY + '/buildmodes.py'], capture_output=True, text=True)
    check(r.returncode == 0, f'patch applied to the sandbox copy of buildmodes.py: {(r.stdout + r.stderr).strip()[-200:]}')
print('  buildmodes.py:', os.environ.get('OPT_PY') or 'patched')
open(PY + '/run_build.py', 'w', encoding='utf-8').write(f'''import sys
sys.path[:0] = [{PY!r}, {O.TOOLS!r}]


def six(tool_args):
    def run(*a, **k):
        out = tool_args(*a, **k)
        if '-threads' in out:
            out[out.index('-threads') + 1] = '6'
        return out
    return run


# the packer's process pool imports this file again in each worker
if __name__ == '__main__':
    import hcommon
    hcommon.SP
    import assets, buildmodes as B
    assets.widen_build_path()
    B.tool_args = six(B.tool_args)
    B.build({VMF!r}, sys.argv[1], {OUT!r}, test_name='rp_wf_edit', rad_file={RAD!r})
''')
open(PY + '/run_plan.py', 'w', encoding='utf-8').write(f'''import json, sys
sys.path[:0] = [{PY!r}, {O.TOOLS!r}]
import hcommon
hcommon.SP
import assets, buildmodes as B
assets.widen_build_path()
print(json.dumps(B.plan_all({VMF!r}, {OUT!r}, test_name='rp_wf_edit')))
''')
ENV = O.env({'WF_PROJECT_CONTENT': OWN, 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': OUT, 'PYTHONUTF8': '1'})
ENV['WF_OWNER_EDITS'] = W + '/owner_edits.json'


def build(mode, n):
    """One build; its events: plan, the stages it ran, the end."""
    t = time.time()
    r = subprocess.run([sys.executable, '-u', PY + '/run_build.py', mode], capture_output=True, text=True, encoding='utf-8', errors='replace',
                       cwd=PY, env=ENV, creationflags=O.BELOW_NORMAL)
    open(f'{LOGS}/keys_{n}.log', 'w', encoding='utf-8').write(r.stdout + '\n---- stderr\n' + r.stderr)
    ev = [json.loads(l[3:]) for l in r.stdout.splitlines() if l.startswith('@@ ')]
    plan = next((e for e in ev if e.get('ev') == 'plan'), {})
    ran = [e['stage'] for e in ev if e.get('ev') == 'done']
    err = next((e for e in ev if e.get('ev') == 'error'), None)
    check(r.returncode == 0 and not err, f'build {n} ({mode}): exit {r.returncode} in {time.time() - t:.0f} s, ran {ran} — «{plan.get("why")}» {(err or {}).get("ru", "")}{r.stderr.strip()[-300:] if r.returncode else ""}')
    return plan, ran


def plan_of(mode):
    """The stages the F9 window is told the mode would run."""
    r = subprocess.run([sys.executable, PY + '/run_plan.py'], capture_output=True, text=True, encoding='utf-8', errors='replace', cwd=PY, env=ENV, creationflags=O.BELOW_NORMAL)
    return json.loads(r.stdout.strip().splitlines()[-1])[mode]['stages']


def state():
    return json.load(open(OUT + '/.buildstate.json', encoding='utf-8'))


def pak(bsp):
    data = open(bsp, 'rb').read()
    z = zipfile.ZipFile(io.BytesIO(O._lump(data, 40)))
    return {n.lower(): z.read(n) for n in z.namelist()}


def packed_from_disk():
    """{name: disk} of the last pack's list, the files it took from outside its own folder."""
    lines = open(OUT + '/final/pack_list.txt', encoding='utf-8').read().splitlines()
    return {n: d for n, d in zip(lines[0::2], lines[1::2]) if os.path.isfile(d) and os.path.normcase(os.path.abspath(OUT)) not in os.path.normcase(os.path.abspath(d))}


try:
    # 1
    plan, ran = build('full', 1)
    check('vrad' in ran and state().get('rad') == 'full', f'build 1 lit the map in full: ran {ran}, state rad {state().get("rad")}')
    loose = packed_from_disk()
    props = O.static_props(RAW)
    mdls = [m for m in props if m in loose and all(not os.path.exists(os.path.join(OWN, m[:-4] + x)) for x in ('.mdl', '.ani'))]
    check(len(mdls) >= 2 and WAV in loose, f'build 1 packed {len(loose)} files from the shared folders: {len(mdls)} static prop models, the WAV {WAV in loose}')
    model, ani_of = mdls[0], mdls[1]
    for ext in ('.mdl', '.vvd', '.dx90.vtx', '.phy'):
        if model[:-4] + ext in loose:
            dst = os.path.join(OWN, model[:-4] + ext)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copyfile(loose[model[:-4] + ext], dst)
    vrad_log = os.path.getmtime(OUT + '/vrad.log')
    plan, ran = build('draft', 2)
    check(plan.get('vbsp') == 'onlyents' and not plan.get('vrad'), f'build 2 (draft) put the models in again without light: vbsp {plan.get("vbsp")}, vrad {plan.get("vrad")}')
    check(state().get('rad') != 'full', f'build 2 does not keep «full» light for the changed props: state rad {state().get("rad")}')
    plan, ran = build('full', 3)
    check(plan.get('vrad') == 'full' and 'vrad' in ran and os.path.getmtime(OUT + '/vrad.log') > vrad_log,
          f'build 3 (full) relit the map: vrad {plan.get("vrad")}, ran {ran} — «{plan.get("why")}»')
    check(state().get('rad') == 'full', f'and stored full light again: {state().get("rad")}')

    # 2
    plan, ran = build('draft', 4)
    old = pak(FINAL).get(WAV)
    check(old == open(loose[WAV], 'rb').read(), f'build 4: the pak holds the shared folder\'s {WAV}')
    new = old + bytes(random.randrange(256) for _ in range(64))
    os.makedirs(os.path.dirname(os.path.join(OWN, WAV)), exist_ok=True)
    open(os.path.join(OWN, WAV), 'wb').write(new)
    told = plan_of('draft')
    plan, ran = build('draft', 5)
    check(told == ran, f'build 5: the plan named the stages the build ran: {told} / {ran}')
    check('pack' in ran, f'build 5 noticed the WAV ahead in the project\'s content: ran {ran} — «{plan.get("why")}»')
    check(pak(FINAL).get(WAV) == new, f'build 5: the pak holds the project\'s {WAV} ({len(pak(FINAL).get(WAV) or b"")} bytes, the new one {len(new)})')

    # 3
    ani = ani_of[:-4] + '.ani'
    body = b'RHANI' + bytes(random.randrange(256) for _ in range(256))
    os.makedirs(os.path.dirname(os.path.join(OWN, ani)), exist_ok=True)
    open(os.path.join(OWN, ani), 'wb').write(body)
    told = plan_of('draft')
    plan, ran = build('draft', 6)
    check(told == ran, f'build 6: the plan named the stages the build ran: {told} / {ran}')
    check('pack' in ran, f'build 6 noticed the new {ani}: ran {ran} — «{plan.get("why")}»')
    check(pak(FINAL).get(ani) == body, f'build 6: the pak holds {ani}')

    # 4
    before = os.path.getmtime(RAW), os.path.getmtime(FINAL)
    told = plan_of('draft')
    plan, ran = build('draft', 7)
    check(told == ran, f'build 7: the plan named the stages the build ran: {told} / {ran}')
    check(ran == [] and (os.path.getmtime(RAW), os.path.getmtime(FINAL)) == before, f'build 7, nothing changed: nothing ran ({ran}) — «{plan.get("why")}»')
except Exception as ex:
    check(False, f'stopped: {type(ex).__name__}: {ex}')
if not O.FAILS:
    shutil.rmtree(W, ignore_errors=True)
O.done()
