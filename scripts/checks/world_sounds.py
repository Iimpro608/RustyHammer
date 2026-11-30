"""«Звуки места» in the «Мир» tab, on a sandbox copy of Widows Field, driven by real input.

Zones shown, a kind listened to, a zone picked by a click in 3D and from above, its kind changed from
the list, its reach dragged, taken away, a new zone put by a click on the ground in 3D and from above,
the holes counted. Each edit is one undo step and everything undone saves byte for byte; the kept edits
go through edits.py, owner_edits replays them onto the generator base and the saved map opens again with
the same zones. usage: world_sounds.py [scale]"""
import json, math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from worldlib import *

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'ws{int(scale * 10)}'
fresh_sandbox()
install_copy()
orig_bytes = open(EDIT, 'rb').read()


def until(pred, timeout=5):
    """Waits by the clock for an edit or its undo to land in the editor state."""
    t0 = time.time()
    while not pred() and time.time() - t0 < timeout:
        time.sleep(0.1)
    return pred()


def zs(ed):
    return ed.world(op='zones')


def zone(st, id):
    return next((z for z in st['zones'] if z['id'] == id), None)


def holds(z, p, flat):
    d = [p[0] - z['at'][0], p[1] - z['at'][1], 0 if flat else p[2] - z['at'][2]]
    return z['radius'] > 0 and math.sqrt(sum(x * x for x in d)) <= z['radius'] + 1


def view_click(ed, frames=10):
    """Left click in the middle of the 3D view, where nothing of the interface lies."""
    rs = ed.rects()
    v = rs.get('view')
    if v is None:
        side, strip = rs['world:window'], rs['strip']
        v = [strip[2], strip[1], side[0] - 12, strip[3]]
    # below the floating light bar, which sits about the middle at large scales
    x, y = (v[0] + v[2]) / 2, v[1] + (v[3] - v[1]) * 0.7
    ed.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return x, y


ed = Ed(tag, EDIT, scale)
try:
    ed.wait_loaded()
    time.sleep(1)
    st0 = zs(ed)
    check(st0['count'] == 139 and st0['everywhere'] > 0, f'all soundscapes read as zones: {st0["count"]}, {st0["everywhere"]} reach as far as seen')
    check(not st0['zones_on'], 'zones hidden at start')
    ed.key('4')
    ed.world_tile()

    # zones on
    ed.click('world:zones', frames=8)
    check(zs(ed)['zones_on'], 'the checkbox shows the zones')
    yard = next(z for z in st0['zones'] if z['name'] == 'widowsfield.yard')
    ed.call(cmd='camera', pos=[yard['at'][0], yard['at'][1] - 1500, yard['at'][2] + 900], ang=[30, 90])
    ed.settle(10)
    ed.shot('zones_3d')

    # listen to a kind, then stop
    ed.click('world:play:widowsfield.yard', frames=10)
    st = zs(ed)
    check(st['listening'] == 'widowsfield.yard', f'▶ plays the yard: {st["listening"]}')
    ed.click('world:play:widowsfield.yard', frames=8)
    check(zs(ed)['listening'] is None, '■ stops it')

    # a click on the ground inside the yard zone picks it
    ed.call(cmd='camera', pos=[yard['at'][0], yard['at'][1], yard['at'][2] + 600], ang=[89, 90])
    ed.settle(10)
    view_click(ed)
    st = zs(ed)
    z = zone(st, st['selected']) if st['selected'] else None
    check(z is not None and holds(z, yard['at'], True), f'a click in 3D picks the zone there: {z and (z["id"], z["name"], z["radius"])}')
    ed.shot('picked_3d')
    picked = z or yard

    # its kind from the list of plain names
    ed.click('world:kind:widowsfield.river', frames=10)
    st = zs(ed)
    check(zone(st, picked['id'])['name'] == 'widowsfield.river', f'the kind changes from the list: {zone(st, picked["id"])["name"]}')
    ed.shot('kind_river')
    ed.key('z', ctrl=True)
    check(until(lambda: zone(zs(ed), picked['id'])['name'] == picked['name']), 'one Ctrl+Z takes the kind back')

    # its reach
    if picked['radius'] > 0:
        r = ed.reveal('world:zone_radius')
        y = (r[1] + r[3]) / 2
        n0 = ed.call(cmd='status').get('undo', 0)
        ed.drag((r[0] + (r[2] - r[0]) * 0.5, y), (r[0] + (r[2] - r[0]) * 0.85, y), steps=8)
        # a busy machine may still be closing the drag: wait by the clock for its undo step
        until(lambda: ed.call(cmd='status').get('undo', 0) > n0)
        time.sleep(0.3)
        st = zs(ed)
        check(zone(st, picked['id'])['radius'] > picked['radius'] + 100, f'the reach grows: {picked["radius"]} -> {zone(st, picked["id"])["radius"]}')
        steps = [h.get('label') for h in (ed.call(cmd='history').get('undo') or [])[n0:]]
        ed.key('z', ctrl=True)
        until(lambda: zone(zs(ed), picked['id'])['radius'] == picked['radius'])
        back = zone(zs(ed), picked['id'])['radius']
        check(len(steps) == 1 and back == picked['radius'], f'the reach drag is one undo step: steps {steps}, after Ctrl+Z {back}')

    # taken away and back
    ed.click('world:zone_remove', frames=10)
    st = zs(ed)
    check(st['count'] == 138 and zone(st, picked['id']) is None, f'«Убрать эту зону» takes it away: {st["count"]}')
    ed.key('z', ctrl=True)
    check(until(lambda: zs(ed)['count'] == 139), 'Ctrl+Z brings it back')

    # a new zone by a click on the ground
    ed.call(cmd='camera', pos=[yard['at'][0] + 3000, yard['at'][1], yard['at'][2] + 600], ang=[89, 90])
    ed.settle(10)
    ed.click('world:zone_add', frames=8)
    check(zs(ed)['adding'], '«Добавить зону…» waits for a click on the ground')
    view_click(ed)
    st = zs(ed)
    new = zone(st, st['selected']) if st['selected'] else None
    check(st['count'] == 140 and new is not None and not st['adding'], f'a click puts a new zone there: {st["count"]}, {new}')
    if new:
        check(abs(new['at'][0] - yard['at'][0] - 3000) < 600 and abs(new['at'][1] - yard['at'][1]) < 600, f'where the click was: {new["at"]}')
    ed.shot('added_3d')
    ed.key('z', ctrl=True)
    check(until(lambda: zs(ed)['count'] == 139), 'the new zone is one undo step')

    # from above
    ed.call(cmd='camera', pos=[yard['at'][0], yard['at'][1], yard['at'][2] + 600], ang=[30, 90])
    ed.call(cmd='run', name='view.2d_top')
    ed.settle(12)
    top = ed.rect('ortho:top')
    check(top is not None, 'the view from above opens')
    if top:
        cx_, cy_ = (top[0] + top[2]) / 2, (top[1] + top[3]) / 2 + 10
        ed.inp({'move': [cx_, cy_]}, {'wait': 2}, {'click': 'left'}, frames=10)
        st = zs(ed)
        z = zone(st, st['selected']) if st['selected'] else None
        check(z is not None and holds(z, yard['at'], True), f'a click from above picks the zone there: {z and (z["id"], z["name"])}')
        ed.shot('picked_top')
        ed.click('world:zone_add', frames=8)
        ed.inp({'move': [cx_ + 60, cy_]}, {'wait': 2}, {'click': 'left'}, frames=12)
        st = zs(ed)
        new = zone(st, st['selected']) if st['selected'] else None
        check(st['count'] == 140 and new is not None and new['at'][0] > yard['at'][0], f'a click from above adds a zone on the ground: {new}')
        ed.key('z', ctrl=True)

    # holes
    ed.click('world:holes', frames=8)
    for _ in range(240):
        st = zs(ed)
        if st['holes'] and not st['holes_busy']:
            break
        time.sleep(0.5)
    st = zs(ed)
    h = st['holes'] or {}
    check(h.get('silent', 0) > 0 and h.get('contested', 0) > 0, f'holes counted: {h}')
    ed.settle(6)
    ed.shot('holes_top')
    ed.click('world:holes', frames=6)

    # all undone: byte for byte
    left = [h.get('label') for h in (ed.call(cmd='history').get('undo') or [])]
    copy = W + '/maps/undone_sounds.vmf'
    ed.call(cmd='save', path=copy)
    check(open(copy, 'rb').read() == orig_bytes, f'after undoing every change the map saves byte for byte as it was (steps left: {left})')

    # kept: one kind changed, one new zone, then Ctrl+S
    ed.call(cmd='camera', pos=[yard['at'][0], yard['at'][1], yard['at'][2] + 600], ang=[89, 90])
    ed.settle(10)
    view_click(ed)
    sel = zs(ed)['selected']
    ed.click('world:kind:widowsfield.grave', frames=10)
    ed.call(cmd='camera', pos=[yard['at'][0] + 3000, yard['at'][1], yard['at'][2] + 600], ang=[89, 90])
    ed.settle(10)
    ed.click('world:zone_add', frames=8)
    view_click(ed)
    want = zs(ed)
    check(want['count'] == 140 and zone(want, sel)['name'] == 'widowsfield.grave', 'kept edits in place before saving')
    ed.key('s', ctrl=True, frames=30)
    for _ in range(120):
        if os.path.exists(W + '/owner_edits.json') and not ed.call(cmd='status').get('unsaved'):
            break
        time.sleep(0.5)
    time.sleep(2)
finally:
    ed.stop()


def scapes(text):
    out = []
    for name, raw in OE.split_top(text):
        if name == 'entity':
            e = OE.parse_entity(raw)
            if e.get('classname') == 'env_soundscape':
                out.append((e.get('soundscape'), e.get('origin'), e.get('radius')))
    return sorted(out)


sys.path[:0] = [GEN, TOOLS]
import owner_edits as OE
saved = open(EDIT, encoding='utf-8').read()
data = json.load(open(W + '/owner_edits.json', encoding='utf-8'))
ops = {}
for x in data['edits']:
    ops[x['op']] = ops.get(x['op'], 0) + 1
check(ops.get('change', 0) >= 1 and ops.get('add', 0) >= 1, f'edits.py recorded the kind change and the new zone: {ops}')
base = open(W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
out, rep = OE.apply_text(base, data['edits'])
check(not rep.get('stale'), f'nothing stale on replay: {rep.get("stale")}')
a, b = scapes(out), scapes(saved)
check(len(b) == 140 and a == b, f'replay gives the saved zones: {len(a)} vs {len(b)}')

ed = Ed(tag + 'b', EDIT, scale)
try:
    ed.wait_loaded()
    again = ed.world(op='zones')
    key = lambda st: sorted((z['name'], tuple(round(c) for c in z['at']), z['radius']) for z in st['zones'])
    check(key(again) == key(want), 'reopened map has the same zones')
finally:
    ed.stop()
done()
