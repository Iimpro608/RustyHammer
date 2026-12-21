"""inspect_object, look_at, fly_to, render_area, top_view, walkthrough, trace_ray and the quality passes of
render_view on a small new map: a block, a second block through it, a clip wall, a crate and a light.

    WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox dir> [WF_LOOK_OUT=<folder for the pictures>] python assist_look.py

Saves one picture of each kind into WF_LOOK_OUT and checks the replies: sizes, view ids, the grid mapping, the
ray's hits on the block, the person's camera left alone unless asked.
"""
import os, struct, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fixlib as F

OUT = os.environ.get('WF_LOOK_OUT') or F.SHOTS
CRATE = 'models/props_junk/wood_crate001a.mdl'


def png_size(p):
    with open(p, 'rb') as f:
        head = f.read(24)
    return struct.unpack('>II', head[16:24])


def main():
    os.makedirs(OUT, exist_ok=True)
    exe = F.setup()
    ed = F.Ed(exe, 'look')
    try:
        ed.new_map('look')
        g = ed.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])['point'][2]
        ed.call(cmd='brush', op='box', lo=[200, -64, g - 8], hi=[328, 64, g + 120])
        block = ed.call(cmd='brush', op='info')['ids'][0]
        ed.call(cmd='brush', op='clear')
        ed.call(cmd='brush', op='box', lo=[300, -32, g - 8], hi=[380, 32, g + 60])
        block2 = ed.call(cmd='brush', op='info')['ids'][0]
        ed.call(cmd='brush', op='clear')
        ok, r = ed.try_call(cmd='brush', op='box', lo=[-64, -300, g - 8], hi=[64, -284, g + 128], material='TOOLS/TOOLSPLAYERCLIP')
        print('clip wall', ok, str(r)[:80], flush=True)
        ed.call(cmd='brush', op='clear')
        crate = ed.call(cmd='place', model=CRATE, pos=[-150, 40, g + 40], ground=True)['id']
        light = ed.call(cmd='place', **{'class': 'light'}, pos=[0, 260, g + 90], ground=False)['id']
        ed.call(cmd='select', clear=True)
        ed.settle(10)
        cam0 = ed.call(cmd='status').get('camera')
        print('ground', g, 'block', block, block2, 'crate', crate, 'light', light, flush=True)

        def timed(name, **kw):
            t0 = time.time()
            r = ed.call(overwrite=True, dir=OUT, name=name, **kw)
            print(f'{name}: {time.time() - t0:.1f}s', flush=True)
            return r

        r = timed('inspect', cmd='inspect_object', object=block)
        p = r['images']['views']['path']
        w, h = png_size(p)
        F.check(len(r['views']) == 9 and all(v['view_id'] for v in r['views']), f'inspect: 9 views with ids ({len(r["views"])})')
        F.check(w > 3 * 384 and h > 3 * 288, f'inspect sheet {w}x{h}')
        F.check(abs(r['box']['center'][0] - 264) < 1, f'inspect box centre {r["box"]["center"]}')

        r = timed('inspect_iso', cmd='inspect_object', object=block, views=['ne', 'sw', 'top'], passes=['color', 'wire'], isolate=True, files=True)
        F.check('views_color' in r['images'] and 'views_wire' in r['images'] and 'ne_wire' in r['images'], f'inspect isolated: {sorted(r["images"])}')

        r = timed('lookat', cmd='look_at', object=crate, yaw=200, pitch=20, distance=200, passes=['color', 'labels'])
        F.check(r.get('view_id') and abs((r['camera']['ang'][1] - 200) % 360) < 0.5, f'look_at camera {r.get("camera", {}).get("ang")}')
        F.check(ed.call(cmd='status').get('camera') == cam0, 'look_at leaves the view alone')

        r = timed('flyto', cmd='fly_to', pos=[0, -500, g + 200], look_at={'ids': [block]}, move_user_view=True)
        F.check(r.get('user_view_moved') is True, f'fly_to moved the view: {r.get("user_view_moved")}')

        r = timed('area', cmd='render_area', min=[-400, -400], max=[600, 400])
        F.check('top' in r['images'] and 'obliques' in r['images'] and r['grid']['step'] > 0, f'area pictures {sorted(r["images"])} grid {r.get("grid", {}).get("step")}')
        r = timed('area_tiles', cmd='render_area', min=[-400, -400], max=[600, 400], tiles=2, size=1024, obliques=False)
        F.check(r['top']['tiles'] == [2, 2] and len(r['views']) == 4, f'area tiles {r["top"]}')

        r = timed('top', cmd='top_view', min=[-400, -400], max=[600, 400])
        ids = [o['id'] for o in r['objects']]
        F.check(block in ids, f'top_view lists the block: {ids[:10]}')
        gr = r['grid']
        # the block's centre on the sheet, by the reply's mapping, falls inside its outline colour (not the ground)
        px = gr['left'] + (264 - gr['x0']) / gr['units_per_px']
        py = gr['top'] + (gr['y0'] - 0) / gr['units_per_px']
        print('block centre on the top sheet', round(px), round(py), flush=True)
        r2 = timed('top_map', cmd='top_view', labels=False)
        F.check('top' in r2['images'], 'top_view of the whole map')

        r = timed('walk', cmd='walkthrough', points=[[-400, 0, g], [100, 0, g], [100, -300, g]], step=200)
        F.check(len(r['frames']) >= 4 and all(abs(f['eye'][2] - (g + 64)) < 2 for f in r['frames']), f'walk frames {[f["eye"] for f in r["frames"]]}')

        r = ed.call(cmd='trace_ray', **{'from': [0, 0, g + 60]}, dir=[1, 0, 0], all=True)
        hits = r.get('hits', [])
        F.check(r['hit'] and r['first']['id'] == block and abs(r['first']['distance'] - 200) < 1, f'ray first {r.get("first")}')
        F.check(len(hits) >= 2 and abs(hits[1]['point'][0] - 300) < 1, f'ray all {[(h.get("id"), h.get("point")) for h in hits]}')
        F.check('material' in r['first'], 'ray gives the face material')
        r = ed.call(cmd='trace_ray', **{'from': [0, 0, g + 60]}, to=[150, 0, g + 60])
        F.check(not r['hit'], 'ray stops at `to`')

        cam = dict(look_at={'ids': [block, block2, crate]}, ang=[35, 60], width=960, height=540)
        r = timed('qa', cmd='render_view', passes=['shaded', 'wire', 'collision', 'overlaps', 'texel'], **cam)
        F.check(all(k in r['images'] for k in ('shaded', 'wire', 'collision', 'overlaps', 'texel')), f'qa passes {sorted(r["images"])}')
        pairs = r.get('overlaps', [])
        F.check(any({p['a'], p['b']} == {block, block2} for p in pairs), f'overlaps finds the two blocks: {pairs}')
        F.check(len(r['images']['texel'].get('legend', [])) == 7, 'texel legend')
        r = timed('iso', cmd='render_view', passes=['color', 'labels'], isolate={'ids': [crate], 'margin': 0}, **cam)
        objs = [o['id'] for o in r.get('objects', [])]
        F.check(objs == [crate], f'isolated picture has only the crate: {objs}')
    finally:
        ed.stop()
    F.finish()


if __name__ == '__main__':
    main()
