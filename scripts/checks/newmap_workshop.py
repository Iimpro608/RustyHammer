"""Workshop maps decompiled by BSPSource, walked by input on sandbox copies: dragged in on the start screen, a look
around and a short flight (frame rate), one prop and one block clicked and carried by the handle, a sculpt stroke
on a displacement, Ctrl+S, the saved file compared block by block with the original (only the touched blocks may
differ), the map opened again, «Собрать» → «Черновик». One JSON line per map goes to <W>/ws/results.jsonl.
Also asserted: «Текст сущностей» is never red (its true limit is unknown), the status reads «без изменений» right
after opening, overlay and decal names are written only near the camera or the cursor, a sculpt press just off the
ground says why by the cursor and still sculpts once dragged onto it, a failed draft says in words what happened.
Usage: newmap_workshop.py <scale> <map.vmf> ...
       newmap_workshop.py <scale> --plain <map.vmf> ...  (open and build the untouched map)
       newmap_workshop.py <scale> --drop <file>    (what the editor says when a .bsp / .gma is dragged in)"""
import json, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403


# the helpers below are newmap_walk's; that script runs its walk on import
def until(f, timeout, step=0.3):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(step)
    return None


def centre(e):
    """Where the camera looks: the middle of the window, not of the 3D view's free rectangle (the camera renders the
    whole window and the panels lie over it), in input pixels."""
    e.inp({'move': [400, 300]}, frames=4)
    u = e.ui()
    k = 400 / u['pointer'][0] if u.get('pointer') else 1.0
    r = u['view_rect']
    ws = (e.call(cmd='perf').get('window') or {}).get('size') or [1600, 900]
    c = [ws[0] / 2, ws[1] / 2]
    if not (r[0] * k < c[0] < r[2] * k and r[1] * k < c[1] < r[3] * k):
        raise RuntimeError(f'the camera axis {c} is not inside the 3D view {r} x{k}')
    return c


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    return until(lambda: (lambda s: s if not s['busy'] and not s['unsaved'] else None)(e.call(cmd='status')), 300, 0.2)


def aim(e, at, dist, pitch, yaw):
    p, y = math.radians(pitch), math.radians(yaw)
    d = (math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p))
    e.call(cmd='camera', pos=[at[0] - d[0] * dist, at[1] - d[1] * dist, at[2] - d[2] * dist], ang=[pitch, yaw])
    e.settle(8)


def blocks(text):
    """{(kind, id): exact text} for every entity and every solid of world (a brush entity's solids stay in it);
    the text between them goes under (top block name, n). Linear, so a 35 MB map is fine."""
    out, stack, pending, cur, n = {}, [], None, None, 0
    buf = []
    for line in text.split('\n'):
        s = line.strip()
        if s == '{':
            stack.append([pending, None])
            pending = None
        elif s == '}':
            if stack:
                stack.pop()
        elif s.startswith('"id"') and stack and stack[-1][1] is None:
            stack[-1][1] = s.split('"')[3]
        elif s and not s.startswith('"') and not s.startswith('//'):
            pending = s
        own = None
        if stack and stack[0][0] == 'entity':
            own = ('entity', stack[0][1])
        elif len(stack) >= 2 and stack[0][0] == 'world' and stack[1][0] == 'solid':
            own = ('solid', stack[1][1])
        elif len(stack) >= 3 and stack[0][0] == 'world' and stack[1][0] == 'hidden' and stack[2][0] == 'solid':
            own = ('solid', stack[2][1])
        if own is None and s == '}' and cur and cur[0] in ('entity', 'solid'):
            own = cur  # the closing brace of the block just ended
        if own != cur:
            if cur is not None:
                out.setdefault(cur, []).extend(buf)
            buf, cur = [], own
            if own is None:
                n += 1
                cur = ('between', f'_{n}')
        buf.append(line)
    if cur is not None:
        out.setdefault(cur, []).extend(buf)
    return {k: '\n'.join(v) for k, v in out.items()}


def diff_owners(a, b):
    """Blocks whose bytes differ, appeared or went; the text between blocks is compared as one piece."""
    A, B = blocks(a), blocks(b)
    ch = {k for k in set(A) | set(B) if k[0] != 'between' and A.get(k) != B.get(k)}
    rest = lambda d: '\n'.join(v for k, v in d.items() if k[0] == 'between')
    if rest(A) != rest(B):
        ch.add(('between', None))
    return ch

PUB = 'C:/Users/user/Desktop/RustyHammer/builds/dev'
WS = W + '/ws'
LOG = W + '/lad/RustyHammer/rusty-hammer.log'
scale = float(sys.argv[1])
args = sys.argv[2:]
# --plain: open, then build the untouched map (is a failure the map's own or ours?)
PLAIN = '--plain' in args
# the editor under test: WS_EXE, else the published build
args = [a for a in args if a != '--plain']


def log():
    return open(LOG, encoding='utf-8', errors='replace').read() if os.path.exists(LOG) else ''


def fresh():
    shutil.rmtree(W + '/lad', ignore_errors=True)
    shutil.rmtree(W + '/out', ignore_errors=True)
    os.makedirs(W + '/lad/RustyHammer', exist_ok=True)
    open(W + '/settings.json', 'w').write('{"tour_done": true}')
    open(W + '/lad/RustyHammer/help_seen', 'w').write('1')


def plain_solids(text):
    """Ids of func_detail solids of 4–12 sides, no displacement and no tool material. Detail never seals the map, so
    moving one cannot open it to the void; any world block may (a wall piece or the outer shell)."""
    detail = ''.join(m.group(0) for m in re.finditer(r'\nentity\r?\n\{\r?\n\t"id" "\d+"\r?\n\t"classname" "func_detail".*?\n\}', text, re.S))
    out = []
    for m in re.finditer(r'\n\tsolid\r?\n\t\{\r?\n\t\t"id" "(\d+)"(.*?)\n\t\}', detail, re.S):
        body = m.group(2)
        mats = re.findall(r'"material" "([^"]+)"', body)
        # decompiled brushes carry nodraw on their hidden sides; skip only all-tool brushes (clips, triggers, sky)
        if 'dispinfo' in body or not 4 <= len(mats) <= 12 or all(m.upper().startswith('TOOLS/') for m in mats):
            continue
        out.append(m.group(1))
    return out


def small_blocks(e, ids, want=10):
    """Boxes of world brushes as the editor sees them (BSPSource's plane points are not corners). Only to find where
    to look; the pick itself is a click."""
    out = []
    # spread over the whole list: neighbours in the file are often one roof's pieces, all hidden in the same detail
    step = max(1, len(ids) // 400)
    for sid in (lambda s: s[len(s) // 2:] + s[:len(s) // 2])(ids[::step])[:400]:
        ok, bi = e.try_call(cmd='brush', op='select', brush=int(sid))
        if not ok or not bi.get('bounds') or not bi['bounds'][0]:
            continue
        lo, hi = bi['bounds']
        size = [hi[k] - lo[k] for k in range(3)]
        # a small piece, one a newcomer would pick up and carry
        if all(16 <= s <= 256 for s in size):
            mid = [(lo[k] + hi[k]) / 2 for k in range(3)]
            if any(math.dist(mid, o[1]) < 512 for o in out):
                continue
            out.append((sid, mid, size))
            if len(out) >= want:
                break
    e.call(cmd='brush', op='clear')
    return out


def fps_sample(e, secs):
    vals = []
    t0 = time.time()
    while time.time() - t0 < secs:
        f = e.call(cmd='status').get('fps')
        if f:
            vals.append(f)
        time.sleep(0.25)
    return vals


def walk(src):
    name = os.path.splitext(os.path.basename(src))[0]
    R = {'map': name, 'scale': scale, 'findings': []}

    def find(what):
        R['findings'].append(what)
        print('FINDING', name, what, flush=True)

    os.makedirs(WS, exist_ok=True)
    path = f'{WS}/{name}.vmf'
    shutil.copyfile(src, path)
    orig = open(path, 'rb').read()
    R['mb'] = round(len(orig) / 2**20, 1)
    fresh()
    tag = f'ws{name[:6]}{int(scale * 10)}'
    touched = set()
    e = Ed(tag, scale=scale)
    try:
        until(lambda: e.rect('start:about'), 60)
        e.settle(6)
        t0 = time.time()
        e.inp({'move': [700, 400]}, {'drag_file': path}, {'drop': path}, frames=4)
        try:
            e.wait_loaded(900)
        except RuntimeError:
            st = e.call(cmd='status')
            R['opened'] = False
            R['open_error'] = st.get('error') or (e.ui().get('status_msg'))
            find(f'did not open in 900 s: {R["open_error"]}')
            print(e.shot('notopen'))
            return R
        until(lambda: not e.call(cmd='status').get('busy'), 900)
        R['open_s'] = round(time.time() - t0, 1)
        R['opened'] = True
        e.settle(30)
        st = e.call(cmd='status')
        R['load_s'] = st.get('load_s')
        R['counts'] = st.get('counts')
        R['brushes'] = e.call(cmd='brush', op='info').get('brushes')
        R['unsaved_after_open'] = st.get('unsaved')
        R['notice'] = e.call(cmd='foreign').get('items')
        saved = e.call(cmd='app', op='state').get('saved')
        R['saved_after_open'] = saved
        if saved:
            find(f'right after opening the map reads «сохранено {saved}»')
        lim = e.call(cmd='limits', refresh=True)
        ent = next((r for r in lim.get('rows') or lim.get('limits') or [] if r.get('id') == 'entdata'), None)
        R['entdata'] = ent and {k: ent.get(k) for k in ('estimate', 'last_build', 'limit', 'proven_up_to', 'level')}
        if not ent:
            find('no «Текст сущностей» row in the limits')
        elif ent.get('level') == 'over':
            find(f'«Текст сущностей» shows as over the limit: {R["entdata"]}')
        R['camera0'] = st.get('camera')
        R['shot_opened'] = e.shot('opened')
        if st.get('unsaved'):
            find('shows as changed right after opening')

        if PLAIN:
            e.stop()
            e = Ed(tag + 'b', scale=scale, args=[path])
            e.wait_loaded(900)
            until(lambda: not e.call(cmd='status').get('busy'), 900)
            e.click('tool:Собрать', frames=10)
            until(lambda: e.rect('build:go'), 30)
            e.click('build:mode:draft')
            e.click('build:go', frames=10)
            job = until(lambda: (lambda j: j if j and not j['running'] else None)(e.call(cmd='compile', op='status')['job']), 1800, 2.0)
            R['build'] = {'job': job}
            e.settle(10)
            R['shot_built'] = e.shot('plain_built')
            ru = ((job or {}).get('error') or {}).get('ru') or ''
            R['build_said'] = ru
            if job and job.get('exit') != 0 and (not ru or 'подробности в журнале' in ru):
                find(f'the failed build is not explained in words: {ru!r}')
            return R
        c = centre(e)
        # look around and fly: right button held, W for 3 s, frame rate read meanwhile
        e.call(cmd='input', steps=[{'move': c}, {'press': 'right'}, {'drag': {'to': [c[0] + 160, c[1] + 40], 'frames': 20}},
                                   {'key_down': 'W'}, {'wait': 400}])
        f = fps_sample(e, 3.0)
        e.inp({'key_up': 'W'}, {'release': 'right'}, frames=6)
        R['fps_fly'] = [min(f), round(sum(f) / len(f)), max(f)] if f else None
        R['shot_look'] = e.shot('look')
        R['outlines_drawn'] = e.call(cmd='foreign').get('drawn')
        if (R['outlines_drawn'] or {}).get('names', 0) > 12:
            find(f'{R["outlines_drawn"]["names"]} overlay and decal names over the view')
        R['perf'] = {k: v for k, v in (e.call(cmd='perf') or {}).items() if k in ('fps', 'frame_ms', 'p95_ms', 'max_ms', 'window')}

        # one prop: click it from up close, carry it by its handle
        props = [x for x in e.call(cmd='list', limit=50000).get('entities') or [] if x['class'].startswith('prop_') and x.get('model')]
        R['props_listed'] = len(props)
        moved = None
        for p in (lambda s: s[len(s) // 3:] + s[:len(s) // 3])(sorted(props, key=lambda x: x['id']))[:8]:
            o = p['origin']
            sel = []
            for yaw in (0, 90, 180, 270):
                aim(e, o, 160, 25, yaw)
                e.click_at(*c, frames=8)
                sel = [x for x in e.call(cmd='list', selected=True, limit=5).get('entities') or [] if x['id'] == p['id']]
                if sel:
                    break
                e.key('Escape', frames=3)
            if not sel:
                continue
            h = e.ui().get('handles') or {}
            if not h.get('centre'):
                continue
            a = h['centre']
            e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [a[0] + 50, a[1] + 20], 'frames': 12}},
                  {'wait': 4}, {'release': 'left'}, frames=6)
            o2 = next((x['origin'] for x in e.call(cmd='list', selected=True, limit=5).get('entities') or [] if x['id'] == p['id']), None)
            if o2 and o2 != o:
                moved = (p['id'], o, o2, p.get('model'))
                R['shot_prop'] = e.shot('prop_moved')
                touched.add(('entity', str(p['id'])))
                break
            e.key('Escape', frames=3)
        e.key('Escape', frames=3)
        R['prop_moved'] = moved
        if props and not moved:
            find('no prop could be clicked and carried (8 tried from 4 sides)')

        # one block: fly to a plain world brush, click it, carry it by its handle
        text = orig.decode('utf-8', 'replace')
        plain = plain_solids(text)
        plain_set = set(plain)
        cand = small_blocks(e, plain)
        R['plain_solids'] = [len(plain), len(cand)]
        block = None
        def small(bi):
            b = bi.get('bounds')
            # and detail, though the click takes what is in front
            detail = bool(bi.get('ids')) and all(str(i) in plain_set for i in bi['ids'])
            return bool(bi.get('selected')) and detail and b and b[0] and all(b[1][k] - b[0][k] <= 256 for k in range(3))

        for sid, mid, size in cand:
            # from above first; a block under a roof is reached level from one of its sides
            for pitch, yaw in ((30, 45), (30, 225), (0, 0), (0, 90), (0, 180), (0, 270)):
                aim(e, mid, max(size) * 1.6 + 64, pitch, yaw)
                e.click_at(*c, frames=8)
                bi = e.call(cmd='brush', op='info')
                # what the click takes is what is in front: a decompiled block is often under a roof or a detail
                # slab, and then that one is the newcomer's pick; only a piece small enough not to open the map counts
                if small(bi):
                    break
                e.key('Escape', frames=3)
            if not small(bi):
                continue
            ids = [str(i) for i in bi.get('ids') or []]
            h = e.ui().get('handles') or {}
            a = h.get('centre') or c
            ch0 = e.call(cmd='status').get('changed_brushes') or 0
            e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [a[0] + 60, a[1]], 'frames': 12}},
                  {'wait': 4}, {'release': 'left'}, frames=6)
            ch1 = e.call(cmd='status').get('changed_brushes') or 0
            if ch1 > ch0:
                # things standing on the block go with it («Брать с собой», on by default)
                carried = [str(i) for i in e.call(cmd='brush', op='info').get('carried_ids') or []]
                touched.update(('entity', i) for i in carried)
                block = {'carried': carried,'clicked_near': sid, 'selected': bi.get('selected'), 'ids': ids, 'changed_brushes': ch1,
                         'by_handle': bool(h.get('centre')), 'bounds_before': bi.get('bounds'),
                         'bounds_after': e.call(cmd='brush', op='info').get('bounds')}
                touched.update(('solid', i) for i in ids)
                R['shot_block'] = e.shot('block_moved')
                break
            e.key('Escape', frames=3)
        e.key('Escape', frames=3)
        R['block_moved'] = block
        if not block:
            find('no block could be clicked and carried (10 tried)')

        # a sculpt stroke on a displacement
        starts = re.findall(r'"startposition" "\[([-\d.e]+) ([-\d.e]+) ([-\d.e]+)\]"', text)
        # the playable ground first: patches near sky_camera belong to the 3D sky room
        sky = re.search(r'"origin" "([-\d.e]+) ([-\d.e]+) ([-\d.e]+)"\s*\n(?:\t"[^\n]*\n)*?\t"classname" "sky_camera"', text)
        if sky and os.environ.get('WS_SKYROOM') != '1':
            so = [float(v) for v in sky.groups()]
            play = [s for s in starts if math.dist([float(v) for v in s], so) > 3000]
            starts = play or starts
        R['displacements_in_vmf'] = len(starts)
        R['sculpt'] = None
        if starts:
            undo0 = e.call(cmd='status')['undo']
            # «Лепить» sits in the «Земля» group of the toolbar
            if not e.rect('tool:Лепить'):
                e.click('tool:Земля', frames=6)
            e.click('tool:Лепить', frames=6)
            at = None
            # several patches across the list: one may be a wall, under water or in the 3D sky room
            for k in range(8):
                x, y, z = (float(v) for v in starts[(len(starts) * (2 * k + 1)) // 16])
                for dx, dy in ((64, 64), (128, 128), (32, 32)):
                    aim(e, (x + dx, y + dy, z), 700, 50, 45)
                    e.inp({'move': [c[0] + 2, c[1]]}, {'move': c}, frames=6)
                    at = (e.ui().get('terrain_tool') or {}).get('at')
                    if at is not None:
                        break
                if at is not None:
                    break
            if at is None:
                find('the sculpt brush finds no ground over a displacement')
            else:
                # a press just off the ground, then onto it: the stroke must begin there, and the press be explained
                off = None
                for dx in (-30, -60, -120, -200, -320, 30, 60, 120, 200, 320):
                    e.inp({'move': [c[0] + dx, c[1]]}, frames=4)
                    u = e.ui()
                    # off the ground but still over the view: a press on a panel is not a sculpt press
                    if (u.get('terrain_tool') or {}).get('at') is None and not u.get('over_ui'):
                        off = dx
                        break
                start = [c[0] + off, c[1]] if off is not None else [c[0] - 30, c[1]]
                e.call(cmd='input', steps=[{'move': start}, {'wait': 2}, {'press': 'left'}, {'wait': 6}])
                said = until(lambda: e.rect('terrain:wheel_said'), 3) if off is not None else None
                if off is not None:
                    R['shot_sculpt_off'] = e.shot('sculpt_off')
                e.call(cmd='input', steps=[{'drag': {'to': [c[0] + 30, c[1]], 'frames': 30}}, {'wait': 4}, {'release': 'left'}])
                e.settle(10)
                undo1 = e.call(cmd='status')['undo']
                R['sculpt'] = {'at': at, 'undo_steps': undo1 - undo0, 'pressed_off_ground': off, 'said_by_cursor': bool(said)}
                if off is not None and not said:
                    find('a sculpt press off the ground says nothing by the cursor')
                R['shot_sculpt'] = e.shot('sculpt')
                if undo1 != undo0 + 1:
                    find(f'the sculpt stroke made {undo1 - undo0} undo steps')
            e.key('Escape', frames=4)

        t0 = time.time()
        s = save(e)
        R['save_s'] = round(time.time() - t0, 1)
        if not s:
            find('Ctrl+S did not finish in 120 s')
        R['shot_saved'] = e.shot('saved')
    finally:
        R['log_open'] = [l[:300] for l in log().splitlines() if re.search(r'ошиб|не удал|не найден|error|panic|warn|пропущ', l, re.I)][-30:]
        e.stop()

    after = open(path, 'rb').read()
    owners = diff_owners(orig.decode('utf-8', 'replace'), after.decode('utf-8', 'replace'))
    # a moved brush of func_detail and the like lives in its entity's block
    for k, v in blocks(orig.decode('utf-8', 'replace')).items():
        if k[0] == 'entity' and any(re.search(r'solid\r?\n\t\{\r?\n\t\t"id" "%s"' % i, v) for kind, i in list(touched) if kind == 'solid'):
            touched.add(k)
    extra = sorted((o for o in owners if o not in touched and o[0] != 'solid'), key=str)
    # things standing on sculpted ground ride up and down with it: only their origin's height changes, near the stroke
    if R.get('sculpt'):
        A, B = blocks(orig.decode('utf-8', 'replace')), blocks(after.decode('utf-8', 'replace'))
        at = R['sculpt']['at']

        def rode(k):
            a, b = A.get(k, '').split('\n'), B.get(k, '').split('\n')
            d = [(x, y) for x, y in zip(a, b) if x != y]
            if len(a) != len(b) or len(d) != 1 or '"origin"' not in d[0][0]:
                return False
            p = [float(v) for v in d[0][0].split('"')[3].split()]
            q = [float(v) for v in d[0][1].split('"')[3].split()]
            # the editor writes two decimals, so x and y may lose a thousandth
            return math.dist(p[:2], q[:2]) < 0.01 and math.dist(p[:2], at[:2]) < 2048
        R['rode_with_ground'] = [o[1] for o in extra if rode(o)]
        extra = [o for o in extra if not rode(o)]
    solids = sorted(o[1] for o in owners if o[0] == 'solid' and o not in touched)
    R['bytes'] = [len(orig), len(after)]
    R['changed_blocks'] = len(owners)
    R['changed_other'] = [list(o) for o in extra[:12]]
    R['changed_untouched_solids'] = len(solids)
    if extra:
        find(f'saving changed blocks nobody touched: {extra[:6]}')
    if R.get('sculpt') and len(solids) > 12:
        find(f'{len(solids)} solids changed besides the moved block (sculpt touches a few)')
    if not R.get('sculpt') and solids:
        find(f'{len(solids)} untouched solids changed: {solids[:6]}')

    e = Ed(tag + 'b', scale=scale, args=[path])
    try:
        t0 = time.time()
        e.wait_loaded(900)
        until(lambda: not e.call(cmd='status').get('busy'), 900)
        R['reopen_s'] = round(time.time() - t0, 1)
        e.settle(20)
        if moved:
            m = moved[2]
            near = e.call(cmd='list', min=[v - 2 for v in m], max=[v + 2 for v in m], limit=20).get('entities') or []
            o2 = next((x['origin'] for x in near if x['id'] == moved[0]), None)
            R['prop_after_reopen'] = o2
            if o2 != moved[2]:
                find(f'after reopening the prop is at {o2}, saved at {moved[2]}')
        e.click('tool:Собрать', frames=10)
        if not until(lambda: e.rect('build:go'), 30):
            find('no build dialog')
        else:
            e.click('build:mode:draft')
            R['shot_dialog'] = e.shot('dialog')
            e.click('build:go', frames=10)
            if e.rect('build:refused'):
                R['build'] = {'refused': log().splitlines()[-1][:300]}
                find(f'draft refused: {R["build"]["refused"]}')
                R['shot_built'] = e.shot('refused')
            else:
                t0 = time.time()
                job = until(lambda: (lambda j: j if j and not j['running'] else None)(e.call(cmd='compile', op='status')['job']), 1800, 2.0)
                R['build'] = {'s': round(time.time() - t0), 'job': job}
                if not job or job.get('exit') != 0:
                    find(f'draft failed: {job and job.get("error")}')
                    ru = ((job or {}).get('error') or {}).get('ru') or ''
                    if not ru or 'подробности в журнале' in ru:
                        find(f'the failed draft is not explained in words: {ru!r}')
                R['build_notes'] = (job or {}).get('notes')
                e.settle(10)
                R['shot_built'] = e.shot('built')
        R['ui_texts'] = [t for t in (e.ui().get('texts') or [])][:40] if isinstance(e.ui().get('texts'), list) else None
    finally:
        R['log_tail'] = [l[:300] for l in log().splitlines() if re.search(r'ошиб|не удал|не найден|error|panic|leak|утеч|warn|пропущ', l, re.I)][-30:]
        e.stop()
    return R


def drop(src):
    """A newcomer drags a .bsp or .gma onto the start screen: what is on screen afterwards."""
    fresh()
    e = Ed(f'wsdrop{int(scale * 10)}', scale=scale)
    R = {'drop': os.path.basename(src)}
    try:
        until(lambda: e.rect('start:about'), 60)
        e.settle(6)
        e.inp({'move': [700, 400]}, {'drag_file': src}, {'drop': src}, frames=30)
        time.sleep(3)
        e.settle(10)
        u = e.ui()
        st = e.call(cmd='status')
        R.update({'status_msg': u.get('status_msg'), 'toast': u.get('toast'), 'start_screen': st.get('start_screen'),
                  'error': st.get('error'), 'loaded': st.get('loaded'), 'shot': e.shot('drop_' + os.path.splitext(src)[1][1:])})
        R['log'] = [l[:300] for l in log().splitlines()[-8:]]
    finally:
        e.stop()
    return R


pub = open(PUB + '/current.txt').read().strip()
if os.environ.get('WS_EXE'):
    pub = 'WS_EXE ' + os.environ['WS_EXE']
    install_copy(os.environ['WS_EXE'])
else:
    install_copy(f'{PUB}/{pub}/rusty-hammer.exe')
os.makedirs(WS, exist_ok=True)
out = open(f'{WS}/results.jsonl', 'a', encoding='utf-8')
if args and args[0] == '--drop':
    for f in args[1:]:
        r = drop(f)
        r['build_dir'] = pub
        print(json.dumps(r, ensure_ascii=False), flush=True)
        out.write(json.dumps(r, ensure_ascii=False) + '\n')
        out.flush()
    sys.exit(0)
for a in args:
    try:
        r = walk(a)
    except Exception as ex:
        r = {'map': os.path.basename(a), 'scale': scale, 'stopped': repr(ex)[:500]}
    r['build_dir'] = pub
    print(json.dumps(r, ensure_ascii=False), flush=True)
    out.write(json.dumps(r, ensure_ascii=False) + '\n')
    out.flush()
    shutil.rmtree(W + '/out', ignore_errors=True)
