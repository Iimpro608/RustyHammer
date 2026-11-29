"""The editor's «Как в игре (запечённый)» against the game, at the ten night points of STATUS_light.md.

    python light_capture.py game      the local client takes the frames (needs the owner's go-ahead)
    python light_capture.py editor    the sandbox editor takes the same views from the same build
    python light_capture.py compare   brightness per screen cell, side by side sheets, report.json

The game step never overwrites anything: the build is copied to maps/wf_light_1129.bsp and a review
autorun under its own name, both refused if they already exist and removed afterwards. It does not start
when any gmod/srcds/hl2 process is running, and it stops only the client it started (its process tree,
plus a process whose command line carries the test map name).

Sandbox for the editor step as light_matrix.py (WF_SB / WF_PORT / WF_EXE)."""
import json, os, shutil, subprocess, sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = Path('C:/Users/user/Desktop/gmod-server')
GEN = REPO / 'maps_src/widows_field'
BSP = GEN / 'build/out/rp_widowsfield_a1.bsp'
GAMEROOT = Path('C:/Program Files (x86)/Steam/steamapps/common/GarrysMod')
GAME = GAMEROOT / 'garrysmod'
NAME = 'wf_light_1129'
OUT = Path(os.environ.get('WF_CAPTURE_OUT', os.environ.get('WF_SB', str(HERE)) + '/capture_1129'))
POINTS = ['b_field', 'camp_b_fire', 'wood_0', 'hamlet_street', 'hamlet_house_in', 'fort_yard',
          'crypt_hall_mid', 'cave_hall1', 'ruins_hall', 'mill_inside']
EYE = 64.0          # standing eye height over the player origin
GAME_FOV = 75.0     # wf_review.lua's CalcView, horizontal at 4:3
EDITOR_VFOV = 62.0  # main.rs camera
BELOW_NORMAL = 0x4000
SHOT = (1600, 1000)
LOAD_LIMIT = 300
HARD_LIMIT = 900


def views():
    shots = {s['name']: s for s in json.loads((GEN / 'build/shots.json').read_text(encoding='utf-8'))}
    return [shots[n] for n in POINTS]


def ps(cmd):
    return subprocess.run(['powershell', '-NoProfile', '-Command', cmd], capture_output=True, text=True).stdout


def game_procs():
    out = ps("Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(gmod|srcds|hl2)' } | "
             "ForEach-Object { '' + $_.ProcessId + '|' + $_.ParentProcessId + '|' + $_.CommandLine }")
    return [l.split('|', 2) for l in out.splitlines() if l.count('|') >= 2]


def tree(root):
    out = ps("Get-CimInstance Win32_Process | ForEach-Object { '' + $_.ProcessId + '|' + $_.ParentProcessId }")
    kids = {}
    for l in out.splitlines():
        if '|' in l:
            a, b = l.split('|')
            kids.setdefault(b.strip(), []).append(a.strip())
    seen, todo = set(), [str(root)]
    while todo:
        p = todo.pop()
        if p not in seen:
            seen.add(p)
            todo += kids.get(p, [])
    return seen


def review_lua():
    src = (GEN / 'gen/wf_review.lua').read_text(encoding='utf-8')
    for a, n in (('"rp_widowsfield_a1"', 1), ('"wf_review/"', 1), ('"wf_review"', 1)):
        if src.count(a) != n:
            raise SystemExit(f'wf_review.lua changed, {a} found {src.count(a)} times')
    return (src.replace('"rp_widowsfield_a1"', f'"{NAME}"').replace('"wf_review/"', f'"{NAME}/"')
            .replace('"wf_review"', f'"{NAME}"'))


def error_window(pids):
    """Title of a window of ours that looks like an engine error dialog."""
    if not pids:
        return None
    ids = ','.join(pids)
    out = ps(f"Get-Process -Id {ids} -ErrorAction SilentlyContinue | Where-Object {{ $_.MainWindowTitle }} | ForEach-Object {{ $_.MainWindowTitle }}")
    for t in out.splitlines():
        if any(k in t.lower() for k in ('error', 'ошибка', 'crash', 'failed')):
            return t.strip()
    return None


def game():
    others = game_procs()
    if others:
        raise SystemExit(f'a game or server is running, not starting: {[(r[0], r[2][:80]) for r in others]}')
    bsp = GAME / 'maps' / f'{NAME}.bsp'
    lua = GAME / 'lua/autorun' / f'{NAME}.lua'
    data = GAME / 'data' / NAME
    for p in (bsp, lua, data):
        if p.exists():
            raise SystemExit(f'{p} already exists, not touching it')
    out = OUT / 'game'
    out.mkdir(parents=True, exist_ok=True)
    console = GAME / 'console.log'
    con0 = console.stat().st_size if console.exists() else 0
    report = {'map': NAME, 'from': str(BSP), 'bsp_mtime': BSP.stat().st_mtime, 'shots': [], 'errors': []}
    proc, mine = None, set()

    def state(realm):
        try:
            return json.loads((data / f'{realm}_state.json').read_text())
        except (OSError, json.JSONDecodeError, UnicodeDecodeError):
            return {}

    def request(realm, body):
        body['nonce'] = time.time_ns()
        (data / f'{realm}_request.json').write_text(json.dumps(body))

    hard = time.time() + HARD_LIMIT
    last_look = [0.0]

    def wait(cond, timeout, step=0.25):
        end = min(time.time() + timeout, hard)
        while time.time() < end:
            if cond():
                return True
            if proc and time.time() - last_look[0] > 3:
                last_look[0] = time.time()
                t = error_window(sorted(tree(proc.pid)))
                if t:
                    raise RuntimeError(f'error dialog: {t}')
            time.sleep(step)
        if time.time() >= hard:
            raise RuntimeError(f'hard limit of {HARD_LIMIT} s reached')
        return False

    t0 = time.time()
    try:
        shutil.copyfile(BSP, bsp)
        lua.write_text(review_lua(), encoding='utf-8')
        data.mkdir()
        late = game_procs()
        if late:
            raise RuntimeError(f'a game process appeared before launch: {[(r[0], r[2][:80]) for r in late]}')
        proc = subprocess.Popen([str(GAMEROOT / 'gmod.exe'), '-console', '-condebug', '-novid', '+gamemode', 'sandbox', '+map', NAME],
                                cwd=str(GAMEROOT), creationflags=BELOW_NORMAL)
        mine = tree(proc.pid)
        ok = wait(lambda: state('client').get('map') == NAME and state('server').get('map') == NAME, LOAD_LIMIT, 1)
        report['load_seconds'] = round(time.time() - t0, 1)
        if not ok:
            raise RuntimeError(f'the map did not load in {LOAD_LIMIT} s')
        time.sleep(8)
        for sh in views():
            request('server', dict(action='view', position=sh['position'], angles=sh['angles']))
            if not wait(lambda: sum((a - b) ** 2 for a, b in zip(state('client').get('position', [1e9] * 3), sh['position'])) < 16, 40):
                report['errors'].append(f'view not reached: {sh["name"]}')
                continue
            start = time.time()
            request('client', dict(action='capture', name=sh['name'], settle=4, nofog=False))
            jpg = data / f'{sh["name"]}.jpg'
            if not wait(lambda: jpg.exists() and jpg.stat().st_mtime >= start - 1, 60):
                report['errors'].append(f'capture timed out: {sh["name"]}')
                continue
            time.sleep(0.5)
            shutil.copy2(jpg, out / jpg.name)
            meta = data / f'{sh["name"]}.json'
            if meta.exists():
                shutil.copy2(meta, out / meta.name)
            report['shots'].append(sh['name'])
            print('shot', sh['name'], flush=True)
        report['client_state'] = state('client')
    except RuntimeError as ex:
        report['errors'].append(f'stopped: {ex}')
    finally:
        if proc:
            mine |= tree(proc.pid)
            mine |= {r[0] for r in game_procs() if f'+map {NAME}' in r[2]}
            # the client starts browser helpers while it is being stopped: a later pass takes the children
            # of what was already stopped
            for _ in range(3):
                for p in sorted(mine):
                    subprocess.run(['taskkill', '/PID', p, '/T', '/F'], capture_output=True)
                time.sleep(3)
                late = {r[0] for r in game_procs() if r[1] in mine and r[0] not in mine}
                if not late:
                    break
                mine |= late
            proc = None
            wait(lambda: not [r for r in game_procs() if r[0] in mine], 60, 1)
        # the client may hold the map for a moment after it exits
        for _ in range(20):
            try:
                for p in (lua, bsp):
                    if p.exists():
                        p.unlink()
                if data.exists():
                    shutil.rmtree(data)
                break
            except OSError:
                time.sleep(1)
        report['left_behind'] = [str(p) for p in (bsp, lua, data) if p.exists()]
        report['still_running'] = [r[0] for r in game_procs() if r[0] in mine or NAME in r[2]]
        report['seconds'] = round(time.time() - t0, 1)
        if console.exists():
            with console.open('rb') as f:
                f.seek(con0)
                text = f.read().decode('utf-8', 'replace')
            keys = ('error', 'missing', 'failed', 'not found', 'unable', NAME)
            (out / 'console_excerpt.txt').write_text('\n'.join(l for l in text.splitlines() if any(k in l.lower() for k in keys))[-40000:], encoding='utf-8')
        (out / 'report.json').write_text(json.dumps(report, indent=1), encoding='utf-8')
    print(json.dumps({k: v for k, v in report.items() if k != 'client_state'}, indent=1))


def editor():
    sys.path.insert(0, str(HERE))
    import light_matrix as lm
    out = OUT / 'editor'
    out.mkdir(parents=True, exist_ok=True)
    r = lm.Run('lcap')
    e = r.e
    try:
        r.mode(2)
        r.settle(180)
        info = r.light()
        print('baked:', info.get('mode'), info.get('bsp'), info.get('busy'))
        meta = {'light': info, 'env': r.env(), 'shots': []}
        for sh in views():
            pos = [sh['position'][0], sh['position'][1], sh['position'][2] + EYE]
            e.call(cmd='camera', pos=pos, ang=[sh['angles'][0], sh['angles'][1]])
            # exposure follows the main view; the shot camera then renders that view without the panels
            r.settle()
            p = str(out / f'{sh["name"]}.png')
            e.call(cmd='shot', path=p, width=SHOT[0], height=SHOT[1])
            meta['shots'].append({'name': sh['name'], 'view_rect': [0, 0, SHOT[0], SHOT[1]], 'camera': e.call(cmd='status').get('camera'),
                                  'exposure': r.light().get('exposure')})
            print('shot', sh['name'], flush=True)
        (out / 'meta.json').write_text(json.dumps(meta, indent=1, ensure_ascii=False), encoding='utf-8')
    finally:
        r.stop()


def cells(img, half_tan_v, grid=(8, 5), span=(0.95, 0.8)):
    """Mean luminance of a grid of screen cells laid out by view angle, so frames of different size and
    field of view line up. img: float array HxWx3 of the view only."""
    import numpy as np
    h, w = img.shape[:2]
    lum = img @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    k = (h / 2) / half_tan_v
    gx, gy = grid
    out = np.zeros((gy, gx), dtype=np.float32)
    # cells span the common part of both views: the editor's is taller, the game's wider
    xs = np.linspace(-span[0], span[0], gx + 1) * HALF_TAN_COMMON_X
    ys = np.linspace(-span[1], span[1], gy + 1) * HALF_TAN_COMMON_Y
    for j in range(gy):
        for i in range(gx):
            x0, x1 = int(w / 2 + xs[i] * k), int(w / 2 + xs[i + 1] * k)
            y0, y1 = int(h / 2 - ys[j + 1] * k), int(h / 2 - ys[j] * k)
            out[gy - 1 - j, i] = float(lum[y0:y1, x0:x1].mean())
    return out


HALF_TAN_COMMON_X = 0.0
HALF_TAN_COMMON_Y = 0.0


def compare():
    import math
    import numpy as np
    from PIL import Image, ImageDraw
    global HALF_TAN_COMMON_X, HALF_TAN_COMMON_Y
    meta = json.loads((OUT / 'editor/meta.json').read_text(encoding='utf-8'))
    rects = {s['name']: s['view_rect'] for s in meta['shots']}
    rows, sheets = [], []
    for sh in views():
        n = sh['name']
        gp, ep = OUT / 'game' / f'{n}.jpg', OUT / 'editor' / f'{n}.png'
        if not gp.exists() or not ep.exists():
            rows.append({'name': n, 'missing': [str(p) for p in (gp, ep) if not p.exists()]})
            continue
        g = Image.open(gp).convert('RGB')
        v = [int(x) for x in rects[n]]
        ed = Image.open(ep).convert('RGB').crop((v[0], v[1], v[2], v[3]))
        gw, gh = g.size
        # Source keeps the 4:3 horizontal fov and widens it with the screen
        g_tv = math.tan(math.radians(GAME_FOV / 2)) * 0.75
        e_tv = math.tan(math.radians(EDITOR_VFOV / 2))
        HALF_TAN_COMMON_Y = min(g_tv, e_tv)
        HALF_TAN_COMMON_X = min(g_tv * gw / gh, e_tv * ed.size[0] / ed.size[1])
        a = cells(np.asarray(g, dtype=np.float32), g_tv)
        b = cells(np.asarray(ed, dtype=np.float32), e_tv)
        ratio = float(np.median((b + 2) / (a + 2)))
        worst = float(np.abs(b - a).max())
        rows.append({'name': n, 'game_mean': round(float(a.mean()), 1), 'editor_mean': round(float(b.mean()), 1),
                     'median_ratio': round(ratio, 2), 'worst_cell_diff': round(worst, 1),
                     'game_cells': a.round(0).tolist(), 'editor_cells': b.round(0).tolist()})
        # side by side, both cut to the common view
        def common(img, tv):
            w, h = img.size
            k = (h / 2) / tv
            return img.crop((int(w / 2 - HALF_TAN_COMMON_X * k), int(h / 2 - HALF_TAN_COMMON_Y * k),
                             int(w / 2 + HALF_TAN_COMMON_X * k), int(h / 2 + HALF_TAN_COMMON_Y * k))).resize((760, int(760 * HALF_TAN_COMMON_Y / HALF_TAN_COMMON_X)))
        A, B = common(g, g_tv), common(ed, e_tv)
        sheet = Image.new('RGB', (1530, A.size[1] + 28), (20, 20, 20))
        sheet.paste(A, (0, 28))
        sheet.paste(B, (770, 28))
        d = ImageDraw.Draw(sheet)
        d.text((6, 6), f'{n}  game  mean {a.mean():.1f}', fill=(230, 230, 230))
        d.text((776, 6), f'editor baked  mean {b.mean():.1f}  ratio {ratio:.2f}', fill=(230, 230, 230))
        p = OUT / f'cmp_{n}.jpg'
        sheet.save(p, quality=88)
        sheets.append(str(p))
        print(f'{n:16} game {a.mean():6.1f}  editor {b.mean():6.1f}  ratio {ratio:5.2f}  worst cell {worst:5.1f}')
    (OUT / 'report.json').write_text(json.dumps({'rows': rows, 'sheets': sheets}, indent=1), encoding='utf-8')


if __name__ == '__main__':
    step = sys.argv[1] if len(sys.argv) > 1 else ''
    {'game': game, 'editor': editor, 'compare': compare}.get(step, lambda: sys.exit(__doc__))()
