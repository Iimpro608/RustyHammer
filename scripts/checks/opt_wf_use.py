"""«Что тяжёлое» used for its purpose on a sandbox copy of the Widows Field working map, at one UI scale, as a
beginner: its advice followed top to bottom by input, then measured before and after.

  before: draft build (time, BSP size), limits, frame time at every named place (the heaviest is the fixed «heavy»
          camera), shots from three fixed cameras;
  apply:  «Модели» → «Сделать LOD» → «Собрать уровни» → «Поставить на карту» for the three heaviest models it offers;
          «Блоки и швы» → «Облегчить» → «Проверить» → «Применить» for the top three rows; the relief card and the
          copy fixes if offered; Ctrl+S;
  after:  reopened, the same draft build and the same measurements.

The editor draws every model in full, so its frame time does not show what LOD saves in the game; for that the
triangles the game would draw from the heavy camera are counted from the levels' switch distances.

usage: python opt_wf_use.py before|apply|after|all [scale]   (results in sbwfuse/res.json)"""
import json, math, os, re, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as O
from optlib import check

phase = sys.argv[1] if len(sys.argv) > 1 else 'all'
scale = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
O.W = O.SB + '/sbwfuse'
O.SHOTS = O.W + '/shots'
O.EXE = O.W + '/bin/wfuse.exe'
VMF = O.W + '/edit/rp_widowsfield_a1.vmf'
RES = O.W + '/res.json'
res = json.load(open(RES, encoding='utf-8')) if os.path.exists(RES) and phase != 'before' and phase != 'all' else {}


def save_res():
    json.dump(res, open(RES, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)


def frame_ms(e, pos, ang, frames=180):
    e.call(cmd='camera', pos=pos, ang=ang)
    e.settle(30)
    e.call(cmd='perf', reset=True)
    e.settle(frames)
    p = e.call(cmd='perf', reset=True)
    return {k: p.get(k) for k in ('ms_avg', 'ms_p50', 'ms_p99', 'frames', 'gpu_mem')}


def build(e, tag):
    t = time.time()
    e.call(cmd='compile', op='start', mode='draft')
    j = {}
    while time.time() - t < 3600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if not j.get('running', True):
            break
        time.sleep(2)
    out = (j.get('finished') or {}).get('out')
    r = {'exit': j.get('exit'), 'error': j.get('error'), 'wall_s': round(time.time() - t, 1), 'out': out,
         'bsp_mb': round(os.path.getsize(out) / 2 ** 20, 2) if out and os.path.isfile(out) else None,
         'stages': {s.get('name') or s.get('stage'): s.get('took') for s in (j.get('stages') or []) if isinstance(s, dict)}}
    check(r['exit'] == 0, f'{tag}: draft build exit {r["exit"]} in {r["wall_s"]} s, BSP {r["bsp_mb"]} MB {r["error"] or ""}')
    return r


def limits(e):
    L = e.call(cmd='limits', refresh=True)
    for _ in range(120):
        if L.get('built') or L.get('bsp_error'):
            break
        time.sleep(0.5)
        L = e.call(cmd='limits')
    return {x['id']: {'title': x['title'], 'pct': x['percent'], 'last': x['last_build'], 'level': x['level']} for x in L['limits'] if x.get('percent') is not None}


def measure(e, tag, cams):
    out = {}
    w = e.rect('opt:win')
    if w:
        e.inp({'move': [w[0] + 60, w[1] + 12]}, {'key': 'Escape'}, frames=6)
    for name, (pos, ang) in cams.items():
        out[name] = frame_ms(e, pos, ang)
        out[name]['shot'] = e.shot(f'{tag}_{name}')
    return out


def heavy_json(e, top=40):
    return e.call(cmd='opt', op='heavy', top=top)


def models_json(e):
    return e.call(cmd='opt', op='models', top=40)


def wait(e, get, pred, what, timeout=600, step=1.0):
    t = time.time()
    while time.time() - t < timeout:
        v = get(e)
        if pred(v):
            return v
        time.sleep(step)
    raise RuntimeError(f'timed out: {what}')


def into_view(e, mark):
    """Wheel the «Что тяжёлое» list until `mark` lies inside the window, under its head."""
    for _ in range(80):
        w, r = e.rect('opt:win'), e.rect(mark)
        if r is None or w is None:
            return None
        # on «Блоки и швы» the list scrolls under a fixed head that ends with «Подсветить на виде»
        heat = e.rect('opt:heat')
        top, bot = max(w[1] + 150, heat[3] + 6 if heat else 0), w[3] - 8
        if r[1] >= top and r[3] <= bot:
            # the wheel scrolls smoothly: click only once the row has stopped
            e.settle(8)
            if e.rect(mark) == r:
                return r
            continue
        e.inp({'move': [(w[0] + w[2]) / 2, (top + bot) / 2]}, {'wheel': 2 if r[1] < top else -2}, frames=4)
    return e.rect(mark)


def click_seen(e, mark, frames=8):
    r = into_view(e, mark)
    if r is None:
        raise RuntimeError(f'no rect {mark}')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def open_window(e):
    import optnav
    optnav.open_heavy(e)
    return wait(e, heavy_json, lambda h: h.get('rows') is not None and not h.get('busy'), 'heavy read', 600)


def game_tris(vmf_text, lods, cam):
    """Triangles of the LOD'd models the game would draw from `cam`: copies in a 55° cone, level by distance."""
    pos, ang = cam
    p, y = math.radians(ang[0]), math.radians(ang[1])
    fwd = (math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p))
    full = after = 0
    for src, lv in lods.items():
        new = lv['model']
        for m in re.finditer(r'"model" "(%s|%s)"[^}]*?"origin" "([^"]+)"|"origin" "([^"]+)"[^}]*?"model" "(%s|%s)"' % ((re.escape(src), re.escape(new)) * 2), vmf_text):
            o = [float(v) for v in (m.group(2) or m.group(3)).split()]
            d = [o[i] - pos[i] for i in range(3)]
            dist = math.sqrt(sum(c * c for c in d)) or 1.0
            if sum(d[i] * fwd[i] for i in range(3)) / dist < math.cos(math.radians(55)):
                continue
            full += lv['levels'][0]['tris']
            k = max([i for i, x in enumerate(lv['levels']) if i == 0 or dist >= x['units']])
            after += lv['levels'][k]['tris']
    return {'full': full, 'with_lod': after}


# ---------------------------------------------------------------- before
if phase in ('before', 'all'):
    O.prepare(fresh_map=True)
    # the build first records the edits against the snapshot that 1_open_map.bat leaves beside the working copy
    import shutil
    for f in ('.snapshot.vmf', '.snapshot.json'):
        shutil.copy2(os.path.dirname(O.REAL_EDIT) + '/' + f, O.W + '/edit/' + f)
    for f in ('owner_edits.json', 'settings.json', 'prefs.json'):
        if os.path.exists(f'{O.W}/{f}'):
            os.remove(f'{O.W}/{f}')
    e = O.Ed('b', scale)
    try:
        e.wait_loaded()
        res['build_before'] = build(e, 'before')
        res['limits_before'] = limits(e)
        places = e.call(cmd='teleport')
        scan = {}
        for pl in places:
            scan[pl['name']] = frame_ms(e, pl['pos'], pl['ang'], 90)['ms_avg']
        res['scan'] = scan
        heavy = max(scan, key=lambda k: scan[k] or 0)
        by = {pl['name']: (pl['pos'], pl['ang']) for pl in places}
        cams = {'heavy': by[heavy], 'street': by['hamlet_street'], 'mill': by['mill_o0']}
        if heavy in ('hamlet_street', 'mill_o0'):
            cams['third'] = by['fort_yard']
        res['cams'] = {k: {'pos': v[0], 'ang': v[1], 'place': next(n for n, x in by.items() if x == v)} for k, v in cams.items()}
        print('  heaviest place:', heavy, scan[heavy], 'ms')
        res['view_before'] = measure(e, 'before', cams)
        save_res()
    finally:
        e.stop()

# ---------------------------------------------------------------- apply
if phase in ('apply', 'all'):
    e = O.Ed('a', scale)
    steps = []
    try:
        e.wait_loaded()
        e.key('Escape', frames=6)
        h = open_window(e)
        res['offer'] = {'verdict': (e.call(cmd='opt', op='disp') or {}).get('verdict'), 'rows': [(r['title'], r['tj'], r['brushes'], r['world']) for r in h['rows'][:10]]}
        check(True, 'shot ' + e.shot('a0_window'))
        # relief card
        d = (e.call(cmd='opt', op='disp')['plan'] or {})
        if e.rect('opt:disp:apply'):
            u = e.call(cmd='status')['undo']
            click_seen(e, 'opt:disp:apply', 12)
            ok = wait(e, lambda e: e.call(cmd='status')['undo'], lambda v: v == u + 1, 'relief applied', 120)
            steps.append({'what': 'relief', 'plan': d, 'ok': True})
        else:
            steps.append({'what': 'relief', 'offered': False, 'plan': d})
        # models
        e.click('opt:part:models', frames=8)
        m = wait(e, models_json, lambda m: m.get('ready') and m.get('rows'), 'models listed', 120)
        offered = [r['model'] for r in m['rows'] if r['model'] in set(m.get('lod_can') or [])][:3]
        res['offered_lod'] = offered
        lods = {}
        for src in offered:
            m = models_json(e)
            k = next(i for i, r in enumerate(m['rows']) if r['model'] == src)
            row = m['rows'][k]
            click_seen(e, f'opt:model:{k}:lod')
            click_seen(e, 'opt:lod:make')
            m = wait(e, models_json, lambda m: (m.get('lod') or {}).get('made') is not None, f'levels of {src}', 900, 2)
            made = m['lod']['made']
            st = {'what': 'lod', 'model': src, 'copies': row['copies'], 'tris_one': row['tris_one'], 'made': made}
            check(True, 'shot ' + e.shot(f'a1_lod_{len(lods)}'))
            if 'error' in made:
                check(False, f'LOD of {src}: {made["error"]}')
                click_seen(e, 'opt:lod:cancel')
            else:
                u = e.call(cmd='status')['undo']
                click_seen(e, 'opt:lod:apply', 12)
                m = wait(e, models_json, lambda m: m.get('lod') is None and m.get('note'), 'lod applied', 120)
                st['ok'] = e.call(cmd='status')['undo'] == u + 1
                check(st['ok'], f'LOD of {src} ({row["copies"]} copies × {row["tris_one"]}): {[x["tris"] for x in made["levels"]]}, applied in one step')
                lods[src] = {'model': made['model'], 'levels': made['levels']}
            steps.append(st)
        res['lods'] = lods
        fx = m.get('fixes') or []
        steps.append({'what': 'copy fixes', 'offered': [f for f in fx if f.get('ids')]})
        # brushes
        e.click('opt:part:brushes', frames=8)
        h = wait(e, heavy_json, lambda h: h.get('rows') is not None and not h.get('busy'), 'brush rows', 120)
        for k in range(3):
            if not e.rect(f'opt:fix:{k}'):
                steps.append({'what': 'brush', 'row': k, 'offered': False})
                continue
            row = h['rows'][k]
            for attempt in range(2):
                click_seen(e, f'opt:fix:{k}')
                if e.wait_rect('opt:fix:check', 60):
                    break
                print('  no «Проверить» after «Облегчить»:', json.dumps(heavy_json(e, 3).get('fix'), ensure_ascii=False),
                      {n: v for n, v in e.ui()['rects'].items() if n.startswith('opt:fix') or n == 'opt:win'}, e.shot(f'a2_nocheck_{k}_{attempt}'))
            click_seen(e, 'opt:fix:check')
            t = time.time()
            f = wait(e, lambda e: heavy_json(e).get('fix') or {}, lambda f: f.get('checked'), f'check of row {k}', 1800, 3)
            c = f['checked']
            st = {'what': 'brush', 'row': k, 'title': row['title'], 'tj': row['tj'], 'check_s': round(time.time() - t), 'checked': c, 'refuse': f.get('refuse'), 'ready': f.get('ready')}
            check(True, 'shot ' + e.shot(f'a2_fix_{k}'))
            if 'error' in c or f.get('refuse') or f.get('ready'):
                check(False, f'brush row {k} «{row["title"]}»: {c.get("error") or f.get("refuse") or f.get("ready")}')
                click_seen(e, 'opt:fix:cancel')
            else:
                u = e.call(cmd='status')['undo']
                click_seen(e, 'opt:fix:apply', 12)
                h = heavy_json(e)
                st['ok'] = e.call(cmd='status')['undo'] == u + 1
                check(st['ok'], f'brush row {k} «{row["title"]}»: seams {c["before"]["primindices"]} -> {c["after"]["primindices"]}, applied')
            steps.append(st)
            h = heavy_json(e)
        res['steps'] = steps
        w = e.rect('opt:win')
        if w:
            e.inp({'move': [w[0] + 60, w[1] + 12]}, {'key': 'Escape'}, frames=6)
        e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
        wait(e, lambda e: e.call(cmd='status'), lambda s: not s.get('unsaved'), 'saved', 300)
        check(True, 'saved')
    finally:
        res['steps'] = steps
        save_res()
        e.stop()

# ---------------------------------------------------------------- after
if phase in ('after', 'all'):
    cams = {k: (v['pos'], v['ang']) for k, v in res['cams'].items()}
    e = O.Ed('c', scale)
    try:
        e.wait_loaded()
        m = e.call(cmd='opt', op='models', open=True, models=True, top=40)
        m = wait(e, models_json, lambda m: m.get('ready') and m.get('rows'), 'models after reopen', 300)
        for src, lv in (res.get('lods') or {}).items():
            row = next((r for r in m['rows'] if r['model'] == lv['model']), None)
            check(row is not None and row['lods'] == len(lv['levels']), f'reopened: {lv["model"]} with its levels: {row}')
        res['build_after'] = build(e, 'after')
        res['limits_after'] = limits(e)
        sp0, sp1 = res['limits_before'].get('static_props', {}).get('last'), res['limits_after'].get('static_props', {}).get('last')
        check(sp0 == sp1, f'every static prop is in the built map: {sp0} before, {sp1} after')
        e.call(cmd='opt', op='heavy', open=True)
        lost = wait(e, models_json, lambda m: m.get('ready') and m.get('lost') is not None and not heavy_json(e, 1).get('busy'), 'build read', 600).get('lost')
        check(not lost, f'the compiler found every model: missing {lost}')
        res['lost_after'] = lost
        res['view_after'] = measure(e, 'after', cams)
        txt0 = open(O.W + '/base/rp_widowsfield_a1.vmf', encoding='utf-8', errors='replace').read()
        txt1 = open(VMF, encoding='utf-8', errors='replace').read()
        if res.get('lods'):
            res['game_tris_heavy'] = game_tris(txt1, res['lods'], cams['heavy'])
        save_res()
    finally:
        e.stop()

O.done()
