"""The build window talks plainly and its time estimate belongs to this map. By real input:

  new map, first draft (F9 → «Черновик» → «Собрать»): every running-stage line the window shows is plain Russian with
  a percentage («считаю… 90 % · 3 с»), no compiler step names; nothing has been measured on this map yet, so the
  window promises no time: no estimate per stage, no «из ≈ …» in the header;
  second draft: the estimate is exactly this map's times saved by the first one;
  two drafts «Положить в игру» (a sandbox folder, WF_INSTALL_DIR): the second one's estimate has every stage of
  the job, the copy into the game too, so the header promises «из ≈ …» while it runs;
  a Duskfall copy whose saved times are far below its real build: the header and the stage line say
  «дольше обычного» instead of a smaller expected total.

usage: python opt_build_words.py [scale]"""
import json, os, re, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'bw{int(scale * 10)}'
A.W = A.SB + '/sbwords'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wfwords.exe'
for d in ('maps', 'out', 'lad', 'autosave'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(A.W + '/out')
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
LATIN = re.compile(r'[A-Za-z]')
# the decompiled Duskfall with the comment line the VMF reader rejects stripped
DUSK = os.environ.get('OPT_DUSK', A.SB + '/sbopt/rp_duskfall.vmf')


def build(e, name, want='считаю', mode='draft', install=False):
    """Start a build by input and watch it; returns the finished job and everything the window said."""
    e.key('F9', frames=8)
    e.click(f'build:mode:{mode}', frames=4)
    if install:
        e.click('build:install', frames=4)
    e.click('build:go', frames=8)
    lines, tails, shot, j, t0 = set(), [], None, {}, time.time()
    while time.time() - t0 < 600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        shown = j.get('shown') or {}
        if shown.get('running'):
            lines.add((j.get('current'), shown['running']))
        if shown.get('header_tail') and (not tails or tails[-1] != shown['header_tail']):
            tails.append(shown['header_tail'])
        if shot is None and j.get('current') == 'vrad' and want in (shown.get('running') or ''):
            shot = e.shot(name)
        if j and not j.get('running', True):
            break
        time.sleep(0.25)
    return j, lines, tails, shot


GAME = A.W + '/game_maps'
shutil.rmtree(GAME, ignore_errors=True)
os.makedirs(GAME)
e = A.Ed(tag, args=['--start'], scale=scale, size=SIZE, extra_env={'WF_INSTALL_DIR': GAME, 'WF_LAUNCH_DRY': '1'})
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:size:small')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t = time.time()
    while time.time() - t < 8:
        if e.call(cmd='ui').get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    time.sleep(2)
    e.settle(6)

    j, lines, tails, shot = build(e, '1_first')
    check(j.get('exit') == 0, f'first draft built: {j.get("exit")} {j.get("error")}')
    est = j.get('estimate') or {}
    check(not any(est.get(k) for k in ('vbsp', 'vvis', 'vrad')), f'the first build of a map promises no time per stage: {est}')
    check(not any('≈' in t for t in tails), f'and none in the header: {tails}')
    raw = [s['step'] for s in (j.get('step') or {}).values()]
    check(any(LATIN.search(s) for s in raw), f'the compiler did report its own step names: {raw}')
    bad = [l for l in lines if LATIN.search(l[1])]
    check(lines and not bad, f'running lines in plain words, none with compiler names: {sorted(lines)[:6]} bad {bad[:3]}')
    # the whole build lasts under a second, so a percent line may fall between two looks; the long build below
    # asserts it
    pct = [l for _, l in lines if '%' in l]
    check(all(re.match(r'считаю… \d+ % · \d+ с$', l) for l in pct), f'stage lines with a percent read «считаю… N % · N с»: {pct or "none caught"}')
    check(True, f'shot during the light stage {shot} (the stage lasts under a second here, may be missed)')
    out = os.path.dirname((j.get('finished') or {}).get('out') or '')
    times = os.path.join(out, '.plaintimes.json')
    saved = json.load(open(times, encoding='utf-8'))['draft']
    check(True, f'times saved by the first draft: {saved}')
    e.key('Escape', frames=6)

    j2, lines2, tails2, _ = build(e, '2_second')
    check(j2.get('exit') == 0, f'second draft built: {j2.get("exit")}')
    est2 = j2.get('estimate') or {}
    check(all(k in est2 and abs(est2[k] - saved[k]) < 0.05 for k in ('vbsp', 'vvis', 'vrad')), f'second estimate = this map\'s last times: {est2} vs {saved}')
    e.settle(4)
    check(True, 'shot ' + e.shot('2_done'))
    e.key('Escape', frames=6)

    j3, _, _, _ = build(e, '3_install', install=True)
    check(j3.get('exit') == 0 and 'install' in (j3.get('done') or {}), f'draft into the game: {j3.get("exit")}, done {j3.get("done")}')
    saved = json.load(open(times, encoding='utf-8'))['draft']
    e.key('Escape', frames=6)
    j4, _, tails4, _ = build(e, '4_install_again', install=True)
    check(j4.get('exit') == 0 and j4.get('stages') == ['vbsp', 'vvis', 'vrad', 'install'], f'again into the game: {j4.get("exit")}, stages {j4.get("stages")}')
    est4 = j4.get('estimate') or {}
    check(all(k in est4 and abs(est4[k] - saved[k]) < 0.05 for k in j4.get('stages') or ['?']), f'its estimate has every stage of the job, the copy too: {est4} vs {saved}')
    check(any('≈' in t for t in tails4), f'and the header promised a total while it ran: {tails4}')
    e.settle(4)
    check(True, 'shot ' + e.shot('4_done'))
finally:
    e.stop()

# An empty map builds in a couple of seconds, too fast to run late; a real map whose saved times are far below its
# actual build stands for a slow run.
name = 'rp_duskfall'
os.makedirs(f'{A.MAPS}/{name}', exist_ok=True)
vmf = f'{A.MAPS}/{name}/{name}.vmf'
shutil.copyfile(DUSK, vmf)
os.makedirs(f'{A.W}/out/{name}', exist_ok=True)
times = f'{A.W}/out/{name}/.plaintimes.json'
json.dump({'draft': {'vbsp': 0.5, 'vvis': 0.5, 'vrad': 0.5}}, open(times, 'w', encoding='utf-8'))
e = A.Ed(tag + 'd', args=[vmf], scale=scale, size=SIZE)
try:
    e.wait_loaded(timeout=900)
    e.settle(10)
    j3, lines3, tails3, shot3 = build(e, '3_slow', 'дольше обычного')
    check(j3.get('exit') == 0, f'Duskfall draft built: {j3.get("exit")} {j3.get("error")}')
    out = os.path.dirname((j3.get('finished') or {}).get('out') or '')
    check(os.path.normcase(os.path.abspath(out)) == os.path.normcase(os.path.abspath(f'{A.W}/out/{name}')), f'built into the folder whose times were read: {out}')
    el = j3.get('elapsed_s') or 0
    check(el > 6, f'the build ran well past the 1.5 s estimate: {el} s')
    check(any('дольше обычного' in t for t in tails3), f'the header says «дольше обычного»: {tails3}')
    late = next((i for i, t in enumerate(tails3) if 'дольше обычного' in t), len(tails3))
    check(all('дольше обычного' in t for t in tails3[late:]), f'and keeps saying it to the end, no estimate after it: {tails3}')
    check(any('дольше обычного' in l for _, l in lines3), f'and the stage line too: {sorted(lines3)[-3:]}')
    check(not any(LATIN.search(l) for _, l in lines3), 'still no compiler names')
    check(any(c == 'vrad' and re.match(r'считаю… \d+ % · ', l) for c, l in lines3), f'the light stage reads «считаю… N %»: {[l for c, l in lines3 if c == "vrad"][:4]}')
    check(shot3 is not None, f'shot of the late light stage {shot3}')
finally:
    e.stop()
A.finish()
