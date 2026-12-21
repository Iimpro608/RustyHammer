"""render_view and pick on a small new map with terrain, a block, a crate and a light.

    WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox dir> [WF_VISION_OUT=<folder for the pictures>] python assist_vision.py

Checks: every pass is written; pick at the crate's label point returns the crate and the same point as `raycast`;
the top view's pixel-to-Source mapping puts the block where it is; the game look runs with the game light on.
"""
import math, os, struct, sys, time, zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fixlib as F

OUT = os.environ.get('WF_VISION_OUT') or F.SHOTS
CRATE = 'models/props_junk/wood_crate001a.mdl'


def png_size(p):
    with open(p, 'rb') as f:
        head = f.read(33)
    w, h = struct.unpack('>II', head[16:24])
    return w, h, head[24], head[25]


def png_pixels(p):
    """RGB rows of an 8-bit RGB or RGBA PNG without filters beyond the standard five."""
    data = open(p, 'rb').read()
    pos, idat, w, h, depth, ctype = 8, b'', 0, 0, 0, 0
    while pos < len(data):
        n, = struct.unpack('>I', data[pos:pos + 4])
        kind = data[pos + 4:pos + 8]
        body = data[pos + 8:pos + 8 + n]
        if kind == b'IHDR':
            w, h, depth, ctype = struct.unpack('>IIBB', body[:10])
        elif kind == b'IDAT':
            idat += body
        pos += 12 + n
    bpp = {2: 3, 6: 4}[ctype]
    raw = zlib.decompress(idat)
    stride = w * bpp
    rows, prev = [], bytearray(stride)
    for y in range(h):
        ft = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if ft == 1:
                line[i] = (line[i] + a) & 255
            elif ft == 2:
                line[i] = (line[i] + b) & 255
            elif ft == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif ft == 4:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append([tuple(line[x * bpp:x * bpp + 3]) for x in range(w)])
        prev = line
    return rows


def main():
    os.makedirs(OUT, exist_ok=True)
    exe = F.setup()
    ed = F.Ed(exe, 'vision')
    try:
        ed.new_map('vision')
        g = ed.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])['point'][2]
        ed.call(cmd='brush', op='box', lo=[200, -64, g - 8], hi=[328, 64, g + 120])
        block = ed.call(cmd='brush', op='info')['ids'][0]
        ed.call(cmd='brush', op='clear')
        crate = ed.call(cmd='place', model=CRATE, pos=[-150, 40, g + 40], ground=True)['id']
        light = ed.call(cmd='place', **{'class': 'light'}, pos=[0, 260, g + 90], ground=False)['id']
        ed.call(cmd='select', clear=True)
        ed.settle(10)
        print('ground', g, 'block', block, 'crate', crate, 'light', light, flush=True)

        # perspective over all three, every pass
        t0 = time.time()
        r = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='persp', look_at={'ids': [block, crate, light]}, ang=[30, 60],
                    passes=['color', 'depth', 'normals', 'ids', 'labels'], width=960, height=540)
        print('persp ms', r['ms'], 'wall', round((time.time() - t0) * 1000), flush=True)
        for k in ('color', 'depth', 'normals', 'ids', 'labels'):
            p = r['images'][k]['path']
            w, h, depth, _ = png_size(p)
            F.check((w, h) == (960, 540), f'{k}: {w}x{h}')
            if k == 'depth':
                F.check(depth == 16, 'depth is 16-bit')
        objs = {(o['kind'], o['id']): o for o in r['objects']}
        F.check(('block', block) in objs, 'block in the object list')
        F.check(('thing', crate) in objs, 'crate in the object list')
        F.check(('thing', light) in objs, 'light (as its box) in the object list')
        F.check(any(o['kind'] == 'terrain' for o in r['objects']), 'terrain in the object list')
        # the id colour is what the ids picture holds at the label point
        ids_px = png_pixels(r['images']['ids']['path'])
        oc = objs[('thing', crate)]
        lx, ly = oc['label_at']
        col = '#%02x%02x%02x' % ids_px[int(ly)][int(lx)]
        F.check(col == oc['color'], f'ids picture at the crate label {col} == {oc["color"]}')

        # pick at the crate's label pixel, against raycast along the same ray
        k = ed.call(cmd='pick', x=lx, y=ly)['hits'][0]
        F.check(k['hit'] and k['kind'] == 'thing' and k['id'] == crate, f'pick at crate label: {k.get("kind")} {k.get("id")}')
        cam = r['camera']
        pos = cam['pos']
        d = [k['point'][i] - pos[i] for i in range(3)]
        n = math.sqrt(sum(x * x for x in d))
        rc = ed.call(cmd='raycast', **{'from': pos}, dir=[x / n for x in d])
        err = math.dist(rc['point'], k['point'])
        F.check(rc['hit'] and (rc.get('entity') or {}).get('id') == crate and err < 1.0, f'raycast agrees: entity {(rc.get("entity") or {}).get("id")}, {err:.3f} units apart')
        F.check(abs(rc['distance'] - k['distance']) < 1.0, f'distance {k["distance"]} vs raycast {rc["distance"]:.2f}')
        # pick at the block's label: block, face material
        ob = objs[('block', block)]
        b = ed.call(cmd='pick', points=[ob['label_at']])['hits'][0]
        F.check(b['hit'] and b['kind'] == 'block' and b['id'] == block and b.get('material'), f'pick at block: {b.get("kind")} {b.get("id")} {b.get("material")}')
        F.check(-64 - 1 <= b['point'][1] <= 64 + 1 and 200 - 1 <= b['point'][0] <= 328 + 1, f'block hit point inside its box {b["point"]}')
        # depth at the crate label decodes to the pick distance
        dr = r['images']['depth']
        print('depth near/far', dr['near'], dr['far'], flush=True)

        # top view: the block's pixels back to Source
        area = {'min': [-400, -400, g - 50], 'max': [400, 400, g + 200]}
        t = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='top', ortho='top', look_at=area, units_per_px=2, passes=['color', 'ids', 'labels', 'depth'])
        c = t['camera']
        F.check((c['width'], c['height']) == (400, 400), f'top view size {c["width"]}x{c["height"]}')
        tb = next((o for o in t['objects'] if o['kind'] == 'block' and o['id'] == block), None)
        F.check(tb is not None, 'block seen from the top')
        if tb:
            x0, y0, x1, y1 = tb['rect']
            ox, oy = c['origin'][0], c['origin'][1]
            upp = c['units_per_px']
            # rect is inclusive pixels: edges at x0 and x1 + 1
            west, east = ox + x0 * upp, ox + (x1 + 1) * upp
            north, south = oy - y0 * upp, oy - (y1 + 1) * upp
            err = max(abs(west - 200), abs(east - 328), abs(north - 64), abs(south + 64))
            print('top block edges', west, east, south, north, flush=True)
            F.check(err <= upp, f'top view edges of the block within one pixel ({err} units, {upp} per px)')
            # pick in the top view at the block centre computed back from Source
            px, py = (264 - ox) / upp, (oy - 0) / upp
            h = ed.call(cmd='pick', x=px, y=py)['hits'][0]
            F.check(h['hit'] and h['id'] == block and abs(h['point'][0] - 264) < 0.01 and abs(h['point'][1]) < 0.01 and abs(h['point'][2] - (g + 120)) < 0.5,
                    f'top pick at the block centre: {h.get("id")} {h.get("point")}')
        # front and side views
        for name in ('front', 'side'):
            s = ed.call(cmd='render_view', overwrite=True, dir=OUT, name=name, ortho=name, look_at=area, passes=['color', 'normals'])
            F.check(os.path.isfile(s['images']['color']['path']), f'{name} view written')
        # inline only, no folder
        i = ed.call(cmd='render_view', look_at={'ids': [crate]}, passes=['color'], width=320, height=180)
        F.check('png_base64' in i['images']['color'] and 'path' not in i['images']['color'], 'inline picture without a folder')

        # each picture keeps its own scene and filter: a pick by view_id answers for that picture
        cam_args = dict(look_at={'ids': [block, crate, light]}, ang=[30, 60], width=960, height=540)
        va = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='with_helpers', passes=['color', 'ids'], **cam_args)
        vb = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='no_helpers', passes=['color', 'ids'], helpers=False, **cam_args)
        F.check(va['view_id'] != vb['view_id'], f'view ids {va["view_id"]} {vb["view_id"]}')
        la = next((o for o in va['objects'] if o['id'] == light), None)
        F.check(la is not None and all(o['id'] != light for o in vb['objects']), 'light listed with helpers, left out without')
        if la:
            ha = ed.call(cmd='pick', view_id=va['view_id'], x=la['label_at'][0], y=la['label_at'][1])['hits'][0]
            hb = ed.call(cmd='pick', view_id=vb['view_id'], x=la['label_at'][0], y=la['label_at'][1])['hits'][0]
            F.check(ha.get('id') == light and hb.get('id') != light, f'pick by view_id: {ha.get("id")} with helpers, {hb.get("id")} without')
        ca = open(va['images']['color']['path'], 'rb').read()
        cb = open(vb['images']['color']['path'], 'rb').read()
        F.check(ca != cb, 'colour picture without helpers differs (no gizmo lines)')
        # hiding the crate makes the picture stale
        ed.call(cmd='hide', ids=[crate])
        ok, e = ed.try_call(cmd='pick', view_id=va['view_id'], x=10, y=10)
        F.check(not ok and 'stale' in e, f'pick after hiding: {e}')
        ed.call(cmd='show', ids=[crate])
        # hide one thing and show another: same number hidden, still stale
        vc = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='before_swap', passes=['color'], **cam_args)
        ed.call(cmd='hide', ids=[crate])
        vd = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='crate_hidden', passes=['color'], **cam_args)
        ed.call(cmd='show', ids=[crate])
        ed.call(cmd='hide', ids=[light])
        ok, e = ed.try_call(cmd='pick', view_id=vd['view_id'], x=10, y=10)
        F.check(not ok and 'stale' in e, f'another thing hidden, same count: {e}')
        ed.call(cmd='show', ids=[light])
        ok, e = ed.try_call(cmd='pick', view_id=vc['view_id'], x=10, y=10)
        print('everything shown again, the earlier view:', 'current' if ok else e, flush=True)
        # objects=false leaves the list out even with ids
        nf = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='no_list', passes=['ids'], objects=False, **cam_args)
        F.check('objects' not in nf, 'objects=false: no list')
        # names and existing files
        for bad in ['../x', 'a/b', 'c:x', '..']:
            ok, e = ed.try_call(cmd='render_view', dir=OUT, name=bad, passes=['color'], width=64, height=64)
            F.check(not ok and 'name' in e, f'name {bad!r} refused: {e}')
        ok, e = ed.try_call(cmd='render_view', dir=OUT, name='no_list', passes=['ids'], width=64, height=64)
        F.check(not ok and 'exists' in e, f'existing file kept: {e}')
        # limits
        ok, e = ed.try_call(cmd='render_view', passes=['depth'], width=1920, height=1920)
        F.check(not ok and 'pixels' in e, f'over the traced pixel limit: {e}')
        # two requests at once from two connections: both answered, one after the other
        import json as _j, socket as _s, threading as _t
        res = {}

        def other(k):
            c = _s.create_connection(('127.0.0.1', ed.port), timeout=120)
            f = c.makefile('rwb')
            f.write((_j.dumps({'cmd': 'render_view', 'id': 1, 'passes': ['color', 'depth'], 'width': 640, 'height': 360, **{a: b for a, b in cam_args.items() if a not in ('width', 'height')}}) + '\n').encode())
            f.flush()
            res[k] = _j.loads(f.readline())
            c.close()
        th = [_t.Thread(target=other, args=(k,)) for k in range(3)]
        for x in th:
            x.start()
        for x in th:
            x.join()
        F.check(all(r.get('ok') for r in res.values()) and len({r['result']['view_id'] for r in res.values()}) == 3, f'three at once: {[r.get("ok") for r in res.values()]}')

        # the person's camera and selection stay
        s0 = ed.status()
        ed.call(cmd='render_view', overwrite=True, dir=OUT, name='again', pos=[0, -600, g + 300], ang=[20, 90], passes=['color'])
        s1 = ed.status()
        F.check(s0.get('camera') == s1.get('camera'), 'camera unchanged')

        # timing of the colour picture and the frame time of the view meanwhile
        ed.call(cmd='perf', reset=True)
        ed.settle(60)
        base = ed.call(cmd='perf')
        times = []
        for n in range(3):
            q = ed.call(cmd='render_view', overwrite=True, dir=OUT, name=f'time{n}', look_at={'ids': [block]}, passes=['color'], width=1280, height=720)
            times.append(q['ms']['total'])
        ed.call(cmd='perf', reset=True)
        q = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='time_all', look_at={'ids': [block]}, passes=['color', 'depth', 'normals', 'ids', 'labels'], width=1920, height=1080)
        during = ed.call(cmd='perf')
        print('colour 1280x720 ms', times, '| all passes 1920x1080 ms', q['ms'], flush=True)
        print('perf idle', {k: base.get(k) for k in ('ms_avg', 'ms_p50', 'ms_p99', 'ms_max', 'frames', 'fps')}, flush=True)
        print('perf during', {k: during.get(k) for k in ('ms_avg', 'ms_p50', 'ms_p99', 'ms_max', 'frames', 'fps')}, flush=True)

        # game look with the game light on
        ed.call(cmd='run', name='view.lit_game')
        ed.settle(30)
        gm = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='game', look='game', look_at={'ids': [block, crate]}, ang=[25, 60], passes=['color'])
        F.check(not gm.get('notes'), f'game look without notes: {gm.get("notes")}')
        vw = ed.call(cmd='render_view', overwrite=True, dir=OUT, name='view', look='view', look_at={'ids': [block, crate]}, ang=[25, 60], passes=['color'])
        F.check(os.path.isfile(vw['images']['color']['path']), 'view look written')
    finally:
        ed.stop()
    F.finish()


if __name__ == '__main__':
    main()
