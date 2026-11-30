"""Ground of «Новая карта» shows what its name says.
1) Every one of the six grounds through the control port: the VMF's squares, their material read from the game's
   VPKs, the texture that the written blend alpha shows (WorldVertexTransition: alpha 0 = $basetexture, 255 =
   $basetexture2) and that texture's average colour from its VTF header: grass green, sand yellow and light, snow
   white, the rest not green.
2) «Трава» and «Земля» through the card's input, a low side view of each in the editor's own shot: the ground in the
   grass shot is green and greener than the dirt one.
Usage: newmap_grounds.py [scale]"""
import json, os, re, shutil, struct, sys, zlib

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

GM = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'
VPKS = [GM + '/sourceengine/hl2_misc_dir.vpk', GM + '/sourceengine/hl2_textures_dir.vpk', GM + '/garrysmod/garrysmod_dir.vpk']


def vpk_index(path):
    b = open(path, 'rb').read()
    _, ver, tree = struct.unpack_from('<III', b, 0)
    i = 12 if ver == 1 else 28
    end = i + tree
    out = {}

    def cs(i):
        j = b.index(b'\0', i)
        return b[i:j].decode('latin1'), j + 1
    while i < end:
        ext, i = cs(i)
        if not ext:
            break
        while True:
            d, i = cs(i)
            if not d:
                break
            while True:
                n, i = cs(i)
                if not n:
                    break
                _, pre, arc, off, ln, _ = struct.unpack_from('<IHHIIH', b, i)
                i += 18
                out[(f'{d}/{n}.{ext}' if d.strip() else f'{n}.{ext}').lower()] = (arc, off, ln, b[i:i + pre])
                i += pre
    return b, out, end


_VPK = [vpk_index(p) for p in VPKS if os.path.exists(p)]


def game_file(path):
    path = path.lower().replace('\\', '/')
    for (b, idx, end), dp in zip(_VPK, [p for p in VPKS if os.path.exists(p)]):
        if path in idx:
            arc, off, ln, pre = idx[path]
            if arc == 0x7fff:
                return pre + b[end + off:end + off + ln]
            with open(dp.replace('_dir.vpk', f'_{arc:03d}.vpk'), 'rb') as f:
                f.seek(off)
                return pre + f.read(ln)
    loose = f'{GM}/garrysmod/{path}'
    return open(loose, 'rb').read() if os.path.exists(loose) else None


def vmt(material, content=None):
    """Shader and base textures of a material: the map's own content folder first, then the game."""
    own = f'{content}/materials/{material}.vmt' if content else None
    t = open(own, 'rb').read() if own and os.path.exists(own) else game_file(f'materials/{material}.vmt')
    if t is None:
        return None, {}
    t = t.decode('latin1')
    shader = re.search(r'"?([A-Za-z_0-9]+)"?\s*\{', t).group(1).lower()
    keys = {k.lower(): v for k, v in re.findall(r'"(\$basetexture2?)"\s+"([^"]+)"', t)}
    return shader, keys


def reflectivity(texture):
    d = game_file(f'materials/{texture}.vtf')
    return struct.unpack_from('<3f', d, 32) if d else None



LOOKS = {
    'grass': lambda r, g, b: g > r * 1.05 and g > b * 2,
    'dirt': lambda r, g, b: g <= r * 1.02 and r > b,
    'mud': lambda r, g, b: g <= r * 1.02 and r > b,
    'sand': lambda r, g, b: r > b * 1.5 and r + g + b > 0.6,
    'rock': lambda r, g, b: g <= r * 1.02 and r > b,
    'snow': lambda r, g, b: min(r, g, b) > 0.5,
}


def png_rgb(path):
    """Width, height, rows of (r, g, b) from an 8-bit RGB/RGBA PNG."""
    b = open(path, 'rb').read()
    i, idat, w = 8, b'', 0
    while i < len(b):
        ln, typ = struct.unpack_from('>I4s', b, i)
        data = b[i + 8:i + 8 + ln]
        if typ == b'IHDR':
            w, h, depth, ctype = struct.unpack_from('>IIBB', data, 0)
            ch = {2: 3, 6: 4}[ctype]
        elif typ == b'IDAT':
            idat += data
        i += 12 + ln
    raw = zlib.decompress(idat)
    stride = w * ch
    rows, prev = [], bytearray(stride)
    for y in range(h):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - ch] if x >= ch else 0
            up = prev[x]
            c = prev[x - ch] if x >= ch else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + up) & 255
            elif f == 3:
                line[x] = (line[x] + (a + up) // 2) & 255
            elif f == 4:
                p = a + up - c
                pa, pb, pc = abs(p - a), abs(p - up), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else up if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return w, h, ch, rows


def mean_rgb(path, box):
    w, h, ch, rows = png_rgb(path)
    x0, y0, x1, y1 = (int(v) for v in box)
    s, n = [0, 0, 0], 0
    for y in range(max(0, y0), min(h, y1), 3):
        r = rows[y]
        for x in range(max(0, x0), min(w, x1), 3):
            for k in range(3):
                s[k] += r[x * ch + k]
            n += 1
    return [v / max(n, 1) for v in s]


def squares(t):
    """(material, alphas) of every displacement side of the file."""
    out = []
    for block in t.split('\t\tside\n')[1:] + t.split('\t\tside\r\n')[1:]:
        if 'dispinfo' not in block.split('\t\tside')[0]:
            continue
        mat = re.search(r'"material" "([^"]+)"', block).group(1)
        al = re.search(r'alphas\s*\{(.*?)\}', block, re.S).group(1)
        vals = [float(v) for row in re.findall(r'"row\d+" "([^"]*)"', al) for v in row.split()]
        out.append((mat, vals))
    return out


scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmg{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
install_copy()
e = Ed(tag, scale=scale)
try:
    e.settle(10)
    # 1) the files: every ground, what its squares show
    for key in LOOKS:
        r = e.call(cmd='new_map', name=f'grunt {key}', size='small', ground=key, time='day', dir=MAPS, force=True)
        e.wait_loaded()
        path = (e.app().get('map') or '').replace('\\', '/')
        sq = squares(open(path, encoding='utf-8').read())
        mats = {m for m, _ in sq}
        alphas = {round(v) for _, a in sq for v in a}
        check(len(sq) == 64 and len(mats) == 1 and len(alphas) == 1, f'{key}: 64 squares, one material and one alpha: {len(sq)} {mats} {alphas}')
        mat, a = next(iter(mats)), next(iter(alphas))
        content = os.path.dirname(path) + '/content'
        shader, keys = vmt(mat, content)
        shown = keys.get('$basetexture2') if shader == 'worldvertextransition' and a >= 128 else keys.get('$basetexture')
        refl = reflectivity(shown) if shown else None
        check(refl is not None and LOOKS[key](*refl), f'{key}: {mat} at alpha {a} shows {shown}, colour {refl and [round(x, 3) for x in refl]}')
        # «Тропа» and the brush paint by the blend alpha: both textures have to be in the game
        both = [keys.get('$basetexture'), keys.get('$basetexture2')]
        paintable = shader == 'worldvertextransition' and all(t and reflectivity(t) is not None for t in both)
        check(paintable, f'{key}: {mat} is a blend of two textures the game has: {both}')
        # a map's own blend: one file in its content folder, only stock textures inside, named for the owner
        if mat.lower().startswith('rh_'):
            files = [os.path.relpath(os.path.join(d, f), content).replace('\\', '/') for d, _, fs in os.walk(content) for f in fs]
            check(sorted(files) == sorted([f'materials/{mat.lower()}.vmt', 'names.json']), f'{key}: the map carries only its blend: {files}')
            names = json.load(open(content + '/names.json', encoding='utf-8'))
            check(names.get(f'materials/{mat.lower()}.vmt') in ('Снег', 'Песок'), f'{key}: named for the owner: {names}')

    # 2) the editor: grass and dirt through the card, the same low side view
    seen, seen_shot = {}, {}
    for key in ('grass', 'dirt', 'rock'):
        e.call(cmd='app', op='close', force=True) if e.app().get('map') else None
        e.wait_rect('start:new')
        e.click('start:new', frames=6)
        e.click('newmap:name')
        e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': f'Вид {key}'}, frames=4)
        e.click('newmap:size:small')
        e.click(f'newmap:ground:{key}')
        e.click('newmap:time:day')
        e.click('newmap:create', frames=6)
        e.wait_loaded()
        t0 = __import__('time').time()
        while __import__('time').time() - t0 < 8:
            if e.ui().get('tour') is not None:
                e.key('Escape', frames=6)
                break
            e.settle(3)
        if e.rect('starter:close'):
            e.click('starter:close', frames=4)
        # «Как пользоваться» opens by itself on the first start of a clean profile
        e.key('Escape', frames=4)
        e.call(cmd='camera', pos=[0, -1900, 90], ang=[6, 90])
        e.settle(30)
        shot = e.shot(f'side_{key}')
        # the middle of the 3D view, below the horizon: left of the side panel, right of the tool column
        w, h = struct.unpack_from('>II', open(shot, 'rb').read(), 16)
        box = [w * 0.25, h * 0.74, w * 0.55, h * 0.9]
        seen[key] = mean_rgb(shot, box)
        seen_shot[key] = shot
        print(key, 'ground in the shot', [round(c) for c in seen[key]], shot, flush=True)
    r, g, b = seen['grass']
    check(g > r * 1.05 and g > b * 1.3, f'grass is green on screen: {[round(c) for c in seen["grass"]]}')
    # rock that is not a blend was drawn as horizontal stripes: rows of the ground differ far more than columns
    # mean brightness of each pixel row and each pixel column over the ground; stripes make neighbouring rows jump
    w, h, ch, px = png_rgb(seen_shot['rock'])
    xs, ys = range(int(w * 0.2), int(w * 0.7), 2), range(int(h * 0.5), int(h * 0.95))
    row = [sum(px[y][x * ch] + px[y][x * ch + 1] + px[y][x * ch + 2] for x in xs) / len(xs) for y in ys]
    col = [sum(px[y][x * ch] + px[y][x * ch + 1] + px[y][x * ch + 2] for y in ys) / len(ys) for x in xs]
    jumps = lambda v: sum(abs(a - b) for a, b in zip(v, v[1:])) / (len(v) - 1)
    # measured: striped rock 9.1 / 2.0, dirt 3.1 / 2.2, grass 3.8 / 2.0
    check(jumps(row) < jumps(col) * 3, f'rock without horizontal stripes: row-to-row {jumps(row):.1f}, column-to-column {jumps(col):.1f}')
    share = lambda c: c[1] / max(sum(c), 1)
    check(share(seen['grass']) > share(seen['dirt']) + 0.02, f'grass greener than dirt: {share(seen["grass"]):.3f} vs {share(seen["dirt"]):.3f}')
finally:
    e.stop()
finish()
