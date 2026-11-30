"""«Мир»: the atmosphere panel on a sandbox copy of Widows Field, driven by real input.

Opens the «Мир» tab of the right panel from the «Свет» row, reads what the map has, then by mouse: a
weather preset, the moon dragged on the sky dome, the fog's far edge dragged, the far view fogged like
the map, the moon disc made larger and its glow wider, a colour table added, another sky picked, «Весь
мир» there and back. Each
change must land in the entity (or world) keys, show in the 3D view's light at once, be one undo step,
and undo all the way back to the file byte for byte. The save goes through edits.py into a sandbox owner
edits file; owner_edits.apply_text must replay it onto the generator base, and the saved map must open
again with the same atmosphere. Run at UI scale 1.0 and 1.5 (argument), window shots under sbworld/shots.
usage: world_panel.py [scale]"""
import json, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from worldlib import *

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'wp{int(scale * 10)}'
fresh_sandbox()
install_copy()
orig_text = open(EDIT, encoding='utf-8').read()
orig_bytes = open(EDIT, 'rb').read()

ed = Ed(tag, EDIT, scale)
try:
    ed.wait_loaded()
    time.sleep(1)
    info0 = ed.world(op='info')
    check(info0['sky'] == 'widowsfield_overcast', f'sky read from worldspawn: {info0["sky"]}')
    present = {p['code']: p['present'] for p in info0['parts']}
    check(present['moon'] and present['fog'] and present['disc'] and present['shadow'] and present['sky3d'], f'moon, fog, disc, shadows, 3D sky found: {present}')
    check(not present['tint'], 'color_correction reported missing')
    check(part(info0, 'sound')['count'] > 100, f'soundscapes counted: {part(info0, "sound")["count"]}')
    check(not info0['open'], 'panel closed at start')

    # open it the way the owner does: key 4 opens «Свет», then the «Мир» tile
    ed.key('4')
    check(ed.rect('tool:Мир') is not None, 'the «Мир» tile is in the «Свет» row')
    ed.world_tile()
    info = ed.world(op='info')
    rs = ed.rects()
    check(info['open'] and rs.get('world:window') is not None and rs.get('tab:world') is not None, 'the tile opens the «Мир» tab of the right panel')
    st = ed.call(cmd='status')
    check(bool(st['env'].get('fog')), f'opening the panel brings night and fog into the view: {st["env"].get("fog")}')
    win = rs['world:window']
    row = next((r for n, r in rs.items() if n.startswith('group:row:')), None)
    check(win[0] > rs['strip'][2] and row is not None and win[0] > row[2], f'the tab is to the right of the tool strip and the light row: {win} / {rs["strip"]} / {row}')
    for name in ('world:preset:moon_night', 'world:preset:storm', 'world:dome', 'world:moon_bright'):
        check(rs.get(name) is not None and rs[name][1] >= win[1] - 1 and rs[name][3] <= win[3] + 1, f'{name} is in sight without scrolling: {rs.get(name)} in {win}')
    ed.shot('open')
    # the tile once more goes back to «Свойства», and once more to «Мир»
    ed.world_tile(frames=8)
    check(not ed.world(op='info')['open'] and ed.rect('world:window') is None, 'the tile again goes back to «Свойства»')
    ed.click('tab:world', frames=8)
    check(ed.world(op='info')['open'], 'the «Мир» tab opens by its own button')

    # Esc: first the open sky list, then the tab itself
    ed.click('world:sky_pick', frames=8)
    check(ed.rect('world:sky_pick') is not None and any(n.startswith('world:sky:') for n in ed.rects()), 'the sky list is open')
    ed.key('Escape', frames=8)
    check(ed.world(op='info')['open'] and not any(n.startswith('world:sky:') for n in ed.rects()), 'Esc closes the sky list, the tab stays')
    ed.key('Escape', frames=8)
    check(not ed.world(op='info')['open'] and ed.rect('world:window') is None, 'the next Esc closes «Мир»')
    ed.click('tab:world', frames=8)

    # what the game draws beyond the world, now drawn in the window too
    sh = ed.world(op='info')['shown']
    room = sh.get('room') or {}
    check(room.get('scale') == 16.0 and sh.get('room_meshes', 0) >= 2, f'the 3D sky room is found and drawn at scale 16: {room} / {sh.get("room_meshes")} meshes')
    check(sh.get('camera') is not None and sh.get('sky_on_camera'), f'the 3D sky has its own camera with the 2D sky behind it: {sh.get("camera")}')
    d = sh.get('disc') or {}
    check(d.get('core', {}).get('material') == 'widowsfield/sky/moon' and d['core'].get('texture') and d.get('glow', {}).get('texture'), f'the moon disc and its glow have their pictures: {d.get("core")} / {d.get("glow")}')
    h0, b0 = info0['moon']['height'], info0['moon']['bearing']
    ed.call(cmd='camera', pos=[-11264, -4608, 200], ang=[-h0, b0])
    ed.settle(12)
    d = ed.world(op='info')['shown']['disc']
    check(d['looking_at'] > 0.99 and d['glow']['alpha'] > 0.7, f'looking at the moon: the disc straight ahead, the glow full: {d["looking_at"]:.3f} / {d["glow"]["alpha"]}')
    ed.shot('moon_disc')
    # the sky itself, straight up over the open field: the clouds of the far view add onto the 2D sky
    # (its up face averages about 17 25 35); additive drawn as opaque covered it with near black
    from PIL import Image
    import numpy as np
    ed.call(cmd='camera', pos=[-11264, -4608, 900], ang=[-85, 90])
    ed.settle(12)
    v = ed.rect('view') or [78 * scale, 38 * scale, 1228, 873]
    a = np.asarray(Image.open(ed.shot('sky_up')).convert('RGB')).astype(float)
    a = a[int(v[1]):int(v[3]), int(v[0]):int(v[2])]
    h, w, _ = a.shape
    # the lower part of the view: the light bar and the startup notice lie over the top at 1.5
    a = a[int(h * 0.65):int(h * 0.95), int(w * 0.1):int(w * 0.6)]
    m, sd = a.mean((0, 1)), a[..., 2].std()
    # the flat night preview dims the 2D sky: with the clouds blue is near 19 here, covered near 3-8
    check(m[2] >= 12 and sd >= 1.5, f'the sky overhead is the sky with clouds, not black: mean {m.round(1).tolist()}, spread {sd:.1f}')

    # preset tile
    ed.click('world:preset:storm', frames=10)
    info = ed.world(op='info')
    le, fog = keys(info, 'moon'), keys(info, 'fog')
    check(le.get('_light') == '125 135 150 150' and fog.get('fogcolor') == '58 64 72', f'«Гроза» sets moon and fog: {le.get("_light")} / {fog.get("fogcolor")}')
    check(info['sky'] == 'widowsfield_overcast', f'the map keeps its own sky under a tile: {info["sky"]}')
    st = ed.call(cmd='status')
    check(st['env'].get('fog', {}).get('color') == [58, 64, 72], f'the 3D view fog follows at once: {st["env"].get("fog")}')
    check(st['env'].get('moon') == [125, 135, 150, 150], f'the 3D view moon follows at once: {st["env"].get("moon")}')
    ed.shot('preset_storm')
    ed.key('z', ctrl=True)
    info = ed.world(op='info')
    check(keys(info, 'moon') == keys(info0, 'moon') and keys(info, 'fog') == keys(info0, 'fog') and keys(info, 'disc') == keys(info0, 'disc'), 'one Ctrl+Z takes the whole preset back')
    ed.key('y', ctrl=True)
    check(keys(ed.world(op='info'), 'fog').get('fogcolor') == '58 64 72', 'Ctrl+Y brings it again')
    ed.key('z', ctrl=True)

    # the moon on the sky dome
    h0, b0 = info0['moon']['height'], info0['moon']['bearing']
    r = ed.reveal('world:dome')
    cx, cy = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    rad = (r[2] - r[0]) / 2 - 12 * scale
    # from the middle towards the east rim: low in the east
    ed.drag((cx, cy), (cx + rad * 0.8, cy), steps=10)
    info = ed.world(op='info')
    h1, b1 = info['moon']['height'], info['moon']['bearing']
    check(abs(b1 - 0) < 6 or abs(b1 - 360) < 6, f'moon dragged to the east: bearing {b1:.1f}')
    check(10 < h1 < 30, f'moon dragged low: height {h1:.1f}')
    le, sun, sh = keys(info, 'moon'), keys(info, 'disc'), keys(info, 'shadow')
    yaw = float(le['angles'].split()[1])
    check(abs(float(sun['angles'].split()[1]) - yaw) < 0.01 and abs(float(sh['angles'].split()[1]) - yaw) < 0.01, f'disc and shadows turned with the light: {le["angles"]} / {sun["angles"]} / {sh["angles"]}')
    check(abs(float(le['pitch']) + h1) < 0.2 and abs(float(sh['angles'].split()[0]) - h1) < 0.2, f'heights agree: pitch {le["pitch"]}, shadow {sh["angles"]}')
    st = ed.call(cmd='status')
    d = st['env'].get('moon_dir_source')
    check(d is not None and d[0] > 0.8, f'the 3D view moon now shines from the east: {d}')
    ed.shot('moon_east')
    ed.key('z', ctrl=True)
    info = ed.world(op='info')
    check(keys(info, 'moon') == keys(info0, 'moon') and keys(info, 'shadow') == keys(info0, 'shadow'), 'the whole drag is one undo step')

    # fog far edge, dragged to the left end
    r = ed.reveal('world:fog_end')
    y = (r[1] + r[3]) / 2
    ed.drag((r[0] + (r[2] - r[0]) * 0.6, y), (r[0] + 4, y), steps=8)
    info = ed.world(op='info')
    e1 = float(keys(info, 'fog')['fogend'])
    check(e1 < float(keys(info0, 'fog')['fogend']) * 0.6, f'fog drawn in close: fogend {e1}')
    st = ed.call(cmd='status')
    check(abs(st['env'].get('fog', {}).get('end', 0) - e1) < 1, f'the 3D view fog end follows: {st["env"].get("fog")}')
    ed.shot('fog_close')
    ed.key('z', ctrl=True)
    check(keys(ed.world(op='info'), 'fog') == keys(info0, 'fog'), 'the fog drag is one undo step')

    # the far view fogged like the map
    sk0 = keys(info0, 'sky3d')
    ed.click('world:sky_fog', frames=10)
    info = ed.world(op='info')
    sk, fg = keys(info, 'sky3d'), keys(info, 'fog')
    sc = float(sk0.get('scale', '16'))
    check(sk.get('fogenable') == '1' and sk.get('fogcolor') == fg.get('fogcolor'), f'«туман и за горизонтом» sets the far view fog: {sk.get("fogenable")} {sk.get("fogcolor")}')
    check(abs(float(sk['fogend']) - round(float(fg['fogend']) / sc)) < 1 and abs(float(sk['fogstart']) - round(float(fg['fogstart']) / sc)) < 1, f'its distances are the map fog over the far view scale {sc}: {sk.get("fogstart")}..{sk.get("fogend")}')
    ed.settle(10)
    sh = ed.world(op='info')['shown']
    check(sh.get('camera_fog') and (sh.get('room') or {}).get('fog'), f'and the 3D sky in the window is fogged at once: {sh.get("camera_fog")} {(sh.get("room") or {}).get("fog")}')
    ed.shot('sky_fog')
    ed.key('z', ctrl=True)
    check(keys(ed.world(op='info'), 'sky3d') == sk0, 'the far view fog is one undo step')

    # the moon disc larger, its glow wider
    d0 = keys(info0, 'disc')
    r = ed.reveal('world:disc_size')
    y = (r[1] + r[3]) / 2
    ed.drag((r[0] + (r[2] - r[0]) * 0.25, y), (r[0] + (r[2] - r[0]) * 0.7, y), steps=8)
    r = ed.reveal('world:disc_glow')
    y = (r[1] + r[3]) / 2
    ed.drag((r[0] + (r[2] - r[0]) * 0.1, y), (r[0] + (r[2] - r[0]) * 0.6, y), steps=8)
    d1 = keys(ed.world(op='info'), 'disc')
    check(float(d1['size']) > float(d0.get('size', '0')) and float(d1['overlaysize']) > float(d0.get('overlaysize', '0')), f'disc size and glow grew: {d0.get("size")}/{d0.get("overlaysize")} -> {d1["size"]}/{d1["overlaysize"]}')
    ed.shot('disc')
    ed.key('z', ctrl=True)
    ed.key('z', ctrl=True)
    check(keys(ed.world(op='info'), 'disc') == d0, 'two undo steps take both drags back')

    # a colour table for the whole picture
    ed.click('world:lut_pick', frames=10)
    ed.reveal('world:lut_none')
    ed.shot('lut_pick')
    lut = next((n for n in ed.rects() if n.startswith('world:lut:')), None)
    check(lut is not None or ed.rect('world:lut_none') is not None, f'colour tables listed, or plainly said there are none: {lut}')
    if lut:
        ed.click(lut, frames=10)
        info = ed.world(op='info')
        t = part(info, 'tint')
        check(t['present'] and keys(info, 'tint').get('filename', '').endswith(lut.split(':', 2)[2] + '.raw'), f'«Цветокоррекция» added with the table: {keys(info, "tint").get("filename")}')
        check(t['in_game'] == 'в окне не видно, в игре — сразу', f'and it says the window does not show it: {t["in_game"]}')
        ed.shot('tint')
        ed.key('z', ctrl=True)
        check(not part(ed.world(op='info'), 'tint')['present'], 'the colour table is one undo step')
    ed.click('world:lut_pick', frames=6)

    # another sky from the pictures
    ed.click('world:sky_pick', frames=10)
    skies = ed.world(op='skies')
    other = 'widowsfield_night' if 'widowsfield_night' in skies else next((s for s in skies if s != 'widowsfield_overcast'), None)
    check(other is not None, f'skies of the game content listed: {len(skies)}')
    for _ in range(40):
        ed.settle(4)
        if ed.reveal(f'world:sky:{other}'):
            break
    ed.shot('sky_pick')
    if other:
        ed.click(f'world:sky:{other}', frames=12)
        info = ed.world(op='info')
        check(info['sky'] == other, f'sky changed to {other}: {info["sky"]}')
        st = ed.call(cmd='status')
        check(st['env'].get('sky') is True, f'the new sky is drawn: {st["env"].get("sky")}')
        ed.shot('sky_new')
        ed.key('z', ctrl=True)
        check(ed.world(op='info')['sky'] == 'widowsfield_overcast', 'the sky change is one undo step')

    # «Весь мир» and back
    cam0 = ed.call(cmd='camera')
    ed.click('world:overview', frames=10)
    cam1 = ed.call(cmd='camera')
    st = ed.call(cmd='status')
    check(cam1['pos'][2] > cam0['pos'][2] + 3000, f'«Весь мир» flies up: {cam0["pos"]} -> {cam1["pos"]}')
    check(not st['env'].get('fog'), f'fog off over the whole map: {st["env"].get("fog")}')
    ed.shot('whole_world')
    ed.click('world:overview', frames=10)
    cam2 = ed.call(cmd='camera')
    st = ed.call(cmd='status')
    check(all(abs(a - b) < 1 for a, b in zip(cam2['pos'], cam0['pos'])), f'and back to the same place: {cam2["pos"]}')
    check(bool(st['env'].get('fog')), 'fog back after it')

    # everything undone: the file comes out byte for byte
    check(saved_bytes(ed, 'undone.vmf') == orig_bytes, 'after undoing every change the map saves byte for byte as it was')

    # final edits to keep: a preset, the moon moved, another sky, then Ctrl+S (records through edits.py)
    ed.click('world:preset:misty_morning', frames=10)
    ed.shot('misty')
    check(keys(ed.world(op='info'), 'fog').get('fogcolor') == '150 155 160', f'the last preset click took: {ed.rect("world:preset:misty_morning")}')
    r = ed.reveal('world:dome')
    cx, cy = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    ed.drag((cx, cy), (cx, cy - rad * 0.5), steps=8)
    if other:
        ed.click(f'world:sky:{other}', frames=12)
    ed.click('world:sky_fog', frames=10)
    if lut:
        ed.click('world:lut_pick', frames=8)
        ed.click(lut, frames=10)
    want = ed.world(op='info')
    ed.key('s', ctrl=True, frames=30)
    for _ in range(120):
        if os.path.exists(W + '/owner_edits.json') and not ed.call(cmd='status').get('unsaved'):
            break
        time.sleep(0.5)
    time.sleep(2)
    ed.shot('saved')
finally:
    ed.stop()

saved = open(EDIT, encoding='utf-8').read()
check(f'"skyname" "{want["sky"]}"' in saved, f'saved file has the new sky {want["sky"]}')
check('"_light" "220 210 190 260"' in saved and '"fogcolor" "150 155 160"' in saved, 'saved file has the preset keys')
data = json.load(open(W + '/owner_edits.json', encoding='utf-8'))
ops = {}
for x in data['edits']:
    ops[x['op']] = ops.get(x['op'], 0) + 1
check(ops.get('change', 0) >= 4, f'edits.py recorded the atmosphere entities as changes: {ops}')

sys.path[:0] = [GEN, TOOLS]
import owner_edits as OE
base = open(W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
out, rep = OE.apply_text(base, data['edits'])
check(not rep.get('stale'), f'nothing stale on replay: {rep.get("stale")}')


def atmos(text):
    got = {}
    for name, raw in OE.split_top(text):
        if name == 'world':
            got['sky'] = OE.parse_entity(raw).get('skyname')
        elif name == 'entity':
            e = OE.parse_entity(raw)
            c = e.get('classname')
            if c in ('light_environment', 'env_fog_controller', 'env_sun', 'shadow_control', 'sky_camera', 'color_correction'):
                got[c] = sorted((a, b) for a, b in e.kv if a not in ('id', OE.MARK))
    return got


a, b = atmos(out), atmos(saved)
for k in ('light_environment', 'env_fog_controller', 'env_sun', 'shadow_control', 'sky_camera') + (('color_correction',) if lut else ()):
    check(a.get(k) is not None and a.get(k) == b.get(k), f'replay gives the saved {k}')
check(a.get('sky') == b.get('sky'), f'replay gives the saved sky: {a.get("sky")} vs {b.get("sky")}')
if a != b:
    # kept for a look when the replay differs; a pass leaves no extra copy of the map
    open(W + '/maps/world_replay.vmf', 'w', encoding='utf-8', newline='\n').write(out)

# the generator's own hook (run.py calls owner_edits.apply after each rebuild), through its command line
# on a copy of the generator output: the sky and the weather outlive a rebuild
import subprocess
REB = W + '/maps/world_rebuild.vmf'
r = subprocess.run([sys.executable, GEN + '/owner_edits.py', W + '/base/rp_widowsfield_a1.gen.vmf', '--edits', W + '/owner_edits.json', '--out', REB],
                   capture_output=True, text=True, encoding='utf-8', env=env())
check(r.returncode == 0 and os.path.exists(REB), f'owner_edits.py replays onto a rebuilt map: {r.returncode} {(r.stderr or r.stdout).strip()[-200:]}')
if os.path.exists(REB):
    c = atmos(open(REB, encoding='utf-8').read())
    check(c.get('sky') == want['sky'] and all(c.get(k) == b.get(k) for k in ('light_environment', 'env_fog_controller', 'env_sun', 'sky_camera')), f'after the rebuild: sky {c.get("sky")}, moon, fog, disc and far fog as saved')
    os.remove(REB)

# the saved map opens again with the same atmosphere
ed = Ed(tag + 'b', EDIT, scale)
try:
    ed.wait_loaded()
    again = ed.world(op='info')
    check(again['sky'] == want['sky'] and all(keys(again, c) == keys(want, c) for c in ('moon', 'fog', 'disc', 'shadow', 'sky3d', 'tint')), 'reopened map has the same sky, moon, fog, disc and shadows')
finally:
    ed.stop()
done()
