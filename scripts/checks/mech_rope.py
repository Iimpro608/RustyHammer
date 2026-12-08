"""«Верёвка» through input, on a map from «Новая карта».

Two poles; the tool «Игровые» → «Верёвка»: a click by the top of each pole hangs a rope between the tops, sagging
as the numbers say. A click on the rope takes all of it; the card's «Провис» slider redraws it while dragged and
writes one undo step; «Толщина» typed in metres, «Вид» and «Качается на ветру» change every node. A dragged end
moves, one undo puts it back. «Через несколько точек»: clicks, Backspace takes the last back, Enter or a double
click ends; the chain in the file runs in click order. Ctrl+D gives a rope of its own, Delete takes all of it.
An end on a door follows the door when it moves (one undo for both) and is parented to it. Save: only rope
entities are added; reopen shows the same ropes with the same numbers, and an edit elsewhere leaves their text
as written. A draft build holds the rope entities with their keys. Rope chains copied from a real map read as
ropes, stay as written on save, and an edit of one rewrites only that chain. Two hundred ropes in view: the frame
time is measured with and without them.
Usage: mech_rope.py [scale]."""
import math, os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, blocks, vmf_ents, by_class  # noqa: E402

REAL = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/limits/sites_only/rp_widowsfield_a1.vmf'
UPM = 52.4934

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_rope', scale)
ed = R.ed


def ropes():
    return ed.call(cmd='mech', op='ropes')['ropes']


def rope_with(i):
    return next((r for r in ropes() if i in r['ids']), None)


def selected():
    out = []
    for cls in ('move_rope', 'keyframe_rope'):
        out += [e['id'] for e in ed.call(cmd='list', **{'class': cls}, limit=2000)['entities'] if e.get('selected')]
    return sorted(out)


def near(a, b, d=1.5):
    return a is not None and b is not None and all(abs(x - y) <= d for x, y in zip(a, b))


def sag(d, s, nodes=10, subdiv=2):
    if nodes <= 2:
        return 0.0
    numer = int(abs(d)) + int(s) - 100
    rest = max(0, int(numer / (nodes - 1)))
    rest_sq = rest * rest
    p = [[d * i / (nodes - 1), 0.0] for i in range(nodes)]
    prev = [pt[:] for pt in p]
    for _ in range(250):
        for i in range(nodes):
            ox, oz = p[i]
            p[i][0] = ox + (ox - prev[i][0]) * 0.98
            p[i][1] = oz + (oz - prev[i][1]) * 0.98 - 0.3
            prev[i][0], prev[i][1] = ox, oz
        for _ in range(3):
            for j in range(nodes - 1):
                dx = p[j + 1][0] - p[j][0]
                dz = p[j + 1][1] - p[j][1]
                ls = dx * dx + dz * dz
                if ls > rest_sq:
                    ln = math.sqrt(ls)
                    if ln > 1e-12:
                        f = 0.5 * (1.0 - rest / ln)
                        mx, mz = dx * f, dz * f
                        p[j][0] += mx
                        p[j][1] += mz
                        p[j + 1][0] -= mx
                        p[j + 1][1] -= mz
            p[0] = [0.0, 0.0]
            p[-1] = [d, 0.0]
    steps = subdiv + 1
    best = 0.0
    for i in range(nodes - 1):
        z0 = p[max(0, i - 1)][1]
        z1 = p[i][1]
        z2 = p[i + 1][1]
        z3 = p[min(nodes - 1, i + 2)][1]
        if -z1 > best:
            best = -z1
        for k in range(1, steps):
            t = k / steps
            t2 = t * t
            t3 = t2 * t
            z = 0.5 * ((2 * z1) + (-z0 + z2) * t + (2 * z0 - 5 * z1 + 4 * z2 - z3) * t2 + (-z0 + 3 * z1 - 3 * z2 + z3) * t3)
            if -z > best:
                best = -z
    return best


def take_tool():
    if ed.ui().get('tool') != 'Thing':
        ed.click('group:game', frames=6)
    # the list of game objects is longer than the panel: found by its name, as a person would
    ed.click('thing:find', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'верёвка'}, frames=6)
    ed.click('thing:kind:rope', frames=6)


def rope_ui():
    return ed.ui().get('rope') or {}


def drop_tool():
    for _ in range(3):
        if ed.ui().get('tool') not in ('Thing',):
            break
        ed.key('Escape', frames=6)
    ed.key('Escape', frames=4)


def rope_blocks(text):
    return [b for n, b in blocks(text) if n == 'entity' and re.search(r'"classname" "(move_rope|keyframe_rope)"', b)]


def chain(text, start_name):
    """The rope entities of the file from `start_name` along NextKey."""
    by = {}
    for e in vmf_ents(text):
        if e['kv'].get('classname') in ('move_rope', 'keyframe_rope'):
            by[e['kv'].get('targetname')] = e['kv']
    out, n = [], start_name
    while n in by and len(out) < 64:
        out.append(by[n])
        n = by[n].get('NextKey')
    return out


def vec(s):
    return [float(x) for x in s.split()]


try:
    R.new_map('Верёвка')
    g = round(max(R.ground_z(x, y) for x in (0, 200, 400) for y in (0, -300)))
    P1 = R.new_box([-8, -8, g - 8], [8, 8, g + 192])
    P2 = R.new_box([392, -8, g - 8], [408, 8, g + 192])
    WALL = R.new_box([270, -60, g - 8], [340, -50, g + 260])
    cam_main = ([200, -620, g + 150], [4, 90])
    R.cam(*cam_main)

    # 1. the tool
    take_tool()
    check(ed.ui().get('tool') == 'Thing' and all(ed.rect(f'rope:kind:{k}') for k in ('rope', 'wire', 'chain', 'cable')) and ed.rect('rope:many'),
          'the rope tile: four kinds, «Через несколько точек»')
    check(rope_ui().get('placing') and rope_ui().get('kind') == 'rope', f'placing a rope: {rope_ui()}')
    print(ed.shot('1_tool'))

    # 2. two clicks by the tops of the poles
    R.click3((0, -8, g + 188))
    check(len(rope_ui().get('points') or []) == 1, f'the first click puts the start: {rope_ui().get("points")}')
    ed.inp({'move': R.px((300, -8, g + 140))}, {'wait': 4}, frames=6)
    print(ed.shot('2_halfway'))
    R.click3((400, -8, g + 188))
    rs = ropes()
    r1 = rs[0] if len(rs) == 1 else None
    check(r1 is not None, f'the second click hangs one rope: {len(rs)}')
    top1, top2 = [0, 0, g + 192], [400, 0, g + 192]
    check(r1 and near(r1['points'][0], top1, 0.01) and near(r1['points'][1], top2, 0.01), f'its ends stick to the tops of the poles: {r1 and r1["points"]}')
    check(r1 and r1['kind'] == 'rope' and r1['slack'] == 40 and r1['width'] == 2 and r1['material'] == 'cable/rope.vmt' and r1['wind'] and r1['ours'],
          f'a hemp rope, slack 40, width 2, swings: {r1}')
    check(r1 and abs(r1['sag'][0] - sag(400, 40)) < 0.05, f'it hangs {sag(400, 40):.2f} units in the middle: {r1 and r1["sag"]}')
    check(r1 and selected() == sorted(r1['ids']), f'the new rope is selected, all of it: {selected()}')
    check(ed.rect('rope:slack') and ed.rect('rope:width') and ed.rect('rope:wind') and ed.rect('rope:summary'), 'its card: sag, thickness, wind')
    print(ed.shot('2_rope'))
    R1 = r1['ids'][0] if r1 else None

    # 3. undo, redo
    R.ctrl('z')
    check(ropes() == [], 'one undo: no rope')
    R.ctrl('y')
    check(len(ropes()) == 1 and ropes()[0]['ids'] == r1['ids'], 'redo: the same rope')
    drop_tool()
    check(ed.ui().get('tool') != 'Thing', f'Esc leaves the tool: {ed.ui().get("tool")}')

    # 4. a click on the rope takes all of it; from behind the wall it is not drawn (seen in the shot)
    mid = [200, 0, g + 192 - sag(400, 40)]
    ed.key('Escape')
    check(selected() == [], 'nothing selected')
    print(ed.shot('4_unselected_behind_wall'))
    R.click3(mid)
    check(selected() == sorted(r1['ids']), f'a click on the rope takes it whole: {selected()}')
    R.click3((150, -300, R.ground_z(150, -300)))
    check(selected() == [], 'a click on the ground beside it lets it go')
    R.click3((200, 0, mid[2] + 30))
    check(selected() == [], f'a click well above the rope takes nothing: {selected()}')
    R.click3(mid)
    print(ed.shot('4_selected'))

    # 5. the card: sag dragged live, thickness in metres, kind, wind
    sr = ed.wait_rect('rope:slack')
    w = sr[2] - sr[0]
    x0, y0 = sr[0] + w * 0.1, (sr[1] + sr[3]) / 2
    ed.inp({'move': [x0, y0]}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [sr[0] + w * 0.5, y0], 'frames': 10}}, {'wait': 4}, frames=6)
    held = rope_with(R1)
    print(ed.shot('5_sag_dragging'))
    check(held and held['slack'] == 40, f'while the slider is held nothing is written: {held and held["slack"]}')
    ed.inp({'release': 'left'}, frames=10)
    r = rope_with(R1)
    s = r and r['slack']
    check(r and 150 <= s <= 250, f'let go: the sag is written: slack {s}')
    check(r and abs(r['sag'][0] - sag(400, s)) < 0.05, f'it hangs {r and r["sag"][0]:.2f} units at slack {s}')
    print(ed.shot('5_sag_set'))
    R.ctrl('z')
    check(rope_with(R1)['slack'] == 40, 'one undo: slack 40 again')
    R.cclick('rope:width', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '0,1'}, {'key': 'Enter'}, frames=8)
    r = rope_with(R1)
    check(r and abs(r['width'] - 0.1 * UPM) < 0.05, f'«0,1» typed: 10 cm thick: {r and r["width"]}')
    R.cclick('rope:width', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'NaN'}, {'key': 'Enter'}, frames=8)
    r = rope_with(R1)
    check(r and abs(r['width'] - 0.1 * UPM) < 0.05 and R.head(R1).get('Width') == R.head(r1['ids'][1]).get('Width'), f'«NaN» typed: the thickness stays: {r and r["width"]}')
    R.cclick('rope:kind:chain', frames=8)
    r = rope_with(R1)
    check(r and r['kind'] == 'chain' and r['material'] == 'cable/chain.vmt' and abs(r['width'] - 0.1 * UPM) < 0.05, f'«Цепь»: the chain material, the thickness typed stays: {r and (r["kind"], r["width"])}')
    R.ctrl('z')
    r = rope_with(R1)
    check(r and r['kind'] == 'rope' and abs(r['width'] - 0.1 * UPM) < 0.05, f'one undo: rope again, 10 cm: {r and (r["kind"], r["width"])}')
    R.cclick('rope:wind', frames=8)
    check(not rope_with(R1)['wind'] and R.head(R1).get('NoWind') == '1' and R.head(r1['ids'][1]).get('NoWind') == '1', 'no wind: NoWind on both nodes')
    R.cclick('rope:wind', frames=8)
    check(rope_with(R1)['wind'], 'the tick back: swings again')

    # 6. an end dragged
    R.click3(mid)
    check(selected() == sorted(r1['ids']), 'the rope selected again')
    gz = R.ground_z(330, -160)
    a_, b_ = R.px(top2), R.px((330, -160, gz))
    ed.inp({'move': a_}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(a_[0] + b_[0]) / 2, (a_[1] + b_[1]) / 2], 'frames': 8}},
           {'drag': {'to': b_, 'frames': 8}}, {'wait': 3}, frames=6)
    check(rope_ui().get('dragging') == 1, f'the far end is being dragged: {rope_ui().get("dragging")}')
    print(ed.shot('6_end_dragging'))
    ed.inp({'release': 'left'}, frames=10)
    r = rope_with(R1)
    check(r and near(r['points'][1], [330, -160, gz], 6) and near(r['points'][0], top1, 0.01), f'the end is where it was let go, the start stays: {r and r["points"]}')
    print(ed.shot('6_end_moved'))
    R.ctrl('z')
    check(near(rope_with(R1)['points'][1], top2, 0.01), 'one undo: back on the pole')

    # 7. through several points: Backspace, Enter; then a double click
    take_tool()
    ed.click('rope:many', frames=4)
    check(rope_ui().get('many'), '«Через несколько точек» ticked')
    pts = [(x, y, R.ground_z(x, y)) for x, y in ((0, -150), (150, -200), (260, -170), (400, -150))]
    for p in pts[:3]:
        R.click3(p)
        print('  after a click at', p, rope_ui())
    check(len(rope_ui().get('points') or []) == 3 and len(ropes()) == 1, 'three clicks: three points, no rope yet')
    ed.key('Backspace', frames=6)
    check(len(rope_ui().get('points') or []) == 2, 'Backspace takes the last point back')
    R.click3(pts[3])
    print(ed.shot('7_points'))
    ed.key('Enter', frames=10)
    rs = ropes()
    r2 = next((x for x in rs if x['ids'][0] != R1), None)
    check(r2 and len(r2['points']) == 3 and all(near(a, b, 3) for a, b in zip(r2['points'], [pts[0], pts[1], pts[3]])), f'Enter: a rope through the three points in order: {r2 and r2["points"]}')
    dpts = [(x, y, R.ground_z(x, y)) for x, y in ((0, -250), (150, -280), (300, -250))]
    R.click3(dpts[0])
    R.click3(dpts[1])
    ed.inp({'move': R.px(dpts[2])}, {'wait': 4}, {'click': 'left'}, {'wait': 2}, {'click': 'left'}, frames=10)
    r3 = next((x for x in ropes() if x['ids'][0] not in (R1, r2 and r2['ids'][0])), None)
    check(r3 and len(r3['points']) == 3 and near(r3['points'][2], dpts[2], 3), f'a double click ends it on that point: {r3 and r3["points"]}')
    print(ed.shot('7_many'))
    drop_tool()

    # 8. Ctrl+D: a rope of its own; Delete: all of it
    R.click3(mid)
    n0 = len(ropes())
    R.ctrl('d')
    rs = ropes()
    cp = next((x for x in rs if x['ids'][0] not in [y['ids'][0] for y in [r1, r2, r3] if y]), None)
    check(len(rs) == n0 + 1 and cp and len(cp['points']) == 2 and not set(cp['ids']) & set(r1['ids']), f'Ctrl+D: one more rope, of its own nodes: {len(rs)}')
    if cp:
        a, b = R.head(cp['ids'][0]), R.head(cp['ids'][1])
        o = R.head(R1)
        check(a.get('targetname') != o.get('targetname') and a.get('NextKey') == b.get('targetname') and o.get('NextKey') == R.head(r1['ids'][1]).get('targetname'),
              f'the copy names its own second node, the original is unchanged: {a.get("targetname")} → {a.get("NextKey")}')
        check(cp['slack'] == 40 and cp['kind'] == 'rope' and selected() == sorted(cp['ids']), 'the copy has the same numbers and is selected')
        print(ed.shot('8_copy'))
    R.ctrl('z')
    check(len(ropes()) == n0, 'one undo: the copy is gone')
    R.click3(mid)
    ed.key('Delete', frames=8)
    check(rope_with(R1) is None, 'Delete takes the whole rope')
    check(not any(e['id'] in r1['ids'] for c in ('move_rope', 'keyframe_rope') for e in ed.call(cmd='list', **{'class': c}, limit=2000)['entities']), 'no node of it is left')
    R.ctrl('z')
    check(rope_with(R1) is not None and rope_with(R1)['ids'] == r1['ids'], 'one undo: back, the same nodes')
    ed.key('Escape')

    # 9. an end on a door goes with the door
    R.click3((400, -8, g + 100))
    R.cclick('mech:make:slide', frames=10)
    P2 = R.picked()[0] if R.picked() else P2
    door = R.owner(P2).get('id')
    check(door is not None and R.head(door).get('classname') == 'func_door', f'the second pole is a door: {door}')
    ed.key('Escape')
    take_tool()
    if rope_ui().get('many'):
        ed.click('rope:many', frames=4)
    R.click3((0, -8, g + 168))
    R.click3((400, -8, g + 188))
    r4 = next((x for x in ropes() if x['ids'][0] not in [y['ids'][0] for y in [r1, r2, r3] if y]), None)
    pole1 = R.owner(P1).get('id')
    check(r4 and r4['on'][1] == door and r4['on'][0] == pole1, f'its far end is on the door, the near one on the first pole: {r4 and r4["on"]}')
    dn = R.head(door).get('targetname')
    check(r4 and dn and R.head(r4['ids'][1]).get('parentname') == dn and not R.head(r4['ids'][0]).get('parentname'), f'the end on the door is parented to it: {dn}')
    drop_tool()
    R.click3((400, -8, g + 100))
    end0 = rope_with(r4['ids'][0])['points'][1] if r4 else None
    ed.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[0, 160, 0])
    R.wait(lambda: rope_with(r4['ids'][0])['points'][1][1] > end0[1] + 100, 5)
    r = rope_with(r4['ids'][0]) if r4 else None
    check(r and near(r['points'][1], [end0[0], end0[1] + 160, end0[2]], 0.5) and near(r['points'][0], r4['points'][0], 0.01), f'the door moved: the end went with it: {r and r["points"]}')
    print(ed.shot('9_follow'))
    R.ctrl('z')
    r = rope_with(r4['ids'][0]) if r4 else None
    check(r and near(r['points'][1], end0, 0.5) and R.owner(P2).get('id') == door, f'one undo: the door and the end back: {r and r["points"][1]}')
    R.ctrl('y')
    check(near(rope_with(r4['ids'][0])['points'][1], [end0[0], end0[1] + 160, end0[2]], 0.5), 'redo: both moved again')
    R.ctrl('z')
    ed.key('Escape')

    # 10. save: only rope entities are added, the chains as made
    R.save()
    R.kept_as_written()
    text = open(R.path, encoding='utf-8').read()
    names = {x['ids'][0]: R.head(x['ids'][0]).get('targetname') for x in ropes()}
    c1 = chain(text, names[R1])
    check(len(c1) == 2 and c1[0]['classname'] == 'move_rope' and c1[1]['classname'] == 'keyframe_rope' and 'NextKey' not in c1[1], f'the file: move_rope → keyframe_rope: {[c.get("classname") for c in c1]}')
    check(c1 and c1[0].get('Slack') == '40' and abs(float(c1[0].get('Width', '0')) - 0.1 * UPM) < 0.05 and c1[0].get('RopeMaterial') == 'cable/rope.vmt' and c1[0].get('NoWind') == '0'
          and c1[0].get('PositionInterpolator') == '2' and c1[0].get('rh_rope') == 'rope' and c1[0].get('rh_name'), f'its keys: {c1 and c1[0]}')
    check(c1 and near(vec(c1[0]['origin']), top1, 0.01) and near(vec(c1[1]['origin']), top2, 0.01), 'its origins are the pole tops')
    c2 = chain(text, names[r2['ids'][0]]) if r2 else []
    check(len(c2) == 3 and all(near(vec(c['origin']), p, 3) for c, p in zip(c2, [pts[0], pts[1], pts[3]])), f'the three-point rope runs in click order in the file: {[c.get("origin") for c in c2]}')
    had = {e['kv'].get('classname') for e in vmf_ents(R.before)}
    other = [e['kv'] for e in vmf_ents(text) if e['kv'].get('classname') not in had | {'move_rope', 'keyframe_rope', 'func_door', 'func_detail'}]
    check(not other, f'nothing else was added: {[o.get("classname") for o in other]}')
    before_ropes = {x['ids'][0]: (x['points'], x['slacks'], x['width'], x['material'], x['wind'], x['kind'], x['on']) for x in ropes()}

    # 11. reopen: the same ropes; an edit elsewhere leaves their text as written
    R.reopen()
    after_ropes = {x['ids'][0]: (x['points'], x['slacks'], x['width'], x['material'], x['wind'], x['kind'], x['on']) for x in ropes()}
    check(after_ropes == before_ropes, f'reopened: the same ropes with the same numbers ({len(after_ropes)})')
    R.cam(*cam_main)
    R.click3(mid)
    check(selected() == sorted(r1['ids']) and ed.rect('rope:slack'), 'reopened: a click takes the rope, its card')
    print(ed.shot('11_reopened'))
    ed.key('Escape')
    R.click3((305, -60, g + 100))
    ed.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[0, -32, 0])
    R.save()
    t2 = open(R.path, encoding='utf-8').read()
    check(rope_blocks(t2) == rope_blocks(text), f'a wall moved and saved: every rope entity as written ({len(rope_blocks(text))})')

    # 12. the draft build holds them
    bents = R.draft()
    if bents:
        log = getattr(R, 'build_log', '').lower()
        check('leaked' not in log, 'no leak in the build log')
        bm, bk = by_class(bents, 'move_rope'), by_class(bents, 'keyframe_rope')
        check(len(bm) == len(before_ropes) and len(bk) == sum(len(v[0]) - 1 for v in before_ropes.values()), f'BSP: {len(bm)} move_rope, {len(bk)} keyframe_rope')
        bn = {e['kv'].get('targetname'): e['kv'] for e in bm + bk}
        s1 = bn.get(names[R1], {})
        check(s1.get('NextKey') in bn and s1.get('Slack') == '40' and s1.get('RopeMaterial') == 'cable/rope.vmt', f'BSP: the first rope with its keys: {s1}')
        d4 = bn.get(R.head(r4['ids'][1]).get('targetname'), {}) if r4 else {}
        check(d4.get('parentname') == dn, f'BSP: the end on the door is parented to it: {d4.get("parentname")} (in the game: not verified)')

    # 15. what the ends hang on: a pole made a door, renamed, copied, mirrored, deleted
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    ed.key('Escape')
    R.cam(*cam_main)
    r = rope_with(R1)
    check(r and r['on'][1] == door and R.head(r['ids'][1]).get('parentname') == dn, f'the pole made a door: the end on it hangs on the door now: {r and r["on"]}')
    R.click3((400, -8, g + 100))
    info = ed.call(cmd='brush', op='info')
    check(info.get('carried') == 0, f'the door card counts no rope end as a thing inside: {info.get("carried")} {info.get("carried_ids")}')
    print(ed.shot('15_door_card'))
    R.cclick('mech:name', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Ворота'}, {'key': 'Enter'}, frames=10)
    dn2 = R.head(door).get('targetname')
    check(dn2 and dn2 != dn and R.head(r1['ids'][1]).get('parentname') == dn2 and R.head(r4['ids'][1]).get('parentname') == dn2,
          f'the door renamed: both ends on it follow the name: {dn} → {dn2}')
    ed.key('Escape')

    # only the door copied: the ropes stay, none is copied
    n0 = len(ropes())
    R.click3((400, -8, g + 100))
    R.ctrl('d')
    d1 = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(d1 and d1 != door and R.head(d1).get('classname') == 'func_door' and len(ropes()) == n0, f'Ctrl+D of the door alone: a second door {d1}, no rope copied: {len(ropes())} ropes')
    R.ctrl('z')
    ed.key('Escape')

    # both poles copied: both ropes between them copied, each hanging on the copies
    R.click3((0, -8, g + 100))
    R.click3((400, -8, g + 100), shift=True)
    check(len(R.picked()) == 2, f'both poles picked: {R.picked()}')
    keep = {x['ids'][0] for x in ropes()}
    R.ctrl('d')
    new = [x for x in ropes() if x['ids'][0] not in keep]
    owners = {R.owner(b).get('id') for b in R.picked()}
    doors = [i for i in owners if i and i != door and R.head(i).get('classname') == 'func_door']
    door2 = doors[0] if len(doors) == 1 else None
    d2n = R.head(door2).get('targetname') if door2 else None
    check(len(new) == 2 and door2, f'Ctrl+D of both poles: both ropes copied: {len(new)}, a second door {door2}')
    for x in new:
        hs = [R.head(i) for i in x['ids']]
        names = [h.get('targetname') for h in hs]
        check(x['on'][1] == door2 and x['on'][0] not in (pole1, None) and hs[1].get('parentname') == d2n and hs[0].get('NextKey') == names[1]
              and not set(names) & {R.head(i).get('targetname') for y in ropes() if y['ids'][0] in keep for i in y['ids']},
              f'the copied rope hangs on the copies, parented to the new door, its own chain: {x["on"]} {hs[1].get("parentname")} {names}')
    print(ed.shot('15_copied_both'))
    ci = ed.call(cmd='brush', op='info')
    check(ci.get('carried') == 0, f'the copy counts no rope node as a thing inside: {ci.get("carried")} {ci.get("carried_ids")}')
    R.ctrl('z')
    check(len(ropes()) == n0, 'one undo: the copies gone')
    ed.key('Escape')

    # the door mirrored: the end stays on it
    R.click3((400, -8, g + 100))
    end_before = rope_with(R1)['points'][1]
    ed.wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    if ed.wait_rect('arrange:sel.mirror_x'):
        ed.click('arrange:sel.mirror_x', frames=10)
    r = rope_with(R1)
    check(r and r['on'][1] == door and R.head(r['ids'][1]).get('rh_rope_on', '').split()[0] == str(door), f'mirrored: the end still on the door: {r and r["on"]} {r and r["points"][1]} (was {end_before})')
    R.ctrl('z')
    ed.key('Escape')

    # the door deleted: the ends stay where they were and hang on nothing; one undo brings back both
    R.click3((400, -8, g + 100))
    e1, e4 = rope_with(R1)['points'][1], rope_with(r4['ids'][0])['points'][1]
    ed.key('Delete', frames=10)
    R.wait(lambda: not R.head(r1['ids'][1]).get('rh_rope_on'), 5)
    h1, h4 = R.head(r1['ids'][1]), R.head(r4['ids'][1])
    check(not h1.get('rh_rope_on') and not h1.get('parentname') and not h4.get('rh_rope_on') and not h4.get('parentname'), f'the door deleted: its ends hang on nothing: {h1} {h4}')
    check(near(rope_with(R1)['points'][1], e1, 0.01) and near(rope_with(r4['ids'][0])['points'][1], e4, 0.01), 'the ends stay where they were')
    bents = R.draft()
    if bents:
        named = {e['kv'].get('targetname') for e in bents if e['kv'].get('targetname')}
        orphans = [(e['kv'].get('classname'), e['kv'].get('parentname')) for e in bents if e['kv'].get('parentname') and e['kv']['parentname'] not in named]
        check(not orphans, f'BSP: no parent pointing to a name that is gone: {orphans}')
        check(not any(e['kv'].get('parentname') == dn2 for e in bents), 'BSP: no rope parented to the deleted door')
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    R.ctrl('z')
    R.wait(lambda: R.head(r1['ids'][1]).get('rh_rope_on'), 5)
    h1 = R.head(r1['ids'][1])
    check(R.head(door).get('classname') == 'func_door' and (h1.get('rh_rope_on') or '').split()[:1] == [str(door)] and h1.get('parentname') == dn2, f'one undo: the door and the end on it back: {h1.get("rh_rope_on")} {h1.get("parentname")}')
    ed.key('Escape')

    # 13. rope chains from a real map read as ropes, stay as written; an edit rewrites only that chain
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    real = open(REAL, encoding='utf-8', errors='replace').read()
    fb = rope_blocks(real)
    check(len(fb) >= 4, f'rope entities in a copy of a real map: {len(fb)}')
    # moved into this small map as they lie to each other; every other key as the real map has it
    o0 = vec(re.search(r'"origin" "([^"]+)"', fb[0]).group(1))
    off = [0 - o0[0], 900 - o0[1], g + 150 - o0[2]]
    fb = [re.sub(r'"origin" "([^"]+)"', lambda m: '"origin" "' + ' '.join(f'{v + d:g}' for v, d in zip(vec(m.group(1)), off)) + '"', b) for b in fb]
    starts = {}
    for b in fb:
        kv = dict(re.findall(r'"([^"]+)" "([^"]*)"', b))
        starts[kv.get('targetname')] = kv
    text = open(R.path, encoding='utf-8').read()
    cut = blocks(text)
    last = max(i for i, (n, _) in enumerate(cut) if n in ('entity', 'world'))
    pos = text.index(cut[last][1]) + len(cut[last][1])
    text = text[:pos] + '\n' + '\n'.join(fb) + text[pos:]
    open(R.path, 'w', encoding='utf-8').write(text)
    R.reopen()
    foreign = [x for x in ropes() if not x['ours']]
    def same(x):
        k = starts.get(R.head(x['ids'][0]).get('targetname'), {})
        return x['slack'] == float(k.get('Slack', 0)) and x['width'] == float(k.get('Width', 2)) and x['material'] == k.get('RopeMaterial')
    bad = [x['ids'] for x in foreign if not same(x)]
    check(sum(len(x['ids']) for x in foreign) == len(fb) and not bad, f'they read as {len(foreign)} ropes over all {len(fb)} entities, each with the numbers of its file: {bad[:4]}')
    print('  kinds:', sorted({(x['kind'], x['slack'], x['width']) for x in foreign}))
    f0 = foreign[0] if foreign else None
    if f0:
        a, b = f0['points']
        m = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2 - f0['sag'][0]]
        d = math.dist(a[:2], b[:2])
        R.cam([m[0] - (b[1] - a[1]) / d * 260, m[1] + (b[0] - a[0]) / d * 260, m[2] + 40], [6, math.degrees(math.atan2(-(b[0] - a[0]), (b[1] - a[1])))])
        # the camera looks across the rope's middle
        print(ed.shot('13_foreign'))
        R.click3(m)
        check(selected() == sorted(f0['ids']) and ed.rect('rope:summary'), f'a click takes the foreign rope, its card: {selected()} {f0["ids"]}')
        print(ed.shot('13_foreign_selected'))
        ed.key('Escape')
        R.cam(*cam_main)
        R.click3(mid)
        R.cclick('rope:wind', frames=8)
        R.save()
        t3 = open(R.path, encoding='utf-8').read()
        check(all(x in t3 for x in fb), 'our rope edited and saved: every foreign rope entity as written')
        R.cam([m[0] - (b[1] - a[1]) / d * 260, m[1] + (b[0] - a[0]) / d * 260, m[2] + 40], [6, math.degrees(math.atan2(-(b[0] - a[0]), (b[1] - a[1])))])
        R.click3(m)
        R.cclick('rope:kind:wire', frames=8)
        R.save()
        t4 = open(R.path, encoding='utf-8').read()
        names0 = {R.head(i).get('targetname') for i in f0['ids']}
        mine = [x for x in fb if re.search(r'"targetname" "([^"]+)"', x).group(1) in names0]
        rest = [x for x in fb if x not in mine]
        check(all(x in t4 for x in rest) and not any(x in t4 for x in mine), f'«Провод» on one of them: its {len(mine)} entities rewritten, the other {len(rest)} as written')
        fc = [x['kv'] for x in vmf_ents(t4) if x['kv'].get('targetname') in names0]
        check(len(fc) == 2 and all(x.get('RopeMaterial') == 'cable/cable.vmt' and x.get('Slack') == '8' for x in fc) and 'rh_rope' not in fc[0], f'it is a wire now, the rest of its keys kept: {fc}')
        ed.key('Escape')

    # 16. chains made oddly elsewhere: a ring, a fork, one name twice; shown as they are, only to look at
    R.save()
    t5 = open(R.path, encoding='utf-8').read()

    def ent(i, cls, name, nxt, at):
        nk = f'\t"NextKey" "{nxt}"\n' if nxt else ''
        return f'entity\n{{\n\t"id" "{i}"\n\t"classname" "{cls}"\n\t"targetname" "{name}"\n{nk}\t"Slack" "0"\n\t"Width" "3"\n\t"RopeMaterial" "cable/cable.vmt"\n\t"origin" "{at[0]:g} {at[1]:g} {at[2]:g}"\n}}\n'
    z = g + 120
    odd = [ent(98001, 'move_rope', 'ring_a', 'ring_b', (-300, 400, z)), ent(98002, 'keyframe_rope', 'ring_b', 'ring_c', (-100, 400, z)),
           ent(98003, 'keyframe_rope', 'ring_c', 'ring_a', (-200, 400, z + 100)),
           ent(98011, 'move_rope', 'fork_a', 'fork_c', (100, 400, z)), ent(98012, 'move_rope', 'fork_b', 'fork_c', (100, 400, z + 100)),
           ent(98013, 'keyframe_rope', 'fork_c', '', (300, 400, z + 50))]
    cut = blocks(t5)
    last = max(i for i, (n, _) in enumerate(cut) if n in ('entity', 'world'))
    pos = t5.index(cut[last][1]) + len(cut[last][1])
    open(R.path, 'w', encoding='utf-8').write(t5[:pos] + '\n' + ''.join(odd) + t5[pos:])
    R.reopen()
    ring = rope_with(98001)
    fork = rope_with(98011)
    check(ring and ring['odd'] and sorted(ring['ids']) == [98001, 98002, 98003] and len(ring['spans']) == 3, f'a ring with no start: read as one rope, all three spans drawn: {ring and (ring["ids"], ring["spans"])}')
    check(fork and fork['odd'] and sorted(fork['ids']) == [98011, 98012, 98013] and len(fork['spans']) == 2, f'a node named by two: one rope, both spans: {fork and (fork["ids"], fork["spans"])}')
    R.cam([-200, 100, z + 50], [0, 90])
    print(ed.shot('16_odd'))
    R.click3((-200, 400, z))
    check(selected() == [98001, 98002, 98003] and ed.rect('rope:odd') and not ed.rect('rope:slack'), f'a click takes the ring; its card only shows it: {selected()}')
    print(ed.shot('16_odd_card'))
    ed.key('Escape')
    R.cam(*cam_main)
    R.click3(mid)
    R.cclick('rope:wind', frames=8)
    R.save()
    t6 = open(R.path, encoding='utf-8').read()
    check(all(b in t6 for b in odd), 'another rope edited and saved: the odd chains as written')

    # 14. two hundred ropes in view: the frame time
    R.cam([500, -900, g + 420], [18, 90])

    def frames(tag):
        """Three windows of the view turned with the right button held (a still view is not redrawn), each from
        the same camera; the median."""
        runs = []
        v = ed.rect('view') or [100, 40, 1180, 870]
        c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        for _ in range(3):
            R.cam([500, -900, g + 420], [18, 90])
            ed.inp({'move': c}, {'wait': 2}, {'press': 'right'}, {'wait': 2})
            ed.call(cmd='perf', reset=True)
            t0, k = time.time(), 0
            while time.time() - t0 < 4:
                ed.inp({'drag': {'to': [c[0] + (60 if k % 2 == 0 else -60), c[1]], 'frames': 20}})
                k += 1
            r = ed.call(cmd='perf', reset=True)
            ed.inp({'release': 'right'}, {'wait': 3})
            if r.get('ms_avg') is not None:
                runs.append(r)
        if not runs:
            check(False, f'{tag}: frames were timed')
            return {'fps': 0, 'ms_avg': 1e9, 'ms_p99': 1e9, 'ms_max': 1e9, 'frames': 0}
        p = {k: sorted(r[k] for r in runs)[len(runs) // 2] for k in ('fps', 'ms_avg', 'ms_p99', 'ms_max', 'frames')}
        print(f'{tag}: {p["fps"]} fps, avg {p["ms_avg"]} ms, p99 {p["ms_p99"]} ms, max {p["ms_max"]} ms over {p["frames"]} frames (median of {len(runs)})')
        return p

    base = frames('without the street')
    for row in range(20):
        for col in range(10):
            x, y = -600 + col * 220, 200 + row * 70
            ed.call(cmd='mech', op='rope', kind='wire', pts=[[x, y, g + 150], [x + 220, y, g + 150]])
    info = ed.call(cmd='mech', op='ropes')
    check(len(info['ropes']) >= 200 + len(before_ropes) and info['drawn'] == len(info['ropes']), f'{len(info["ropes"])} ropes, {info["drawn"]} drawn in {info["parts"]} parts')
    ed.key('Escape')
    ed.settle(10)
    print(ed.shot('14_street'))
    street = frames('with 200 more ropes')
    print(f'rebuilding every rope after one more: {info["build_ms"]} ms')
    check(street['ms_avg'] <= base['ms_avg'] * 1.15 + 1.0 and street['ms_p99'] <= base['ms_p99'] * 1.25 + 2.0,
          f'the frame time holds: avg {base["ms_avg"]} → {street["ms_avg"]} ms, p99 {base["ms_p99"]} → {street["ms_p99"]} ms')
    check(info['build_ms'] is not None and info['build_ms'] < 30, f'one more rope redraws all of them in {info["build_ms"]} ms')
except Exception as e:
    import traceback
    traceback.print_exc()
    check(False, f'the check ran to the end: {e!r}')
finally:
    R.done()
