"""«Рельеф из карты высот» through input. «Новая карта» with «Из картинки высот…» opens the window on the new map;
a 16-bit test picture (a ramp west to east and a round hill in the middle) is taken; the 3D look turns by dragging;
«Высота гор» tiles and slider, «Сгладить»; «участков рельефа 64 из 16 384»; «Создать» lays the ground as one undo
step with the picture's heights at sample points; «Авто-краска» takes the terrain tool's auto brush;
«Земля → Из картинки» opens the window again; «Сохранить высоты в картинку» writes the ground back out and that
picture rebuilds the same ground; the saved map builds without a leak with every square.
The native file dialogs are answered through `heightmap pick_result`, as a person's choice would come back.
Usage: newmap_heightmap.py [scale]"""
import math, os, shutil, struct, sys, time, zlib

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmh{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
install_copy()

N = 257          # picture side; a small map at power 4 has 129 vertices across, every second pixel
SIDE = 4096
LO = -2048


def f(u, v):
    """Height 0..1 at u (west 0 → east 1), v (north 0 → south 1)."""
    hill = math.exp(-((u - 0.5) ** 2 + (v - 0.5) ** 2) / (2 * 0.12 ** 2))
    return min(1.0, 0.5 * u + 0.5 * hill)


def png16(path, w, h, px):
    raw = b''.join(b'\x00' + b''.join(struct.pack('>H', px[y * w + x]) for x in range(w)) for y in range(h))
    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    with open(path, 'wb') as o:
        o.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 16, 0, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))


def read_png16(path):
    d = open(path, 'rb').read()
    pos, idat, w, h = 8, b'', None, None
    while pos < len(d):
        n = struct.unpack('>I', d[pos:pos + 4])[0]
        t, body = d[pos + 4:pos + 8], d[pos + 8:pos + 8 + n]
        if t == b'IHDR':
            w, h, bits, ct = struct.unpack('>IIBB', body[:10])
            assert bits == 16 and ct == 0, (bits, ct)
        elif t == b'IDAT':
            idat += body
        pos += 12 + n
    raw = zlib.decompress(idat)
    stride = w * 2
    rows, prev = [], bytearray(stride)
    for y in range(h):
        ft, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - 2] if i >= 2 else 0
            b, c = prev[i], (prev[i - 2] if i >= 2 else 0)
            if ft == 1: line[i] = (line[i] + a) & 255
            elif ft == 2: line[i] = (line[i] + b) & 255
            elif ft == 3: line[i] = (line[i] + (a + b) // 2) & 255
            elif ft == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append([struct.unpack('>H', line[2 * x:2 * x + 2])[0] for x in range(w)])
        prev = line
    return w, h, rows


pic = W + '/hm_test.png'
os.makedirs(W, exist_ok=True)
png16(pic, N, N, [round(f(x / (N - 1), y / (N - 1)) * 65535) for y in range(N) for x in range(N)])

# sample points on the vertex grid (every 32 units): (i, j) from the south-west corner
PTS = [(0, 64), (128, 64), (64, 64), (32, 96), (96, 20), (64, 0), (10, 120)]


def at(i, j):
    return [LO + i * 32, LO + j * 32]


def want(i, j, height):
    return height * f(i / 128, 1 - j / 128)


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def hm(e, **kw):
    return e.call(cmd='heightmap', **kw)


def heights(e):
    return hm(e, op='sample', at=[at(i, j) for i, j in PTS])['z']


e = Ed(tag, scale=scale)
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:size:small')
    e.click('newmap:time:day')
    e.click('newmap:relief:image', frames=4)
    print(e.shot('card'))
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    no_tour(e)
    e.wait_rect('hm:window')
    s = hm(e)
    check(s['open'] and s['area']['tiles'] == 64, f'the window opens on the new map: {s["open"]} {s["area"]}')

    r = hm(e, op='pick_result', what='image', path=pic)
    check(r['image'] and r['image']['w'] == N and r['image']['bits'] == 16, f'picture taken: {r["image"]}')
    check(r['plan']['power'] == 4 and r['plan']['total'] == 64 and r['plan']['fits'], f'plan: {r["plan"]}')
    e.settle(6)
    check(e.rect('hm:count') is not None, 'count line shown')
    yaw0 = r['yaw']
    pv = e.rect('hm:preview')
    cx, cy = (pv[0] + pv[2]) / 2, (pv[1] + pv[3]) / 2
    e.inp({'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + 80, cy], 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=6)
    check(abs(hm(e)['yaw'] - yaw0) > 0.3, 'dragging turns the 3D look')
    print(e.shot('preview'))

    e.click('hm:height:high', frames=6)
    check(hm(e)['height'] == 2048, f'«Высокие»: {hm(e)["height"]}')
    sl = e.rect('hm:height')
    e.inp({'move': [sl[0] + 4, (sl[1] + sl[3]) / 2]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [sl[2] + 20, (sl[1] + sl[3]) / 2], 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=8)
    s = hm(e)
    check(abs(s['height'] - s['area']['max_height']) <= 16, f'slider to the end: {s["height"]} of {s["area"]["max_height"]}')
    e.click('hm:height:mid', frames=6)
    e.click('hm:smooth:none', frames=6)
    s = hm(e)
    H = s['height']
    check(H == 768 and s['smooth'] == 'none', f'«Средние», no smoothing: {H} {s["smooth"]}')

    undo0 = e.call(cmd='status')['undo']
    e.click('hm:create', frames=20)
    s = hm(e)
    check(s['made'] and e.call(cmd='status')['undo'] == undo0 + 1, f'«Создать»: one undo step, {s.get("note")}')
    z = heights(e)
    bad = [(p, zz, round(want(*p, H), 1)) for p, zz in zip(PTS, z) if zz is None or abs(zz - want(*p, H)) > 1.0]
    check(not bad, f'heights follow the picture at {len(PTS)} points: {bad or z}')
    print(e.shot('made'))
    e.call(cmd='camera', pos=[-3600, -3600, 2200], ang=[24, 45])
    e.settle(30)
    print(e.shot('made3d'))

    e.click('hm:autopaint', frames=8)
    u = e.ui()
    check(u.get('tool') == 'Terrain' and (u.get('terrain_tool') or {}).get('brush') == 'auto', f'«Авто-краска» takes the auto brush: {u.get("tool")} {(u.get("terrain_tool") or {}).get("brush")}')
    check(not hm(e)['open'], 'the window steps aside for it')
    print(e.shot('autopaint'))
    e.key('Escape', frames=4)
    e.call(cmd='tool', name='move')

    # «Земля → Из картинки»
    e.click('group:ground', frames=6)
    e.wait_rect('tool:Из картинки')
    e.click('tool:Из картинки', frames=8)
    check(hm(e)['open'], '«Земля → Из картинки» opens the window')
    out = W + '/hm_out.png'
    if os.path.exists(out):
        os.remove(out)
    r = hm(e, op='pick_result', what='export', path=out)
    ex = r.get('export') or {}
    check(os.path.exists(out) and ex.get('w') == 129 and ex.get('h') == 129, f'heights saved: {ex}')
    w, h, rows = read_png16(out)
    rng = ex['range']
    errs = [abs(rows[128 - j][i] / 65535 * rng - want(i, j, H)) for i, j in PTS]
    check(max(errs) < 1.5, f'saved picture holds the heights: worst {max(errs):.2f}')
    print(e.shot('export'))

    # an export never lands where it must not: the map file, a file of another kind, an existing picture unasked
    vmf = e.app()['map']
    before = open(vmf, 'rb').read()
    for bad, word in ((vmf, 'PNG'), (vmf[:-4] + '.rhproj', 'PNG')):
        try:
            hm(e, op='export', path=bad, replace=True)
            check(False, f'export to {os.path.basename(bad)} refused')
        except RuntimeError as x:
            check(word in str(x), f'export to {os.path.basename(bad)} refused: {x}')
    check(open(vmf, 'rb').read() == before, 'the map file is untouched by the refused exports')
    keep = open(out, 'rb').read()
    try:
        hm(e, op='export', path=out)
        check(False, 'an existing picture is not replaced without asking')
    except RuntimeError as x:
        check('уже есть' in str(x), f'an existing picture is not replaced without asking: {x}')
    check(open(out, 'rb').read() == keep and not os.path.exists(out + '.rh_part') and not os.path.exists(out[:-4] + '.png.rh_part'), 'the existing picture is as it was')

    # the saved picture back: take the ground away, then build it from the export
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=20)
    check(all(abs(v or 0) < 0.01 for v in heights(e)), 'Ctrl+Z: flat again')
    hm(e, op='set', preset='low')
    hm(e, op='pick_result', what='image', path=out)
    got = hm(e)['height']
    check(abs(got - rng) < 0.05, f'«Высота гор» filled from the saved picture: {got} (white = {rng})')
    print(e.shot('reload_height'))
    e.click('hm:create', frames=20)
    z2 = heights(e)
    diff = max(abs(a - b) for a, b in zip(z, z2))
    check(diff < 2.0, f'round trip through the picture: worst {diff:.2f}')
    e.key('Escape', frames=4)
    hm(e, on=False)

    # «Границы мира» east by two squares: the new ground carries the east edge's heights, no step
    e.click('menu:Файл', frames=6)
    e.click('file:bounds', frames=8)
    we, ea = e.wait_rect('bounds:edge:west'), e.wait_rect('bounds:edge:east')
    upp = SIDE / (((ea[0] + ea[2]) - (we[0] + we[2])) / 2)
    x, y = (ea[0] + ea[2]) / 2, (ea[1] + ea[3]) / 2
    e.inp({'move': [x, y]}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [x + 1024 / upp, y], 'frames': 24}}, {'wait': 4}, {'release': 'left'}, frames=10)
    bx = e.call(cmd='bounds')
    check(bx['box']['hi'][0] == 3072 and bx['tiles'] == 80, f'map grew east: {bx["box"]["hi"]} {bx["tiles"]} squares')
    ys = [-1500, -300, 0, 900]
    zz = hm(e, op='sample', at=[[x, y] for y in ys for x in (2040, 2056, 2600, 3060)])['z']
    rows = [zz[k * 4:(k + 1) * 4] for k in range(len(ys))]
    steps = [max(abs(v - r[0]) for v in r if v is not None) if None not in r else None for r in rows]
    check(all(s is not None and s < 1.0 for s in steps), f'new squares continue the edge, no step: {steps} at {[round(r[0]) for r in rows]}')
    print(e.shot('grown'))
    e.call(cmd='bounds', show=False)
    e.settle(4)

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
    o = (job.get('finished') or {}).get('out')
    if o:
        log = os.path.join(os.path.dirname(o), 'vbsp.log')
        text = open(log, encoding='utf-8', errors='replace').read() if os.path.exists(log) else ''
        check('leaked' not in text.lower(), 'no leak in vbsp.log')
        b = B.read(o)
        check(b['dispinfo'] == bx['tiles'], f'every square built: {b["dispinfo"]} of {bx["tiles"]}')
finally:
    e.stop()
finish()
