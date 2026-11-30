"""«Сделать LOD» for one static prop: lower levels of detail by edge collapse, compiled by studiomdl under a new
model name, checked level by level against the source, with a shaded view of every level at its switch distance.

Reads the source model's LOD0 and writes SMD/QC with the map props' LOD pipeline (dump.py, lodgen.py in
maps_src/widows_field/assets_catalog/ws2/lod/src/scripts, or WF_LOD_SCRIPTS); simplifies with the prebuilt
meshoptimizer of tools/lod_* (AAA_docs/race_heads_1126/tools/lod_meshopt/meshopt.dll, or WF_MESHOPT_DLL), so no
package has to be compiled. Nothing is written outside --work.

usage: lod_make.py --src <x.mdl> --model <models/a/b.mdl> --work <dir> --gmod <GarrysMod> --out <result.json>
Needs numpy, scipy and pillow (the editor runs it through uv)."""
import argparse, ctypes, json, os, shutil, subprocess, sys, traceback
from pathlib import Path

PIPE = os.environ.get('WF_LOD_SCRIPTS', 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/assets_catalog/ws2/lod/src/scripts')
DLL = os.environ.get('WF_MESHOPT_DLL', 'C:/Users/user/Desktop/gmod-server/AAA_docs/race_heads_1126/tools/lod_meshopt/meshopt.dll')
sys.path.insert(0, PIPE)
PRUNE = 8

# A level switches when the whole model is this many pixels tall at 1920x1080 (the editor shows the distance).
LEVELS = [
    # share of triangles kept, meshoptimizer error (of the model's size), screen height at the switch, px
    (0.5, 0.01, 300),
    (0.25, 0.04, 140),
    (0.1, 0.3, 60),
]
# $lod is 100 / pixels per unit of a sphere on screen; at 1920x1080 and fov 75 that is about distance / 9.4
UNITS_PER_METRIC = 9.4
MIN_TRIS = 300


class Refuse(Exception):
    pass


CHECK_WORDS = {
    'materials': 'материалы', 'skins': 'варианты окраски', 'cdmaterials': 'папки материалов', 'surfaceprop': 'звук и следы поверхности',
    'lod0_tris': 'число треугольников', 'lod0_bbox': 'размеры', 'levels': 'число уровней', 'phy': 'форма для столкновений',
}


def skins_shown(meta, used):
    """What each skin puts on the materials the triangles use, by name. Slot numbers are not compared: studiomdl drops
    materials no triangle or skin needs (some models list junk like ","), which renumbers the rest."""
    mats = [m.lower() for m in meta['materials']]
    return [{mats[j]: mats[row[j]] for j in range(len(row)) if mats[j] in used} for row in meta['skins']]


_dll = None


def meshopt():
    global _dll
    if _dll is None:
        if not os.path.isfile(DLL):
            print('meshopt.dll not found: %s' % DLL, file=sys.stderr)
            raise Refuse('не найдена библиотека упрощения моделей — переустановите программу')
        _dll = ctypes.CDLL(DLL)
        f = _dll.meshopt_simplifyWithAttributes
        f.restype = ctypes.c_size_t
        f.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_void_p,
                      ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_float, ctypes.c_uint, ctypes.c_void_p]
    return _dll


def simplify(d, share, err, prune):
    """Edge collapse per material; normals and UV are weighed so seams and hard edges hold. Result refers to the
    source vertices, so they are not moved."""
    import numpy as np
    P = np.ascontiguousarray(d['P'], np.float32)
    attr = np.ascontiguousarray(np.hstack([d['N'], d['U']]), np.float32)
    w = np.array([0.5, 0.5, 0.5, 1.0, 1.0], np.float32)
    lock = np.zeros(len(P), np.uint8)
    T, M = d['T'], d['M']
    out_t, out_m = [], []
    for m in np.unique(M):
        src = np.ascontiguousarray(T[M == m].reshape(-1).astype(np.uint32))
        if len(src) < 24:
            out_t.append(src.reshape(-1, 3)); out_m.append(np.full(len(src) // 3, m))
            continue
        dst = np.zeros(len(src), np.uint32)
        got = ctypes.c_float(0)
        n = meshopt().meshopt_simplifyWithAttributes(dst.ctypes.data, src.ctypes.data, len(src), P.ctypes.data, len(P), 12, attr.ctypes.data,
                                                     attr.shape[1] * 4, w.ctypes.data, len(w), lock.ctypes.data, max(6, int(len(src) * share) // 3 * 3),
                                                     ctypes.c_float(err), PRUNE if prune else 0, ctypes.byref(got))
        t = dst[:n].reshape(-1, 3)
        out_t.append(t); out_m.append(np.full(len(t), m))
    T2 = np.concatenate(out_t).astype(np.int64)
    used = np.unique(T2)
    remap = np.full(len(P), -1); remap[used] = np.arange(len(used))
    return dict(P=d['P'][used], N=d['N'][used], U=d['U'][used], T=remap[T2], M=np.concatenate(out_m).astype(np.int64))


def compile_qc(work, game, studiomdl, model, meta, levels, switches):
    import lodgen
    wd = work / 'qc'
    if wd.exists():
        shutil.rmtree(wd)
    wd.mkdir(parents=True)
    for i, L in enumerate(levels):
        lodgen.write_smd(wd / ('lod%d.smd' % i), L, meta['materials'])
    name = model[len('models/'):] if model.startswith('models/') else model
    qc = ['$modelname "%s"' % name, '$staticprop'] + (['$opaque'] if meta['flags'] & 0x4 else []) + ['$surfaceprop "%s"' % meta['surfaceprop']]
    qc += ['$cdmaterials "%s"' % c for c in meta['cdmaterials']]
    qc += ['$body "%s" "lod0.smd"' % (meta['bodyparts'][0] if meta['bodyparts'] else 'body')]
    qc += lodgen.texturegroup(meta)
    for i, sw in enumerate(switches[1:], 1):
        qc += ['$lod %g' % sw, '{', '\treplacemodel "lod0" "lod%d"' % i, '}']
    qc += ['$sequence "idle" "lod0.smd" fps 30']
    (wd / 'model.qc').write_text('\n'.join(qc) + '\n', encoding='ascii')
    r = subprocess.run([str(studiomdl), '-nop4', '-game', str(game), str(wd / 'model.qc')], capture_output=True, text=True, errors='replace',
                       creationflags=0x08000000 | 0x00004000 if os.name == 'nt' else 0)
    log = r.stdout + r.stderr
    (work / 'studiomdl.log').write_text(log, encoding='utf-8')
    if r.returncode != 0 or 'ERROR' in log:
        tail = [l for l in log.splitlines() if 'ERROR' in l][:3]
        print('\n'.join(tail) or 'studiomdl exit %d' % r.returncode, file=sys.stderr)
        raise Refuse('компилятор моделей не смог собрать упрощённую копию; модель на карте остаётся прежней')
    return game / (model if model.startswith('models/') else 'models/' + model)


def make_game(work, gmod):
    game = work / 'game'
    (game / 'cfg').mkdir(parents=True, exist_ok=True)
    (game / 'gameinfo.txt').write_text(
        '"GameInfo"\n{\n game "rusty hammer lod"\n type multiplayer_only\n FileSystem\n {\n'
        ' SteamAppId 4000\n ToolsAppId 211\n SearchPaths\n {\n'
        ' game+mod+mod_write+default_write_path "|gameinfo_path|."\n game "%s"\n }\n }\n}\n' % (Path(gmod) / 'garrysmod').as_posix())
    (game / 'cfg' / 'mount.cfg').write_text('"mountcfg"\n{\n}\n')
    return game


# ---------------------------------------------------------------- views

def render(P, T, px, view):
    """Shaded picture of a mesh whose largest extent is `px` pixels: RGBA uint8, transparent background.
    `view` = (rotation, centre, extent) shared by all levels so they line up."""
    import numpy as np
    R, c, ext = view
    ss = 3
    size = max(4, int(round(px)))
    W = size * ss
    Q = (P - c) @ R.T
    s = (W - 2) / ext
    x = Q[:, 0] * s + W / 2
    y = -Q[:, 2] * s + W / 2
    z = Q[:, 1]
    img = np.zeros((W, W, 3), np.float32)
    zb = np.full((W, W), np.inf, np.float32)
    A, B, C = Q[T[:, 0]], Q[T[:, 1]], Q[T[:, 2]]
    n = np.cross(B - A, C - A)
    n /= np.linalg.norm(n, axis=1, keepdims=True) + 1e-12
    light = np.array([-0.45, -0.55, 0.7])
    light /= np.linalg.norm(light)
    shade = 0.28 + 0.72 * np.abs(n @ light)
    for k in np.argsort(-np.minimum(np.minimum(z[T[:, 0]], z[T[:, 1]]), z[T[:, 2]])):
        i0, i1, i2 = T[k]
        xs, ys = np.array([x[i0], x[i1], x[i2]]), np.array([y[i0], y[i1], y[i2]])
        x0, x1 = max(int(xs.min()), 0), min(int(xs.max()) + 1, W - 1)
        y0, y1 = max(int(ys.min()), 0), min(int(ys.max()) + 1, W - 1)
        if x1 < x0 or y1 < y0:
            continue
        gx, gy = np.meshgrid(np.arange(x0, x1 + 1) + 0.5, np.arange(y0, y1 + 1) + 0.5)
        d = (ys[1] - ys[2]) * (xs[0] - xs[2]) + (xs[2] - xs[1]) * (ys[0] - ys[2])
        if abs(d) < 1e-9:
            continue
        w0 = ((ys[1] - ys[2]) * (gx - xs[2]) + (xs[2] - xs[1]) * (gy - ys[2])) / d
        w1 = ((ys[2] - ys[0]) * (gx - xs[2]) + (xs[0] - xs[2]) * (gy - ys[2])) / d
        w2 = 1 - w0 - w1
        inside = (w0 >= 0) & (w1 >= 0) & (w2 >= 0)
        if not inside.any():
            continue
        zz = w0 * z[i0] + w1 * z[i1] + w2 * z[i2]
        sub = zb[y0:y1 + 1, x0:x1 + 1]
        put = inside & (zz < sub)
        sub[put] = zz[put]
        img[y0:y1 + 1, x0:x1 + 1][put] = np.array([0.80, 0.74, 0.62]) * shade[k]
    cov = np.isfinite(zb).astype(np.float32)
    img = img.reshape(size, ss, size, ss, 3).mean((1, 3))
    a = cov.reshape(size, ss, size, ss).mean((1, 3))
    rgb = np.where(a[..., None] > 0, img / np.maximum(a[..., None], 1e-6), 0)
    return np.dstack([np.clip(rgb * 255, 0, 255), a * 255]).astype(np.uint8)


def view_of(P):
    import numpy as np
    az, el = np.radians(35), np.radians(14)
    Rz = np.array([[np.cos(az), -np.sin(az), 0], [np.sin(az), np.cos(az), 0], [0, 0, 1]])
    Rx = np.array([[1, 0, 0], [0, np.cos(el), -np.sin(el)], [0, np.sin(el), np.cos(el)]])
    R = Rx @ Rz
    c = (P.min(0) + P.max(0)) / 2
    Q = (P - c) @ R.T
    ext = float(max(np.ptp(Q[:, 0]), np.ptp(Q[:, 2]), 1e-3)) * 1.04
    return R, c, ext


def save_png(path, rgba, bg=(52, 56, 62)):
    from PIL import Image
    im = Image.fromarray(rgba, 'RGBA')
    out = Image.new('RGBA', im.size, bg + (255,))
    out.alpha_composite(im)
    out.convert('RGB').save(path)


def pair_png(path, a, b, gap=6, bg=(52, 56, 62)):
    import numpy as np
    h = max(a.shape[0], b.shape[0])
    canvas = np.zeros((h, a.shape[1] + gap + b.shape[1], 4), np.uint8)
    canvas[:a.shape[0], :a.shape[1]] = a
    canvas[:b.shape[0], a.shape[1] + gap:] = b
    save_png(path, canvas, bg)


# ---------------------------------------------------------------- the job

def run(a):
    import numpy as np
    import lodgen
    from dump import dump
    work = Path(a.work)
    work.mkdir(parents=True, exist_ok=True)
    src = Path(a.src)
    dd = work / 'dump'
    dd.mkdir(exist_ok=True)
    try:
        dump(src, dd / 'src')
    except AssertionError as e:
        print('dump: %s' % e, file=sys.stderr)
        raise Refuse('модель устроена сложнее, чем умеет упрощение (несколько сменных частей); её можно только заменить похожей моделью с LOD')
    meta = json.loads((dd / 'src.json').read_text())
    d = dict(np.load(dd / 'src.npz'))
    if not meta['flags'] & 0x10:
        raise Refuse('модель не неподвижная: у неё кости или анимация, такую этот способ упрощать не умеет')
    if meta['lods'] > 1:
        raise Refuse('у модели уже есть LOD')
    if meta['tris'] < MIN_TRIS:
        raise Refuse('в модели всего %d треугольников — упрощать нечего' % meta['tris'])
    P = d['P']
    S = float(np.ptp(P, axis=0).max())
    levels = [dict(P=d['P'], N=d['N'], U=d['U'], T=d['T'], M=d['M'])]
    switches = [0.0]
    for k, (share, err, px) in enumerate(LEVELS):
        L = simplify(d, share, err, k > 0)
        # a level that barely saves anything only costs memory and a visible pop
        if len(L['T']) > 0.8 * len(levels[-1]['T']) or len(L['T']) == 0:
            break
        levels.append(L)
        switches.append(float(round(100.0 * S / px)))
    if len(levels) < 2:
        raise Refuse('упрощение почти ничего не убирает: швы развёртки или плоские карточки (листва) держат сетку')
    game = make_game(work, a.gmod)
    studiomdl = Path(a.gmod) / 'bin' / 'studiomdl.exe'
    mdl = compile_qc(work, game, studiomdl, a.model, meta, levels, switches)
    if src.with_suffix('.phy').exists():
        lodgen.patch_phy(src.with_suffix('.phy'), mdl)
    vd = work / 'verify'
    vd.mkdir(exist_ok=True)
    tris = []
    for li in range(len(levels)):
        dump(mdl, vd / ('lod%d' % li), lod=li)
        tris.append(json.loads((vd / ('lod%d.json' % li)).read_text())['tris'])
    m2 = json.loads((vd / 'lod0.json').read_text())
    c = np.load(vd / 'lod0.npz')
    bbox = float(np.abs(np.r_[P.min(0) - c['P'].min(0), P.max(0) - c['P'].max(0)]).max())
    # studiomdl writes material folders with its own slashes
    folders = lambda m: [f.replace('\\', '/').rstrip('/').lower() for f in m['cdmaterials']]
    used = {meta['materials'][i].lower() for i in np.unique(d['M'])}
    checks = {
        'materials': used <= {x.lower() for x in m2['materials']}, 'skins': skins_shown(m2, used) == skins_shown(meta, used),
        'cdmaterials': folders(m2) == folders(meta), 'surfaceprop': m2['surfaceprop'] == meta['surfaceprop'], 'lod0_tris': tris[0] == meta['tris'],
        'lod0_bbox': bbox < 0.5, 'levels': m2['lods'] == len(levels), 'phy': mdl.with_suffix('.phy').exists() == src.with_suffix('.phy').exists(),
    }
    bad = [k for k, v in checks.items() if not v]
    if bad:
        raise Refuse('собранная копия вышла не такой, как исходная модель (%s), поэтому ставить её нельзя. Модель на карте остаётся прежней; '
                     'чтобы облегчить карту, поставьте меньше её копий или замените часть похожей моделью, у которой LOD уже есть'
                     % ', '.join(CHECK_WORDS[k] for k in bad))
    view = view_of(P)
    shots = work / 'views'
    if shots.exists():
        shutil.rmtree(shots)
    shots.mkdir()
    out_levels = []
    for li, L in enumerate(levels):
        big = shots / ('close%d.png' % li)
        save_png(big, render(L['P'], L['T'], 200, view))
        row = dict(tris=tris[li], close=str(big))
        if li > 0:
            px = 100.0 * S / switches[li]
            at = shots / ('at%d.png' % li)
            pair_png(at, render(levels[li - 1]['P'], levels[li - 1]['T'], px, view), render(L['P'], L['T'], px, view))
            row.update(switch=switches[li], units=round(switches[li] * UNITS_PER_METRIC), px=round(px), at=str(at))
        out_levels.append(row)
    files = [str(mdl.with_suffix(s)) for s in ('.mdl', '.vvd', '.dx90.vtx', '.dx80.vtx', '.sw.vtx', '.phy') if mdl.with_suffix(s).exists()]
    return dict(ok=True, model=a.model, mdl=str(mdl), files=files, src_tris=meta['tris'], size=round(S), levels=out_levels, checks=checks,
                bytes=sum(os.path.getsize(f) for f in files))


def main():
    ap = argparse.ArgumentParser()
    for k in ('src', 'model', 'work', 'gmod', 'out'):
        ap.add_argument('--' + k, required=True)
    a = ap.parse_args()
    try:
        res = run(a)
    except Refuse as e:
        res = dict(ok=False, error=str(e))
    except Exception as e:
        traceback.print_exc()
        res = dict(ok=False, error='упрощение этой модели сорвалось; модель на карте остаётся прежней')
    Path(a.out).write_text(json.dumps(res, ensure_ascii=False, indent=1), encoding='utf-8')
    print(json.dumps(res, ensure_ascii=False))


if __name__ == '__main__':
    main()
