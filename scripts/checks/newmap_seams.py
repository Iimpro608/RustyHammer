"""The ground of a new map comes out of the default «Собрать» without a grid of dark lines.

A new map at dusk gets four lamps close to the ground (so the light changes across the squares) and a wooden
block; «Собрать» is opened by a click, the mode it offers is left as it is and «Собрать» pressed. From the BSP:
each square is linked to exactly the squares it touches, every square has its lightmap, no luxel of the ground is
black, and the two squares on a shared edge store light within a few per cent of each other (99 % of points within
5 %, none over 15 %; the broken build gives 100 %). Run with the game's own compilers (small and medium map) and with tools++.

The game's vrad given -fast together with -noextra leaves the last luxel row and column of every displacement
black, which shows in the game as dark lines along the ground squares.
Usage: newmap_seams.py [game|pp|both]. Exits nonzero on any failure."""
import glob, os, re, shutil, sys, time

os.environ.setdefault('WF_NM_SB', os.path.join(os.environ.get('TEMP', 'C:/Temp'), 'rh_seams'))
os.environ.setdefault('WF_CHECK_PORTS', '28120-28139')
TOOLSPP = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows'
sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish, install_copy  # noqa: E402
import disp_light  # noqa: E402

W = nmlib.W
which = sys.argv[1] if len(sys.argv) > 1 else 'both'
if which not in ('game', 'pp', 'both'):
    sys.exit(__doc__.rsplit('Usage: ', 1)[1])
runs = []
if which in ('game', 'both'):
    runs += [('none', 'small'), ('none', 'medium')]
if which in ('pp', 'both'):
    runs += [(TOOLSPP, 'small')]
for d in (nmlib.MAPS, W + '/lad', W + '/out', W + '/autosave'):
    shutil.rmtree(d, ignore_errors=True)
install_copy(os.environ.get('WF_EXE', nmlib.BUILT))

LAMPS = [(-700, -300, 96), (300, 500, 160), (900, -900, 64), (-1200, 1100, 128)]
# inside one square, well off its edges; the luxels under it and a margin around it are rightly dark
BLOCK = (128, 128, 320, 320)
COVERED = (96, 96, 352, 352)
# the quick light samples coarsely near a lamp: a few per cent there, 0 on open ground; the broken build gives 100 %
STEP_P99, STEP_MAX = 0.05, 0.15


def extras(t):
    """Four lamps and a wooden block on the ground, written into the saved VMF."""
    nl = '\r\n' if '\r\n' in t else '\n'
    ents = ''
    for k, (x, y, z) in enumerate(LAMPS):
        ents += nl.join(['entity', '{', f'\t"id" "{98001 + k}"', '\t"classname" "light"', '\t"_light" "255 200 150 600"',
                         '\t"_lightHDR" "-1 -1 -1 1"', '\t"_lightscaleHDR" "1"', f'\t"origin" "{x} {y} {z}"', '}', ''])
    i = t.index('cameras' + nl)
    t = t[:i] + ents + t[i:]
    (x0, y0, x1, y1), z1 = BLOCK, 32
    planes = [((x0, y1, z1), (x1, y1, z1), (x1, y0, z1)), ((x0, y0, 0), (x1, y0, 0), (x1, y1, 0)),
              ((x0, y1, z1), (x0, y0, z1), (x0, y0, 0)), ((x1, y1, 0), (x1, y0, 0), (x1, y0, z1)),
              ((x1, y1, z1), (x0, y1, z1), (x0, y1, 0)), ((x1, y0, 0), (x0, y0, 0), (x0, y0, z1))]
    axes = [('[1 0 0 0] 0.25', '[0 -1 0 0] 0.25')] * 2 + [('[0 1 0 0] 0.25', '[0 0 -1 0] 0.25')] * 2 + [('[1 0 0 0] 0.25', '[0 0 -1 0] 0.25')] * 2
    s = [f'\tsolid', '\t{', '\t\t"id" "97001"']
    for k, (p, ax) in enumerate(zip(planes, axes)):
        s += ['\t\tside', '\t\t{', f'\t\t\t"id" "{97010 + k}"', '\t\t\t"plane" "' + ' '.join('(%g %g %g)' % q for q in p) + '"',
              '\t\t\t"material" "WOOD/WOODFLOOR005A"', f'\t\t\t"uaxis" "{ax[0]}"', f'\t\t\t"vaxis" "{ax[1]}"', '\t\t\t"rotation" "0"',
              '\t\t\t"lightmapscale" "16"', '\t\t\t"smoothing_groups" "0"', '\t\t}']
    s += ['\t}', '']
    j = t.index('\tsolid' + nl)
    return t[:j] + nl.join(s) + t[j:]


def build_by_clicks(e):
    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go')
    mode = e.call(cmd='compile', op='status')['mode']
    e.click('build:go', frames=8)
    t0 = time.time()
    while time.time() - t0 < 1800:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            e.settle(6)
            return mode, e.call(cmd='compile', op='status')['job'], time.time() - t0
        time.sleep(1)
    raise RuntimeError('build did not finish')


for tools, size in runs:
    tag = f'seam_{"g" if tools == "none" else "p"}_{size}'
    e = Ed(tag, extra_env={'WF_TOOLSPP': tools}, size='1280x800')
    try:
        e.settle(5)
        e.call(cmd='new_map', name=f'швы {size}', size=size, time='dusk', dir=nmlib.MAPS, force=True)
        e.wait_loaded()
        vmf = e.app()['map']
        name = os.path.basename(vmf)[:-4]
        tiles = len(re.findall(r'\bdispinfo\b', open(vmf, encoding='utf-8').read()))
        t = extras(open(vmf, encoding='utf-8', newline='').read())
        open(vmf, 'w', encoding='utf-8', newline='').write(t)
        e.call(cmd='open', path=vmf, force=True)
        e.wait_loaded()
        e.settle(5)
        mode, job, sec = build_by_clicks(e)
        print(e.shot('built'))
        check(mode == 'draft', f'{tag}: «Собрать» offers the draft by default: {mode}')
        check(job['exit'] == 0 and not job['error'], f'{tag}: built in {sec:.0f} s, error {job["error"]}')
        out = (job.get('finished') or {}).get('out') or ''
        vrad = open(os.path.join(os.path.dirname(out), 'vrad.log'), encoding='latin1').read() if out else ''
        own = "Garry's Mod Edition" in vrad
        check(own == (tools == 'none'), f'{tag}: built by {"the game" if own else "tools++"}')
        print(f'{tag}: build took {job.get("elapsed_s")} s', flush=True)
        r = disp_light.report(out, [COVERED])
        print(f'{tag}: {r}', flush=True)
        check(job.get('mode') == 'draft', f'{tag}: the build ran as a draft: {job.get("mode")}')
        check(r['disps'] == tiles and r['powers'] == [3], f'{tag}: {r["disps"]} squares of {tiles}, power {r["powers"]}')
        check(r['start_not_low_corner'] == 0, f'{tag}: every square starts at its low corner: {r["start_not_low_corner"]} do not')
        check(r['wrong_count'] == 0, f'{tag}: each square is linked to exactly the squares it touches: {r["wrong_count"]} wrong {r["wrong_links"]}')
        check(r['ldr'] is not None, f'{tag}: the ground has light')
        for k in ('ldr', 'hdr'):
            m = r[k]
            if m is None:
                continue
            check(m['faces'] == tiles, f'{tag} {k}: every square has its lightmap: {m["faces"]} of {tiles}')
            check(m['black'] == 0, f'{tag} {k}: no black luxel on the ground: {m["black"]} of {m["luxels"]}')
            check(m['shared'] > 0 and m['step_p99'] <= STEP_P99 and m['step_max'] <= STEP_MAX,
                  f'{tag} {k}: shared edges agree, {m["shared"]} points, 99% within {m["step_p99"]:.4f}, worst {m["step_max"]:.4f}')
    finally:
        e.stop()
    time.sleep(2)

if not nmlib.FAILS:
    for d in (nmlib.MAPS, W + '/out', W + '/autosave'):
        shutil.rmtree(d, ignore_errors=True)
finish()
