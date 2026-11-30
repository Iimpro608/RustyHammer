"""«Границы мира» through input on a new small map: «Файл → Границы мира…» opens the window; dragging the east
knob grows the map by whole ground squares (shell and ground follow, one undo step, «Лимиты движка» sees the new
reach); the north knob shrinks it; the sky knob raises the sky; the west knob cannot close over the things at the
centre and says why; Ctrl+Z undoes one drag; the saved map builds without a leak with every ground square.
Usage: newmap_bounds.py [scale]"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmb{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
install_copy()

TILE = 512
SPAN = 2 * 16384 * 1.06  # what the window's top view spans across


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def box(e):
    return e.call(cmd='bounds')


def drag(e, knob, dx, dy):
    r = e.wait_rect(knob)
    x, y = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    e.call(cmd='input', steps=[{'move': [x, y]}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [x + dx, y + dy], 'frames': 24}}, {'wait': 4}, {'release': 'left'}])
    e.settle(8)


def tiles_of(b):
    lo, hi = b['box']['lo'], b['box']['hi']
    return round((hi[0] - lo[0]) / TILE) * round((hi[1] - lo[1]) / TILE)


def extent_estimate(e, want, timeout=8):
    t0 = time.time()
    v = None
    while time.time() - t0 < timeout:
        v = next((r.get('estimate') for r in e.call(cmd='limits').get('limits') or [] if r.get('id') == 'extents'), None)
        if v is not None and v >= want:
            return v
        e.settle(10)
    return v


e = Ed(tag, scale=scale)
try:
    e.settle(5)
    e.call(cmd='new_map', name='границы', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    e.click('menu:Файл', frames=6)
    e.click('file:bounds', frames=8)
    e.wait_rect('bounds:edge:east')
    b = box(e)
    check(b['open'] and b['movable'], f'window open, box movable: {b.get("open")} {b.get("movable")}')
    check(b['box']['lo'] == [-2048, -2048, -64] and b['box']['hi'] == [2048, 2048, 3072], f'box of a small map: {b["box"]}')
    check(b['tiles'] == 64, f'64 ground squares: {b["tiles"]}')
    print(e.shot('open'))

    # units per screen pixel, from the knobs on the box's west and east edges
    we, ea = e.rect('bounds:edge:west'), e.rect('bounds:edge:east')
    upp = 4096 / (((ea[0] + ea[2]) - (we[0] + we[2])) / 2)
    undo0 = e.call(cmd='status')['undo']
    drag(e, 'bounds:edge:east', 2048 / upp, 0)
    b = box(e)
    check(b['box']['hi'][0] == 4096, f'east edge out by 2048: {b["box"]["hi"]}')
    check(b['tiles'] == tiles_of(b) == 96, f'ground follows: {b["tiles"]} squares')
    check(e.call(cmd='status')['undo'] == undo0 + 1, 'one drag is one undo step')
    est = extent_estimate(e, 4112)
    check(est is not None and est >= 4112, f'«Лимиты движка» sees the new reach: {est}')
    print(e.shot('east'))
    e.call(cmd='limits', open=True)
    e.settle(10)
    print(e.shot('limits'))
    e.call(cmd='limits', open=False)
    e.settle(4)

    we, ea = e.rect('bounds:edge:west'), e.rect('bounds:edge:east')
    upp = 6144 / (((ea[0] + ea[2]) - (we[0] + we[2])) / 2)
    drag(e, 'bounds:edge:north', 0, 1024 / upp)
    b = box(e)
    check(b['box']['hi'][1] == 1024, f'north edge in by 1024: {b["box"]["hi"]}')
    check(b['tiles'] == tiles_of(b) == 72, f'ground squares cut away: {b["tiles"]}')

    drag(e, 'bounds:edge:top', 0, -20)
    b = box(e)
    check(b['box']['hi'][2] > 3072, f'sky raised: {b["box"]["hi"][2]}')

    # past the spawn, sun and fog at the centre the west edge stops and says why
    we, ea = e.rect('bounds:edge:west'), e.rect('bounds:edge:east')
    upp = 6144 / (((ea[0] + ea[2]) - (we[0] + we[2])) / 2)
    drag(e, 'bounds:edge:west', 4000 / upp, 0)
    b = box(e)
    check(b['box']['lo'][0] == -512, f'west edge stops at the things: {b["box"]["lo"]}')
    check(bool(b.get('note')), f'and says why: {b.get("note")}')
    print(e.shot('stopped'))
    undo1 = e.call(cmd='status')['undo']
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    b = box(e)
    check(b['box']['lo'][0] == -2048 and e.call(cmd='status')['undo'] == undo1 - 1, f'Ctrl+Z takes back one drag: {b["box"]["lo"]}')

    # the whole thing from above in 3D: gold box, red limit
    e.call(cmd='camera', pos=[-9000, -9000, 9000], ang=[35, 45])
    e.settle(20)
    print(e.shot('3d'))

    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    check(not e.call(cmd='status').get('dirty'), 'saved')
    ga = ground_alphas(e.app()['map'])
    # grass is the second texture of its blend: every grass vertex, old and new squares alike, at 255
    check(ga.get('NATURE/BLENDDIRTGRASS001A') == {255}, f'grass squares keep the grass blend: {ga}')
    e.call(cmd='compile', op='start', mode='draft')
    t0 = time.time()
    while time.time() - t0 < 300:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    check(job['exit'] == 0 and not job['error'], f'draft built: {job["exit"]} {job["error"]}')
    out = (job.get('finished') or {}).get('out')
    if out:
        log = os.path.join(os.path.dirname(out), 'vbsp.log')
        text = open(log, encoding='utf-8', errors='replace').read() if os.path.exists(log) else ''
        check('leaked' not in text.lower(), 'no leak in vbsp.log')
        r = B.read(out)
        check(r['dispinfo'] == b['tiles'], f'every ground square built: {r["dispinfo"]} of {b["tiles"]}')
        check(r['sky_faces'] >= 5, f'sky faces: {r["sky_faces"]}')
finally:
    e.stop()
finish()
