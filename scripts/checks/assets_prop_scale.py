"""Scaled prop_static instances compile with sprp v11 stride 80 and record scales matching real editor bounds;
unscaled maps (even with a scaled prop_dynamic) keep the default sprp v10 stride 72 format. Input VMFs remain
unchanged by compiling. Usage: assets_prop_scale.py [scale]"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'propscale_{str(scale).replace(".", "")}'
install_copy()


def build_draft(ed):
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    ed.settle(4)
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('error'):
            break
        time.sleep(2)
    return s


# 1. Sealed sandbox with three scaled prop_static instances at x=120/256/390 (uniformscale 0.5/1/1.75)
SCALED_CASES = [
    (300, 120, 0.5, 64.0),
    (301, 256, 1.0, 128.0),
    (302, 390, 1.75, 224.0),
]
scaled_extra = ''.join(
    f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n'
    f'\t"origin" "{x} 128 64"\n\t"angles" "0 0 0"\n\t"uniformscale" "{sc:g}"\n}}\n'
    for eid, x, sc, _ in SCALED_CASES
)
shutil.rmtree(W + '/out/rhpropscale', ignore_errors=True)
vmf_scaled = make_map('rhpropscale', scaled_extra, roof=True)
vmf_scaled_before = open(vmf_scaled, 'rb').read()

ed = Ed(tag, args=[vmf_scaled], scale=scale)
try:
    ed.wait_loaded()
    wait(
        lambda: len(ed.call(cmd='list', model=WALLM)['entities']) == 3
        and all(e.get('box') for e in ed.call(cmd='list', model=WALLM)['entities']),
        'scaled prop bounds loaded',
    )
    ed.call(cmd='camera', pos=[256, 380, 140], ang=[12, -90])
    ed.settle(6)
    ed.shot('1_scaled_editor')

    ents = sorted(ed.call(cmd='list', model=WALLM)['entities'], key=lambda e: e['origin'][0])
    check(len(ents) == 3, f'three static props in editor: {len(ents)}')
    editor_heights = []
    for e, (eid, x, sc, exp_h) in zip(ents, SCALED_CASES):
        h = e['box'][1][2] - e['box'][0][2]
        editor_heights.append(h)
        check(e['class'] == 'prop_static', f'prop {eid} class is prop_static: {e["class"]}')
        check(abs(e['origin'][0] - x) < 0.5, f'prop {eid} x={e["origin"][0]} expected {x}')
        check(abs(e.get('scale', 1.0) - sc) < 1e-4, f'prop {eid} editor scale={e.get("scale")} expected {sc}')
        check(abs(h - exp_h) < 2.0, f'prop {eid} editor height={h:.2f} expected ~{exp_h}')
    unit_h = editor_heights[1] if len(editor_heights) > 1 else 0.0
    check(unit_h > 0, f'unit prop height > 0: {unit_h}')

    s = build_draft(ed)
    ed.settle(4)
    ed.shot('2_scaled_built')
    check(s.get('exit') == 0, f'scaled build finished: exit {s.get("exit")} {s.get("error")}')
    check(open(vmf_scaled, 'rb').read() == vmf_scaled_before, 'scaled input VMF unchanged after compile')

    bsp = W + '/out/rhpropscale/rhpropscale.bsp'
    if os.path.isfile(bsp):
        ver, stride, recs = bsp_static_prop_records(bsp)
        check(ver == 11 and stride == 80, f'compiled sprp is v11 stride 80: ver={ver} stride={stride}')
        recs = sorted(recs, key=lambda r: r['origin'][0])
        check(len(recs) == 3, f'three compiled static prop records: {len(recs)}')
        for r, e, h, (eid, x, sc, _exp_h) in zip(recs, ents, editor_heights, SCALED_CASES):
            check(r['model'] == WALLM, f'prop {eid} model={r["model"]}')
            dist = max(abs(r['origin'][k] - e['origin'][k]) for k in range(3))
            check(dist < 0.5, f'prop {eid} origin matches editor: bsp={r["origin"]} ed={e["origin"]}')
            check(r['scale'] is not None and abs(r['scale'] - sc) < 1e-4, f'prop {eid} bsp scale={r["scale"]} expected {sc}')
            if unit_h > 0:
                ed_ratio = h / unit_h
                check(
                    r['scale'] is not None and abs(r['scale'] - ed_ratio) < 0.02,
                    f'prop {eid} bsp scale={r["scale"]} matches editor height ratio={ed_ratio:.4f}',
                )
    else:
        check(False, 'no scaled BSP')
finally:
    ed.stop()

# 2. Unscaled prop_static + scaled prop_dynamic: static lump keeps default format (v10 stride 72)
plain_extra = (
    f'entity\n{{\n\t"id" "310"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n'
    f'\t"origin" "192 128 64"\n\t"angles" "0 0 0"\n}}\n'
    f'entity\n{{\n\t"id" "311"\n\t"classname" "prop_dynamic"\n\t"model" "{WALLM}"\n'
    f'\t"origin" "320 128 64"\n\t"angles" "0 0 0"\n\t"modelscale" "1.75"\n}}\n'
)
shutil.rmtree(W + '/out/rhpropunscaled', ignore_errors=True)
vmf_plain = make_map('rhpropunscaled', plain_extra, roof=True)
vmf_plain_before = open(vmf_plain, 'rb').read()

ed2 = Ed(f'{tag}_plain', args=[vmf_plain], scale=scale)
try:
    ed2.wait_loaded()
    wait(
        lambda: len(ed2.call(cmd='list', model=WALLM)['entities']) == 2
        and all(e.get('box') for e in ed2.call(cmd='list', model=WALLM)['entities']),
        'unscaled + dynamic prop bounds loaded',
    )
    s2 = build_draft(ed2)
    check(s2.get('exit') == 0, f'unscaled build finished: exit {s2.get("exit")} {s2.get("error")}')
    check(open(vmf_plain, 'rb').read() == vmf_plain_before, 'unscaled input VMF unchanged after compile')

    bsp2 = W + '/out/rhpropunscaled/rhpropunscaled.bsp'
    if os.path.isfile(bsp2):
        ver2, stride2, recs2 = bsp_static_prop_records(bsp2)
        check(ver2 == 10 and stride2 == 72, f'unscaled map retains default sprp v10 stride 72: ver={ver2} stride={stride2}')
        check(len(recs2) == 1 and recs2[0]['model'] == WALLM and recs2[0]['scale'] is None, f'unscaled static prop record: {recs2}')
    else:
        check(False, 'no unscaled BSP')
finally:
    ed2.stop()

finish()
