"""render_view on a big generated map: time of every pass, memory, the person's worst frame meanwhile.

    WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox> [WF_VISION_OUT=<folder>] [WF_BIG_BLOCKS=8000] [WF_BIG_THINGS=4000]
    python assist_vision_big.py <tag>

A new small map (its terrain) gets WF_BIG_BLOCKS boxes and WF_BIG_THINGS crates written into its VMF, then is opened.
Only arguments the first version of render_view knew are used, so an older build can be measured the same way.
"""
import glob, json, os, random, re, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fixlib as F

OUT = os.environ.get('WF_VISION_OUT') or F.SHOTS
BLOCKS = int(os.environ.get('WF_BIG_BLOCKS') or 8000)
THINGS = int(os.environ.get('WF_BIG_THINGS') or 4000)
CRATE = 'models/props_junk/wood_crate001a.mdl'
TAG = sys.argv[1] if len(sys.argv) > 1 else 'big'


def box(sid, fid, lo, hi):
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    p = lambda x, y, z: f'({x} {y} {z})'
    sides = [
        (p(x0, y1, z1), p(x1, y1, z1), p(x1, y0, z1)),
        (p(x0, y0, z0), p(x1, y0, z0), p(x1, y1, z0)),
        (p(x0, y1, z1), p(x0, y0, z1), p(x0, y0, z0)),
        (p(x1, y1, z0), p(x1, y0, z0), p(x1, y0, z1)),
        (p(x1, y1, z1), p(x0, y1, z1), p(x0, y1, z0)),
        (p(x1, y0, z0), p(x0, y0, z0), p(x0, y0, z1)),
    ]
    out = [f'\tsolid\n\t{{\n\t\t"id" "{sid}"']
    for i, s in enumerate(sides):
        out.append(f'\t\tside\n\t\t{{\n\t\t\t"id" "{fid + i}"\n\t\t\t"plane" "{s[0]} {s[1]} {s[2]}"\n\t\t\t"material" "BRICK/BRICKWALL001A"\n'
                   f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}')
    out.append('\t}')
    return '\n'.join(out) + '\n'


def grow(vmf):
    text = open(vmf, encoding='utf-8', errors='replace').read()
    ids = [int(x) for x in re.findall(r'"id" "(\d+)"', text)]
    nid = max(ids) + 1000
    rnd = random.Random(7)
    # end of the world block: its closing brace at column 0
    w = text.index('world\n{')
    depth, i = 0, w
    while True:
        c = text[i]
        if c == '{':
            depth += 1
        elif c == '}':
            depth -= 1
            if depth == 0:
                break
        i += 1
    solids = []
    for k in range(BLOCKS):
        x, y = rnd.uniform(-1800, 1800), rnd.uniform(-1800, 1800)
        sx, sy, sz = rnd.choice([8, 16, 24, 32]), rnd.choice([8, 16, 24, 32]), rnd.choice([16, 32, 64, 96])
        x, y = int(x), int(y)
        solids.append(box(nid, nid + 1, (x, y, -16), (x + sx, y + sy, sz)))
        nid += 8
    ents = []
    for k in range(THINGS):
        x, y = int(rnd.uniform(-1800, 1800)), int(rnd.uniform(-1800, 1800))
        ents.append(f'entity\n{{\n\t"id" "{nid}"\n\t"classname" "prop_static"\n\t"angles" "0 {rnd.randint(0, 359)} 0"\n\t"model" "{CRATE}"\n'
                    f'\t"solid" "6"\n\t"origin" "{x} {y} 0"\n}}\n')
        nid += 1
    text = text[:i] + ''.join(solids) + text[i:]
    text = text.rstrip('\n') + '\n' + ''.join(ents)
    open(vmf, 'w', encoding='utf-8', newline='\n').write(text)


def perf(ed):
    p = ed.call(cmd='perf')
    keep = ('ms_avg', 'ms_p99', 'ms_max', 'frames')
    out = {k: p.get(k) for k in keep}
    for k, v in p.items():
        if isinstance(v, (int, float)) and ('mb' in k or 'mem' in k):
            out[k] = v
        if isinstance(v, dict):
            for k2, v2 in v.items():
                if isinstance(v2, (int, float)) and ('mb' in k2 or 'mem' in k2):
                    out[f'{k}.{k2}'] = v2
    return out


def main():
    os.makedirs(OUT, exist_ok=True)
    exe = F.setup()
    ed = F.Ed(exe, TAG)
    try:
        d = ed.new_map('big')
        vmf = sorted(glob.glob(f'{d}/**/*.vmf', recursive=True), key=os.path.getmtime)[-1]
        ed.try_call(cmd='save')
        ed.stop()
        grow(vmf)
        ed = F.Ed(exe, TAG)
        t0 = time.time()
        ed.call(cmd='open', path=vmf, force=True)
        s = ed.wait_loaded(600)
        print(f'opened {os.path.basename(vmf)} in {time.time() - t0:.1f}s; counts {s.get("counts") or s.get("entities")}', flush=True)
        ed.call(cmd='camera', pos=[0, -2600, 900], ang=[25, 90])
        ed.settle(120)
        ed.call(cmd='perf', reset=True)
        ed.settle(120)
        print('idle', perf(ed), flush=True)
        area = {'min': [-1000, -1000, -50], 'max': [1000, 1000, 200]}
        runs = [
            ('colour 1280x720', dict(passes=['color'], width=1280, height=720)),
            ('all 1280x720', dict(passes=['color', 'depth', 'normals', 'ids', 'labels'], width=1280, height=720)),
            ('all 1920x1080', dict(passes=['color', 'depth', 'normals', 'ids', 'labels'], width=1920, height=1080)),
            ('all 1920x1080 again', dict(passes=['color', 'depth', 'normals', 'ids', 'labels'], width=1920, height=1080)),
            ('colour 1920x1080', dict(passes=['color'], width=1920, height=1080)),
            ('colour 1920x1080 again', dict(passes=['color'], width=1920, height=1080)),
            ('depth only 1920x1080', dict(passes=['depth'], width=1920, height=1080)),
            ('depth only 1920x1080 again', dict(passes=['depth'], width=1920, height=1080)),
        ]
        for name, kw in runs:
            ed.call(cmd='perf', reset=True)
            t = time.time()
            r = ed.call(cmd='render_view', dir=OUT, name=f'{TAG}_{name.replace(" ", "_")}_{int(t)}', look_at=area, ang=[35, 60], **kw)
            wall = (time.time() - t) * 1000
            ed.settle(10)
            print(f'{name}: ms {r["ms"]} wall {wall:.0f} objects {r.get("objects_total")} | person {perf(ed)}', flush=True)
            ed.call(cmd='perf', reset=True)
            ed.settle(40)
            print(f'   idle after: {perf(ed)}', flush=True)
        ed.call(cmd='perf', reset=True)
        t = time.time()
        r = ed.call(cmd='render_view', dir=OUT, name=f'{TAG}_top_{int(t)}', ortho='top', passes=['color', 'ids', 'labels'], width=1920, height=1080)
        ed.settle(10)
        print(f'top whole map 1920x1080: ms {r["ms"]} objects {r.get("objects_total")} | person {perf(ed)}', flush=True)
    finally:
        ed.stop()


if __name__ == '__main__':
    main()
