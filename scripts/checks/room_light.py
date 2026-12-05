"""Light in a closed room, through real input. A room pulled with «Комната» on a new map, no lamp inside:
- the fast «Как в игре» view shows no lit band along the walls under the ceiling (the band is measured on the frame
  against the middle of the same wall);
- the editor finds no slit in it, and a build with the game's own vbsp, vvis and vrad leaves every face inside black;
- a ceiling laid by hand a little over the wall tops is a slit: «Проверка карты» and the build window say «Щель: свет
  пройдёт», the row shows the slab, «Прижать» on its card closes it in one undo step, and the build is black inside
  again (with the slit open the same build lets the sky in, measured too).

usage: room_light.py   env RL_SB (sandbox), RL_EXE (editor), RL_SCALE (UI scale), RL_FULL=1 («Полный»),
       RL_BUILD=0 (no builds), RL_NOGAP=1 (only the room: for a build without the slit finder), WF_CHECK_PORTS"""
import json, os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
os.environ['WF_NM_SB'] = os.environ.get('RL_SB') or os.environ.get('WF_NM_SB') or os.path.join(os.environ.get('TEMP', '.'), 'room_light')
import nmlib
import roomlight
from nmlib import Ed, check, finish

scale = float(os.environ.get('RL_SCALE') or 1)
full = os.environ.get('RL_FULL') == '1'
builds = os.environ.get('RL_BUILD', '1') != '0'
nogap = os.environ.get('RL_NOGAP') == '1'
tag = f'rl{int(scale * 100)}{"f" if full else "s"}'
if os.environ.get('RL_EXE'):
    nmlib.install_copy(os.environ['RL_EXE'])
os.makedirs(nmlib.SHOTS, exist_ok=True)
if os.path.exists(nmlib.W + '/settings.json'):
    os.remove(nmlib.W + '/settings.json')
env = {'WF_TOOLSPP': 'none', 'WF_LIGHT_MODE': 'fast'}
if scale != 1:
    env['WF_SCALE'] = str(scale)
e = Ed(tag, extra_env=env, size='1280x800')
# light a build may let through: luxel brightness on 0..255
DARK = 2.0


def info():
    return e.call(cmd='house', op='info')


def ready_rows():
    return e.call(cmd='ready', op='scan').get('rows') or []


def ctrl_s():
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s.get('busy') and not s.get('unsaved'):
            return
        time.sleep(0.3)


def build(what):
    """Saves and builds by clicks, the game's compilers; the BSP path."""
    ctrl_s()
    e.key('Escape')
    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 1500:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    out = (job.get('finished') or {}).get('out') or ''
    check(job.get('exit') == 0 and os.path.exists(out), f'{what}: the build went through ({job.get("exit")}, {job.get("error")})')
    tools = (job.get('finished') or {}).get('tools') or job.get('tools')
    if tools:
        print('   compilers:', tools)
    return out


def inside_light(out, box, skip_above=None):
    s = roomlight.summary(out, *box, skip_above=skip_above)
    print('   inside:', json.dumps(s))
    rows = roomlight.faces_in(out, *box, skip_above=skip_above).get('ldr') or []
    for f in sorted(rows, key=lambda f: -f['max'])[:6]:
        lo = [round(min(p[k] for p in f['verts']), 1) for k in range(3)]
        hi = [round(max(p[k] for p in f['verts']), 1) for k in range(3)]
        print(f'     face {lo} .. {hi}: max {f["max"]:.1f} mean {f["mean"]:.1f}')
    # luxel by luxel, with the walls' row over the ceiling's underside that the game blends into the wall under it
    lx = roomlight.shown(out, box[0], [box[1][0], box[1][1], box[1][2] + 1], flat_below=skip_above)
    print('   luxels:', json.dumps(lx))
    return max([(v or {}).get('max', 0.0) for v in s.values()] + [lx['max']]), s


def lum_at(img, p, r=3):
    x, y = int(p[0]), int(p[1])
    vals = []
    for dx in range(-r, r + 1):
        for dy in range(-r, r + 1):
            q = img.getpixel((min(max(x + dx, 0), img.width - 1), min(max(y + dy, 0), img.height - 1)))
            vals.append(0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2])
    return sum(vals) / len(vals)


try:
    from PIL import Image
    e.settle(5)
    e.call(cmd='new_map', name='room light', size='small', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    if full:
        e.call(cmd='settings', set={'simple': False})
    e.settle(10)
    r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
    Z = r['point'][2] if r.get('hit') else 0.0
    e.call(cmd='camera', pos=[-50, -1250, Z + 1250], ang=[55, 90])
    e.settle(6)
    e.click('group:build')
    e.click('tool:Комната')
    a, b = e.call(cmd='house', op='screen', pts=[[-320, -160, Z], [64, 160, Z]])['px']
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=10)
    parts = info()['parts']
    walls = [p for p in parts if p['kind'] == 'wall']
    ceil = [p for p in parts if p['kind'] == 'ceiling']
    floor = [p for p in parts if p['kind'] == 'floor']
    check(len(walls) == 4 and ceil and floor, f'a room: {len(walls)} walls, {len(ceil)} ceiling, {len(floor)} floor')
    top = min(w['top'] for w in walls)
    base = min(w['base'] for w in walls)
    xs = [q[0] for q in ceil[0]['poly']]
    ys = [q[1] for q in ceil[0]['poly']]
    lo, hi = [min(xs), min(ys)], [max(xs), max(ys)]
    print('   inner', lo, hi, 'base', base, 'top', top, 'ceiling z', ceil[0].get('z'))
    box = ([lo[0], lo[1], base - 20], [hi[0], hi[1], top + 1])
    # the ceiling's outside top is out under the sky: not part of the room
    roof = ceil[0]['z'][1] - 0.5
    e.key('Escape')
    e.key('Escape')
    if not nogap:
        rows = ready_rows()
        check(not any(r['key'] == 'gap' for r in rows), f'no slit in a room as built: {[r["key"] for r in rows]}')

    # ------------------------------------------------------------------ the fast view from inside
    cx, cy = (lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2
    # a map with weather of its own offers its own light: take it, so the frame is the game's light, not the even one
    if e.wait_rect('daylight:offer_yes', 3) is not None:
        e.click('daylight:offer_yes', frames=10)
    e.call(cmd='camera', pos=[lo[0] + 24, cy, top - 40], ang=[8, 0])
    e.settle(30)
    time.sleep(3)
    e.settle(10)
    shot = e.shot('inside_fast')
    print(shot)
    img = Image.open(shot).convert('RGB')
    wall_x = hi[0] - 0.5
    band_z = (ceil[0]['z'][0] if ceil[0].get('z') else top - 9) - 4
    pts = e.call(cmd='house', op='screen', pts=[[wall_x, cy, band_z], [wall_x, cy, (band_z + base) / 2], [wall_x, cy - 60, band_z], [wall_x, cy + 60, band_z]])['px']
    # screen points are the interface's; the frame is in pixels
    pts = [[c * scale for c in p] for p in pts]
    # the middle of three spots along the wall: a marker drawn over one of them (the spawn point's) does not count
    band = sorted(lum_at(img, p) for p in (pts[0], pts[2], pts[3]))[1]
    mid = lum_at(img, pts[1])
    print(f'   wall under the ceiling {band:.1f}, middle of the wall {mid:.1f} (0..255)')
    check(band <= mid + 12, f'no lit band under the ceiling in the fast view: {band:.1f} against {mid:.1f}')

    # ------------------------------------------------------------------ the game's build: black inside
    if builds:
        out = build('the closed room')
        if out:
            m, _ = inside_light(out, box, roof)
            check(m <= DARK, f'a build with the game compilers: no light inside the closed room (brightest luxel {m:.2f})')
            e.call(cmd='camera', pos=[lo[0] + 24, cy, top - 40], ang=[8, 0])
            e.settle(10)
            print(e.shot('inside_built'))

    if nogap:
        raise SystemExit
    # ------------------------------------------------------------------ a ceiling of one's own, 12 units too high (a narrower one lets in only a glimmer: vrad without -fast)
    e.key('Escape')
    ids = ceil[0].get('solids') or []
    if ids:
        e.call(cmd='brush', op='select', ids=ids)
        e.call(cmd='brush', op='delete')
        e.call(cmd='brush', op='clear')
    xs_out = [min(w['a'][0] for w in walls) - 8, max(w['a'][0] for w in walls) + 8]
    ys_out = [min(w['a'][1] for w in walls) - 8, max(w['a'][1] for w in walls) + 8]
    made = e.call(cmd='brush', op='box', lo=[xs_out[0], ys_out[0], top + 12], hi=[xs_out[1], ys_out[1], top + 20])
    plate = (made.get('created') or [None])[0] if isinstance(made.get('created'), list) else made.get('created')
    e.call(cmd='brush', op='clear')
    e.settle(6)
    rows = ready_rows()
    gap = next((r for r in rows if r['key'] == 'gap'), None)
    print('   rows:', [(r['key'], r['text']) for r in rows])
    check(gap is not None and 'Щель: свет пройдёт' in gap['text'], f'a slab 12 units over the walls is a slit: {gap and gap["text"]}')
    if builds and gap:
        out = build('the room with the slit')
        if out:
            m, _ = inside_light(out, box, roof)
            check(m > DARK, f'with the slit the sky gets in: brightest luxel {m:.2f}')
    # the build window shows it; its row takes one to the slab, the card closes it
    e.key('Escape')
    e.click('tool:Собрать', frames=10)
    rr = e.wait_rect('build:ready:gap', 10)
    print(e.shot('build_window_gap'))
    check(rr is not None, 'the build window says «Щель: свет пройдёт»')
    e.click('build:ready:gap', frames=12)
    e.settle(10)
    sel = e.call(cmd='brush', op='info')
    gaps = sel.get('gaps') or []
    print('   selected:', sel.get('ids') or sel.get('count'), 'gaps', gaps)
    check(gaps and all(g['plate'] in (sel.get('ids') or [g['plate']]) for g in gaps), 'the row selects the slab with the slit')
    plate = gaps[0]['plate'] if gaps else plate
    mark = f'gap:close:{plate}'
    check(e.wait_rect(mark, 10) is not None, 'its card says it and offers «Прижать»')
    print(e.shot('card_gap'))
    undo0 = len(e.call(cmd='history').get('undo') or [])
    e.click(mark, frames=12)
    e.settle(8)
    undo1 = len(e.call(cmd='history').get('undo') or [])
    check(undo1 == undo0 + 1, f'«Прижать» is one undo step ({undo0} -> {undo1})')
    rows = ready_rows()
    check(not any(r['key'] == 'gap' for r in rows), f'the slit is gone: {[r["key"] for r in rows]}')
    print(e.shot('card_closed'))
    if builds:
        out = build('the room with the slit closed')
        if out:
            m, _ = inside_light(out, box, roof)
            check(m <= DARK, f'closed by «Прижать»: no light inside again (brightest luxel {m:.2f})')
except SystemExit:
    pass
finally:
    e.stop()
finish()
