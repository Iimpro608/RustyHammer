"""More ground, as a beginner adds it: «Добавить землю…» on the ground's card puts a piece «Справа» edge to edge with
it (the sky box grows round both); «Ярусом ниже» makes a tier of its own — a sealed sky box under the first one,
apart from it, with an arrival point in it; «Указать мышью» moves an outline with the mouse that sticks to the edge,
corner and height of the ground near it and is laid by a click. Each is one undo step; save → reopen is the same
file; a draft build has no leak, every square is in the BSP, and no cluster of one tier sees a cluster of the other.

usage: tiers_add.py   env TER_SB (sandbox), TER_EXE (editor), TER_PORT, TER_SCALE (UI scale)"""
import os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from tierlib import *  # noqa: F401,F403
import newmap_bsp as B

MAPS = W + '/maps'
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tad{int(scale * 100)}'


def skies(text):
    """Outsides of the sky boxes: groups of TOOLSSKYBOX slabs that touch, lowest first."""
    # the slabs of sky and the nodraw floor under the ground: the whole wall of a box
    slabs = [box(b) for b in solids(text).values() if ('TOOLS/TOOLSSKYBOX' in b or b.count('TOOLS/TOOLSNODRAW') == 6) and 'dispinfo' not in b]
    groups = []
    for s in slabs:
        hit = [g for g in groups if any(all(s[0][a] <= o[1][a] and o[0][a] <= s[1][a] for a in range(3)) for o in g)]
        g = [s] + [x for h in hit for x in h]
        groups = [x for x in groups if x not in hit] + [g]
    out = [([min(b[0][a] for b in g) for a in range(3)], [max(b[1][a] for b in g) for a in range(3)]) for g in groups]
    return sorted(out, key=lambda b: b[0][2])


def open_add(e, at):
    take_ground(e, at)
    click(e, 'ground:addland', frames=8)
    return wait_rect(e, 'ground:add:window', 5) is not None


os.makedirs(SHOTS, exist_ok=True)
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
if os.path.exists(f'{W}/settings.json'):
    os.remove(f'{W}/settings.json')
e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS, 'WF_WINDOW': '1280x800'}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='ярусы', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(6)
    calm(e)
    MAP['path'] = e.call(cmd='app', op='state').get('map')
    t0 = text_of(save(e))
    g0 = ground_ids(t0)
    check(len(g0) == 64 and len(skies(t0)) == 1, f'a small map: {len(g0)} squares, {len(skies(t0))} sky box')

    # ---------------------------------------------------------------- beside: «Справа», the same size
    e.call(cmd='camera', pos=[2000, -6000, 4200], ang=[40, 90])
    e.settle(10)
    check(open_add(e, (0, -1000, 0)), 'the card opens «Добавить землю»')
    print(e.shot('window'))
    audit(e, 'window', ['ground:add:box'])
    click(e, 'ground:add:place:east', frames=4)
    click(e, 'ground:add:yes', frames=12)
    s = gs(e)
    check(rects(e).get('ground:add:window') is None, 'the window closes after laying')
    check(s.get('piece') == {'lo': [-2048.0, -2048.0], 'hi': [6144.0, 2048.0]}, f'one piece twice as long, selected: {s.get("piece")}')
    check(last_label(e) == 'Добавить землю', f'one undo step ({last_label(e)})')
    t1 = text_of(save(e))
    g1 = ground_ids(t1)
    check(len(g1 - g0) == 64 and g0 <= g1, f'64 new squares, the old kept ({len(g1 - g0)} new)')
    sk = skies(t1)
    check(len(sk) == 1 and sk[0][1][0] == 6160.0 and sk[0][0][0] == -2064.0, f'one sky box round both: {sk}')
    print(e.shot('beside'))
    ctrl(e, 'z')
    check(text_of(save(e)) == t0, 'Ctrl+Z: the file as before')
    ctrl(e, 'y')
    check(text_of(save(e)) == t1, 'Ctrl+Y: the new ground again')

    # ---------------------------------------------------------------- a tier below
    check(open_add(e, (0, -1000, 0)), 'the window again')
    click(e, 'ground:add:place:below', frames=4)
    print(e.shot('tier_window'))
    click(e, 'ground:add:yes', frames=12)
    check(last_label(e) == 'Новый ярус', f'one undo step «Новый ярус» ({last_label(e)})')
    t2 = text_of(save(e))
    sk = skies(t2)
    check(len(sk) == 2, f'two sky boxes: {sk}')
    if len(sk) == 2:
        gap = sk[1][0][2] - sk[0][1][2]
        check(gap >= 256, f'the boxes are apart by {gap:.0f} units')
    check('info_teleport_destination' in t2 and '"tier2"' in t2, 'an arrival point in the new tier')
    n2 = len(ground_ids(t2)) - len(g1)
    check(n2 == 128, f'the tier has the ground of the selected piece: {n2} squares')
    e.call(cmd='camera', pos=[2000, -9000, -2000], ang=[25, 90])
    e.settle(12)
    print(e.shot('tier'))

    # ---------------------------------------------------------------- a crossing between the tiers
    e.call(cmd='camera', pos=[2000, -6000, 4200], ang=[40, 90])
    e.settle(10)
    take_ground(e, (0, -1000, 0))
    check(wait_rect(e, 'ground:link', 5) is not None, 'with two tiers the card offers a crossing')
    click(e, 'ground:link', frames=12)
    check(last_label(e) == 'Переход между ярусами', f'one undo step ({last_label(e)})')
    t2 = text_of(save(e))
    zones = re.findall(r'"classname" "trigger_teleport".*?"target" "([^"]+)"', t2, re.S)
    dests = re.findall(r'"classname" "info_teleport_destination"\s*\n\s*"targetname" "([^"]+)"', t2)
    check(len(zones) == 2 and all(z in dests for z in zones), f'two zones, each aimed at an arrival point: {zones} → {dests}')
    print(e.shot('crossing'))

    # ---------------------------------------------------------------- by mouse: sticks to the north edge
    e.call(cmd='camera', pos=[2000, 1500, 12000], ang=[89.9, 90])
    e.settle(12)
    check(open_add(e, (0, -1000, 0)), 'the window for the mouse')
    click(e, 'ground:add:place:north', frames=4)
    click(e, 'ground:add:mouse', frames=6)
    # the outline half over the ground, a little low: it moves out onto the north edge at the ground's height
    p = px(e, (1140, 2048 + 1600, -60))
    e.inp({'move': p}, {'sleep': 300}, frames=10)
    e.settle(6)
    a = gs(e).get('adding') or {}
    gh = a.get('ghost') or {}
    check(a.get('placing') and gh and gh.get('stuck', 0) >= 1 and gh['lo'][1] == 2048.0 and gh['z'] == 0.0 and not gh.get('why'),
          f'the outline sticks to the edge at its height: {gh}')
    check(wait_rect(e, 'ground:add:hint', 3) is not None, 'a hint says it stuck')
    print(e.shot('stick'))
    e.inp({'click': 'left'}, {'sleep': 300}, frames=12)
    check(last_label(e) == 'Добавить землю', f'a click lays it ({last_label(e)})')
    t3 = text_of(save(e))
    new = ground_ids(t3) - ground_ids(t2)
    s3 = solids(t3)
    ys = sorted({box(s3[k])[0][1] for k in new})
    tops = {box(s3[k])[1][2] for k in new}
    check(new and ys[0] == 2048.0 and tops == {0.0}, f'laid north of the edge at height 0: {len(new)} squares from y {ys[:1]} tops {tops}')
    if (gs(e).get('adding') or {}).get('placing'):
        e.key('Escape', frames=4)

    # ---------------------------------------------------------------- «Небо…» on the card: the choice with pictures
    take_ground(e, (0, -1000, 0))
    click(e, 'ground:sky', frames=10)
    e.settle(20)
    cells = [k for k in rects(e) if k.startswith('world:sky:')]
    sky0 = re.search(r'"skyname" "([^"]*)"', t3).group(1)
    if not cells:
        print('NOT COVERED: no skies in the connected games, the choice is empty')
        print('  ground:sky', rects(e).get('ground:sky'), 'card:view', rects(e).get('card:view'))
        print(e.shot('sky_missing'))
        check(wait_rect(e, 'world:sky_pick', 3) is not None, '«Небо…» opens the sky choice')
    else:
        print(e.shot('sky'))
        other = next(k for k in cells if k.split(':', 2)[2].lower() != sky0.lower())
        click(e, other, frames=10)
        t3b = text_of(save(e))
        sky1 = re.search(r'"skyname" "([^"]*)"', t3b).group(1)
        check(sky1.lower() == other.split(':', 2)[2].lower(), f'a picture click sets the sky: {sky0} → {sky1}')
        slabs = lambda t: sorted(box(b) for b in solids(t).values() if 'TOOLS/TOOLSSKYBOX' in b and 'dispinfo' not in b)
        check(slabs(t3b) == slabs(t3), 'the sky boxes stay as they were, sealed')
        t3 = t3b
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- save → reopen
    t4 = reopened(e)
    check(same_map(t4, t3), 'save → reopen → save from memory: the same map')


    # ---------------------------------------------------------------- a draft build
    to_select(e)
    click(e, 'tool:Собрать', frames=10)
    click(e, 'build:mode:draft', frames=4)
    click(e, 'build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = e.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0 and not job.get('error'), f'draft build ({ {k: job.get(k) for k in ("exit", "error", "why")} })')
    out = (job.get('finished') or {}).get('out')
    if out and os.path.exists(out):
        b = B.read(out)
        n = len(ground_ids(t4))
        check(b['dispinfo'] == n and b['sky_faces'] >= 10, f'BSP: {b["dispinfo"]}/{n} squares, {b["sky_faces"]} sky faces')
        sk = skies(t4)
        cross = cross_visible(out, (sk[0][1][2] + sk[1][0][2]) / 2)
        check(cross == 0, f'no cluster of one tier sees a cluster of the other ({cross} pairs)')
        ents = B.lump(open(out, 'rb').read(), 0).decode('latin1', errors='replace')
        check(ents.count('"trigger_teleport"') == 2 and ents.count('"info_teleport_destination"') >= 3, 'the crossings and arrival points are in the built map')
    else:
        check(False, f'the built map is there ({out})')
    print(e.shot('built'))
finally:
    e.stop()
finish()
