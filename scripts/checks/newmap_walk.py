"""A beginner's walk through maps made elsewhere, by input: the .vmf dragged into the window, a look around, one prop
picked with a click and carried, a sculpt stroke where the map has displacements, Ctrl+S, the map opened again,
the saved file compared with the original (only the touched prop and displacement may differ), «Собрать» →
«Черновик». Everything runs on sandbox copies. Prints a findings list (slow open, refusals, what the log says).
Usage: newmap_walk.py [scale] [name ...]"""
import difflib, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

GS = 'C:/Users/user/Desktop/gmod-server/maps_src/bremergard/release_duskfall/inputs'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/gamemodes/terrortown/mapexamples'
MAPS_IN = {
    'traitorcheck': GAME + '/ttt_traitorcheck.vmf',
    'mines': GS + '/mines/maps/gm_wildwest2_mines_d.vmf',
    'temple': GS + '/temple/maps/rp_ruined_forest_temple_d.vmf',
}
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
names = sys.argv[2:] or list(MAPS_IN)
WALK = W + '/walk'
LOG = W + '/lad/RustyHammer/rusty-hammer.log'
FIND = []


def find(name, what):
    FIND.append((name, what))
    print('FINDING', name, what)


def until(f, timeout, step=0.3):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(step)
    return None


def log():
    return open(LOG, encoding='utf-8', errors='replace').read() if os.path.exists(LOG) else ''


def centre(e):
    # view_rect is in UI points; the pointer report tells how they map to input pixels
    e.inp({'move': [400, 300]}, frames=4)
    u = e.ui()
    k = 400 / u['pointer'][0] if u.get('pointer') else 1.0
    r = u['view_rect']
    return [(r[0] + r[2]) / 2 * k, (r[1] + r[3]) / 2 * k]


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    return until(lambda: (lambda s: s if not s['busy'] and not s['unsaved'] else None)(e.call(cmd='status')), 120, 0.2)


def aim(e, at, dist, pitch, yaw):
    p, y = math.radians(pitch), math.radians(yaw)
    d = (math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p))
    e.call(cmd='camera', pos=[at[0] - d[0] * dist, at[1] - d[1] * dist, at[2] - d[2] * dist], ang=[pitch, yaw])
    e.settle(8)


def blocks(text):
    """Line index → id of the innermost solid/entity around it."""
    out, stack, kinds = [], [], []
    pending = None
    for line in text.split('\n'):
        s = line.strip()
        if s in ('solid', 'entity', 'side', 'dispinfo', 'editor', 'connections', 'world', 'group', 'visgroup', 'cameras',
                 'camera', 'cordon', 'cordons', 'versioninfo', 'visgroups', 'viewsettings', 'hidden') or (s and not s.startswith('"') and s not in ('{', '}') and not s.startswith('//')):
            pending = s
        elif s == '{':
            stack.append([pending, None])
            pending = None
        elif s == '}':
            if stack:
                stack.pop()
        elif s.startswith('"id"') and stack and stack[-1][1] is None:
            stack[-1][1] = s.split('"')[3]
        owner = next(((k, i) for k, i in reversed(stack) if k in ('solid', 'entity')), None)
        top = stack[0][0] if stack else None
        out.append(owner or (top, None))
    return out


def diff_owners(a, b):
    la, lb = a.split('\n'), b.split('\n')
    own = blocks(a)
    changed = set()
    for tag, i1, i2, j1, j2 in difflib.SequenceMatcher(None, la, lb, autojunk=False).get_opcodes():
        if tag == 'equal':
            continue
        for i in range(i1, max(i2, i1 + 1)):
            changed.add(own[min(i, len(own) - 1)])
    return changed


def walk(name, src):
    os.makedirs(WALK, exist_ok=True)
    path = f'{WALK}/{os.path.basename(src)}'
    shutil.copyfile(src, path)
    orig = open(path, 'rb').read()
    shutil.rmtree(W + '/lad', ignore_errors=True)
    shutil.rmtree(W + '/out', ignore_errors=True)
    os.makedirs(W + '/lad/RustyHammer', exist_ok=True)
    open(W + '/settings.json', 'w').write('{"tour_done": true}')
    open(W + '/lad/RustyHammer/help_seen', 'w').write('1')
    tag = f'nmw{name[:4]}{int(scale * 10)}'
    e = Ed(tag, scale=scale)
    touched = set()
    try:
        until(lambda: e.rect('start:about'), 60)
        e.settle(6)
        # dragged from Explorer onto the start screen
        t0 = time.time()
        e.inp({'move': [700, 400]}, {'drag_file': path}, {'drop': path}, frames=4)
        e.wait_loaded(600)
        until(lambda: not e.call(cmd='status').get('busy'), 600)
        t_open = time.time() - t0
        print(f'{name}: opened in {t_open:.1f} s')
        if t_open > 10:
            find(name, f'open took {t_open:.0f} s')
        e.settle(30)
        print(e.shot(f'{name}_opened'))
        st = e.call(cmd='status')
        print(f'{name}: status {dict((k, st.get(k)) for k in ("unsaved", "selected", "undo"))}; camera {e.call(cmd="camera")}; notice {e.call(cmd="foreign").get("items")}')
        if st.get('unsaved'):
            find(name, 'the map shows as changed right after opening')

        # look around: right button turns the view, W flies forward
        c = centre(e)
        e.inp({'move': c}, {'press': 'right'}, {'drag': {'to': [c[0] + 160, c[1] + 40], 'frames': 20}},
              {'key_down': 'W'}, {'wait': 30}, {'key_up': 'W'}, {'release': 'right'}, frames=6)
        print(e.shot(f'{name}_look'))

        # one prop: fly in front of it, click it, carry it by its handle
        props = [x for x in e.call(cmd='list', limit=20000).get('entities') or [] if x['class'].startswith('prop_') and x.get('model')]
        print(f'{name}: {len(props)} props listed; one looks like {props[:1]}')
        moved = None
        for p in (lambda s: s[len(s) // 3:] + s[:len(s) // 3])(sorted(props, key=lambda x: x['id']))[:12]:
            o = p['origin']
            for yaw in (0, 90, 180, 270):
                aim(e, o, 160, 25, yaw)
                e.click_at(*c, frames=8)
                sel = [x for x in e.call(cmd='list', selected=True, limit=5).get('entities') or [] if x['id'] == p['id']]
                if sel:
                    break
                e.key('Escape', frames=3)
            if not sel:
                continue
            h = e.call(cmd='ui').get('handles') or {}
            if not h.get('centre'):
                find(name, f'prop {p["id"]} picked but shows no handle')
                continue
            a = h['centre']
            e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [a[0] + 50, a[1] + 20], 'frames': 12}},
                  {'wait': 4}, {'release': 'left'}, frames=6)
            o2 = next((x['origin'] for x in e.call(cmd='list', selected=True, limit=5).get('entities') or [] if x['id'] == p['id']), None)
            print(f'{name}: prop {p["id"]} {p.get("class")} {p.get("model")} from {o} to {o2}')
            if o2 and o2 != o:
                moved = (p['id'], o, o2)
                print(e.shot(f'{name}_moved'))
                touched.add(('entity', str(p['id'])))
                break
            e.key('Escape', frames=3)
        e.key('Escape', frames=3)
        if not moved:
            find(name, 'no prop could be picked with a click and carried (12 tried from 4 sides)')

        # a sculpt stroke on a displacement, if there is one
        text = orig.decode('utf-8', 'replace')
        starts = re.findall(r'"startposition" "\[([-\d.e]+) ([-\d.e]+) ([-\d.e]+)\]"', text)
        if starts:
            x, y, z = (float(v) for v in starts[len(starts) // 2])
            undo0 = e.call(cmd='status')['undo']
            e.click('tool:Лепить', frames=6)
            if e.ui().get('tool') != 'Terrain':
                find(name, f'«Лепить» did not open the sculpt tool: {e.ui().get("tool")}')
            at = None
            for dx, dy in ((64, 64), (128, 128), (32, 32), (192, 64)):
                aim(e, (x + dx, y + dy, z), 700, 50, 45)
                e.inp({'move': [c[0] + 2, c[1]]}, {'move': c}, frames=6)
                at = (e.ui().get('terrain_tool') or {}).get('at')
                if at is not None:
                    break
            if at is None:
                find(name, 'the sculpt brush finds no ground over a displacement')
            else:
                e.call(cmd='input', steps=[{'move': [c[0] - 30, c[1]]}, {'wait': 2}, {'press': 'left'},
                                           {'drag': {'to': [c[0] + 30, c[1]], 'frames': 30}}, {'wait': 4}, {'release': 'left'}])
                e.settle(10)
                undo1 = e.call(cmd='status')['undo']
                print(f'{name}: sculpt at {at}, undo {undo0} → {undo1}')
                if undo1 != undo0 + 1:
                    find(name, f'the sculpt stroke made {undo1 - undo0} undo steps')
                print(e.shot(f'{name}_sculpt'))
            e.key('Escape', frames=4)

        t0 = time.time()
        s = save(e)
        print(f'{name}: saved in {time.time() - t0:.1f} s')
        if not s:
            find(name, 'Ctrl+S did not finish in 120 s')
        print(e.shot(f'{name}_saved'))
        tail = log()
    finally:
        e.stop()

    after = open(path, 'rb').read()
    owners = diff_owners(orig.decode('utf-8', 'replace'), after.decode('utf-8', 'replace'))
    world_solids = {o for o in owners if o[0] == 'solid'}
    other = {o for o in owners if o not in touched and o[0] != 'solid'}
    print(f'{name}: {len(orig)} → {len(after)} bytes; changed blocks: {sorted(owners, key=str)[:20]}')
    if other:
        find(name, f'saving changed more than the touched prop: {sorted(other, key=str)[:8]}')
    if starts and not world_solids:
        find(name, 'the sculpt stroke is not in the saved file')
    if len(world_solids) > 12:
        find(name, f'{len(world_solids)} solids changed by one stroke')

    e = Ed(tag + 'b', scale=scale, args=[path])
    try:
        t0 = time.time()
        e.wait_loaded(600)
        until(lambda: not e.call(cmd='status').get('busy'), 600)
        print(f'{name}: reopened in {time.time() - t0:.1f} s')
        e.settle(20)
        if moved:
            m = moved[2]
            near = e.call(cmd='list', min=[v - 2 for v in m], max=[v + 2 for v in m], limit=20).get('entities') or []
            o2 = next((x['origin'] for x in near if x['id'] == moved[0]), None)
            if o2 != moved[2]:
                find(name, f'after reopening the prop is at {o2}, saved at {moved[2]}')
        e.click('tool:Собрать', frames=10)
        if not until(lambda: e.rect('build:go'), 30):
            find(name, 'no build dialog')
        else:
            e.click('build:mode:draft')
            print(e.shot(f'{name}_dialog'))
            e.click('build:go', frames=10)
            refused = e.rect('build:refused')
            if refused:
                find(name, f'draft refused: {log().splitlines()[-1]}')
                print(e.shot(f'{name}_refused'))
            else:
                t0 = time.time()
                job = until(lambda: (lambda j: j if j and not j['running'] else None)(e.call(cmd='compile', op='status')['job']), 1200, 1.0)
                print(f'{name}: draft in {time.time() - t0:.0f} s: {job and (job["exit"], job["error"], job.get("done"))}')
                if not job or job['exit'] != 0:
                    find(name, f'draft failed: {job and job["error"]}')
                print(e.shot(f'{name}_built'))
        tail = log()
    finally:
        e.stop()
    for l in tail.splitlines():
        if re.search(r'ошиб|не удал|не найден|error|panic|warn|пропущ', l, re.I):
            print(f'{name} log: {l[:300]}')


install_copy()
for n in names:
    try:
        walk(n, MAPS_IN[n])
    except Exception as ex:
        find(n, f'walk stopped: {ex!r}')
print('FINDINGS:')
for n, w in FIND:
    print(f'  {n}: {w}')
