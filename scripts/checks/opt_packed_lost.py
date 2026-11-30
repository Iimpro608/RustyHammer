"""«Модели» keep the warning about models the compiler could not load when the newest build is a full one, whose
packed copy (final/*.bsp) has its lumps compressed.

A sandbox copy of the Widows Field working map with one static prop of a model that is nowhere; a draft by the
owner's buildmodes.py (no editor while the compilers run, 6 threads, below normal), then its packed copy compressed
the way a full build leaves it. The editor at 1.0 and 1.5, by input: «Что тяжёлое» → «Модели» names exactly that
model and shows the warning; the brush measures are there too, read from the uncompressed map of the same build.

usage: python opt_packed_lost.py"""
import json, os, shutil, struct, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as O
from optlib import check, wait
import optnav

O.W = O.SB + '/sbplost'
O.SHOTS = O.SB + '/sbopt/shots'
O.EXE = O.W + '/bin/wfplost.exe'
OUT = O.W + '/out'
RAW, FINAL = OUT + '/rp_wf_edit.bsp', OUT + '/final/rp_wf_edit.bsp'
VMF = O.W + '/edit/rp_widowsfield_a1.vmf'
RAD = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.rad'
GONE = 'models/rh_check/nowhere_tree.mdl'

if os.path.isdir(O.W):
    shutil.rmtree(O.W)
free = shutil.disk_usage(O.SB).free / 2 ** 30
if free < 20:
    sys.exit(f'{free:.0f} GB free: not copying the map')
os.makedirs(O.SHOTS, exist_ok=True)
O.prepare(fresh_map=True)
for f in os.listdir(OUT):
    os.remove(f'{OUT}/{f}')
text = open(VMF, encoding='utf-8', errors='replace').read()
text += ('entity\n{\n\t"id" "99999002"\n\t"classname" "prop_static"\n\t"model" "' + GONE +
         '"\n\t"solid" "6"\n\t"angles" "0 0 0"\n\t"origin" "0 0 64"\n}\n')
open(VMF, 'w', encoding='utf-8', newline='').write(text)

runner = O.W + '/run_build.py'
open(runner, 'w', encoding='utf-8').write(f'''import sys
sys.path[:0] = [{O.TOOLS!r}]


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
    if sys.argv[1] == 'compress':
        from pathlib import Path
        B.pack.compress_bsp(Path({FINAL!r}))
    else:
        B.tool_args = six(B.tool_args)
        B.build({VMF!r}, 'draft', {OUT!r}, test_name='rp_wf_edit', rad_file={RAD!r})
''')
env = O.env({'PYTHONUTF8': '1'})
t = time.time()
r = subprocess.run([sys.executable, '-u', runner, 'draft'], capture_output=True, text=True, encoding='utf-8', errors='replace', cwd=O.W, env=env, creationflags=O.BELOW_NORMAL)
open(O.SB + '/sbopt/logs/plost_build.log', 'w', encoding='utf-8').write(r.stdout + '\n---- stderr\n' + r.stderr)
if not check(r.returncode == 0 and os.path.isfile(FINAL), f'draft of the map copy: exit {r.returncode} in {time.time() - t:.0f} s {r.stderr.strip()[-300:]}'):
    O.done()
failed = [l.split(':', 1)[1].strip().lower().replace('\\', '/') for l in open(OUT + '/vbsp.log', encoding='utf-8', errors='replace') if 'Failed to load studio model' in l]
check(failed == [GONE] and GONE not in O.static_props(RAW), f'the compiler could not load {failed}, no copy of it in the map')

# the full build's packed copy: lumps LZMA'd by the same step a full build runs
time.sleep(1.5)
r = subprocess.run([sys.executable, '-u', runner, 'compress'], capture_output=True, text=True, encoding='utf-8', errors='replace', cwd=O.W, env=env, creationflags=O.BELOW_NORMAL)
check(r.returncode == 0, f'the packed copy compressed: {r.stderr.strip()[-300:]}')
head = open(FINAL, 'rb').read(8 + 16 * 64)
packed = [i for i in (1, 3, 7, 12, 13) if struct.unpack_from('<i', head, 8 + 16 * i + 12)[0] != 0]
check(packed and os.path.getmtime(RAW) < os.path.getmtime(FINAL), f'final/rp_wf_edit.bsp is the newest file and its geometry lumps are compressed: {packed}')

for scale in (1.0, 1.5):
    tag = f'plost{int(scale * 10)}'
    e = O.Ed(tag, scale)
    try:
        e.wait_loaded()
        e.key('Escape', frames=6)
        optnav.open_heavy(e)
        e.click('opt:part:models', frames=8)
        m = wait(e, lambda e: e.call(cmd='opt', op='models', top=60), lambda m: m.get('ready') and m.get('built'), 'the window read the build', 600)
        check(abs(m['built'] - os.path.getmtime(FINAL)) < 1.0, f'{scale}: the window read the packed copy (built {m["built"]:.0f}, final {os.path.getmtime(FINAL):.0f})')
        check(m['lost'] == [GONE], f'{scale}: «Модели» name the model the build lacks: {m["lost"]}')
        r = O.into_view(e, 'opt:models:lost') or e.rect('opt:models:lost')
        check(r is not None, f'{scale}: the warning is on screen')
        print('  shot', e.shot('models_lost'))
        e.click('opt:part:brushes', frames=8)
        h = wait(e, lambda e: e.call(cmd='opt', op='heavy', top=5), lambda h: h.get('faces') or h.get('error'), 'the brush measures', 120)
        check((h.get('faces') or 0) > 1000 and not h.get('error'), f'{scale}: the brush measures read the same build uncompressed: {h.get("faces")} faces, error {h.get("error")}')
        print('  shot', e.shot('brushes'))
    except Exception as ex:
        check(False, f'{scale}: stopped: {type(ex).__name__}: {ex}')
    finally:
        e.stop()
if not O.FAILS:
    shutil.rmtree(O.W, ignore_errors=True)
O.done()
