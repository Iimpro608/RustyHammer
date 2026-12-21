"""«Яркость и цвет» in a sandbox (RH_ASSETS_SB, WF_EXE as for the other assets_* checks): three brick pillars and three own-PBR pillars; one of each darker, one lighter,
one lighter and bluer; files of the variants appear in the map's content; undo, «Как было», «Так везде»; save and
open again."""
import json, os, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

tag = 'tone'
install_copy()
for d in (W + '/out', W + '/autosave', W + '/lad', MAPS):
    shutil.rmtree(d, ignore_errors=True)

OWN = 'C:/Users/user/Documents/RustyHammer/packs/my_textures/materials/mytex_0bf97d'
PBR = 'mytex_0bf97d/bricks075b_1k_jpg'
BRICK = 'brick/brickwall001a'

d = f'{MAPS}/rhtest'
os.makedirs(d + '/content/materials/mytex_0bf97d')
for f in os.listdir(OWN):
    if f.startswith('bricks075b_1k_jpg'):
        shutil.copy2(f'{OWN}/{f}', f'{d}/content/materials/mytex_0bf97d/{f}')
t = 16
solids = [
    box(-t, -t, -t, 512 + t, 512 + t, 0, 'DEV/DEV_MEASUREGENERIC01B', 2),
    box(-t, -t, 0, 0, 512 + t, 256, 'DEV/DEV_MEASUREGENERIC01B', 4),
    box(512, -t, 0, 512 + t, 512 + t, 256, 'DEV/DEV_MEASUREGENERIC01B', 5),
    box(0, -t, 0, 512, 0, 256, 'DEV/DEV_MEASUREGENERIC01B', 6),
    box(0, 512, 0, 512, 512 + t, 256, 'DEV/DEV_MEASUREGENERIC01B', 7),
]
PIL = {}
for k in range(6):
    x = 16 + k * 82
    sid = 20 + k
    mat = (BRICK if k < 3 else PBR).upper()
    solids.append(box(x, 400, 0, x + 72, 460, 200, mat, sid))
    PIL[k] = sid
vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
       'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
       + ''.join(solids) + '}\n'
       'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n'
       'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "256 256 200"\n}\n')
open(f'{d}/rhtest.vmf', 'w', newline='\r\n').write(vmf)
json.dump({'format': 1, 'name': 'rhtest', 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/rhtest.rhproj', 'w'), indent=1)
VMF = f'{d}/rhtest.vmf'
CONTENT = f'{d}/content'


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def pick(ed, sid):
    ed.call(cmd='face', op='clear')
    for s in range(6):
        ed.call(cmd='face', op='select', brush=sid, side=s, add=True)
    return ed.call(cmd='face', op='info')


def mat_of(ed, sid, side=5):
    ed.call(cmd='face', op='clear')
    ed.call(cmd='face', op='select', brush=sid, side=side)
    return ed.call(cmd='face', op='info')['material']


def view(ed, name):
    ed.call(cmd='face', op='clear')
    ed.call(cmd='camera', pos=[256, 120, 110], ang=[5, 90])
    ed.settle(20)
    return ed.shot(name)


# ------------------------------------------------------------------ DXT1/DXT5 mean colour of a VTF's top mip

def c565(v):
    return ((v >> 11) & 31) * 255 / 31, ((v >> 5) & 63) * 255 / 63, (v & 31) * 255 / 31


def vtf_mean(b):
    hsz = struct.unpack_from('<I', b, 12)[0]
    w, h = struct.unpack_from('<HH', b, 16)
    frames = struct.unpack_from('<H', b, 24)[0]
    fmt = struct.unpack_from('<i', b, 52)[0]
    mips = b[56]
    tf = struct.unpack_from('<i', b, 57)[0]
    tw, th = b[61], b[62]
    bs = {13: 8, 15: 16, 14: 16}[fmt]
    size = lambda W_, H_: max(1, (W_ + 3) // 4) * max(1, (H_ + 3) // 4) * bs
    off = hsz
    if tf != -1 and tw:
        off += size(tw, th) if tf in (13,) else 0
    for m in range(mips - 1, 0, -1):
        off += size(max(1, w >> m), max(1, h >> m)) * frames
    acc = [0.0, 0.0, 0.0]
    n = 0
    for k in range(size(w, h) // bs):
        p = off + k * bs + (8 if bs == 16 else 0)
        c0, c1, bits = struct.unpack_from('<HHI', b, p)
        a, bb = c565(c0), c565(c1)
        if c0 > c1 or bs == 16:
            pal = [a, bb, tuple((2 * x + y) / 3 for x, y in zip(a, bb)), tuple((x + 2 * y) / 3 for x, y in zip(a, bb))]
        else:
            pal = [a, bb, tuple((x + y) / 2 for x, y in zip(a, bb)), (0, 0, 0)]
        for i in range(16):
            c = pal[(bits >> (2 * i)) & 3]
            for j in range(3):
                acc[j] += c[j]
            n += 1
    return [x / n for x in acc]


ed = Ed(tag, args=[VMF])
try:
    ed.wait_loaded()
    ed.key('g', frames=6)
    before = view(ed, '1_before')

    # darker, lighter, lighter and bluer: brick (game) and own PBR
    for base, src in ((0, BRICK), (3, PBR)):
        pick(ed, PIL[base])
        r = ed.call(cmd='tone', op='set', light=-40)
        check(r['faces'] == 6, f'{src}: six faces darker {r}')
        pick(ed, PIL[base + 1])
        ed.call(cmd='tone', op='set', light=40)
        pick(ed, PIL[base + 2])
        ed.call(cmd='tone', op='set', light=20)
        ed.call(cmd='tone', op='set', hue=210, tint=40)
        check(mat_of(ed, PIL[base]) == f'rh_tone/l-40/{src}', f'{src}: darker variant name')
        check(mat_of(ed, PIL[base + 1]) == f'rh_tone/l40/{src}', f'{src}: lighter variant name')
        check(mat_of(ed, PIL[base + 2]) == f'rh_tone/l20t210x40/{src}', f'{src}: the tint joins the light, counted from the original')
    info = ed.call(cmd='face', op='material_info', material=f'rh_tone/l-40/{PBR}')
    src_info = ed.call(cmd='face', op='material_info', material=PBR)
    check(info['loaded'] and info['relief'] == src_info['relief'] and info['shine'] == src_info['shine'], f'PBR variant keeps relief and shine: {info} vs {src_info}')
    after = view(ed, '2_after')

    # files of the variants appear in the map's content, made from the originals
    vtf = f'{CONTENT}/materials/rh_tone/l-40/{BRICK}.vtf'
    wait(lambda: os.path.isfile(vtf) and os.path.isfile(f'{CONTENT}/materials/rh_tone/l20t210x40/{PBR}_pbr.vmt'), 'variant files written', 30)
    orig = vtf_mean(hl2_file(f'materials/{BRICK}.vtf'))
    dark = vtf_mean(open(vtf, 'rb').read())
    ratio = sum(dark) / sum(orig)
    check(abs(ratio - 2 ** (-40 / 50)) < 0.05, f'darker brick file: mean {orig} -> {dark}, ratio {ratio:.3f} (want {2 ** (-40 / 50):.3f})')
    blue = vtf_mean(open(f'{CONTENT}/materials/rh_tone/l20t210x40/{BRICK}.vtf', 'rb').read())
    check(blue[2] / max(blue[0], 1) > orig[2] / max(orig[0], 1), f'bluer brick: {orig} -> {blue}')
    pv = open(f'{CONTENT}/materials/rh_tone/l-40/{PBR}.vmt', encoding='utf-8').read()
    check(f'"$basetexture" "rh_tone/l-40/{PBR}"' in pv and f'"$bumpmap" "{PBR}_normal"' in pv and f'"$fallbackmaterial" "rh_tone/l-40/{PBR}_pbr"' in pv, f'PBR variant material: {pv}')
    pp = open(f'{CONTENT}/materials/rh_tone/l-40/{PBR}_pbr.vmt', encoding='utf-8').read()
    check(f'"$mraotexture" "{PBR}_mrao"' in pp and f'"$basetexture" "rh_tone/l-40/{PBR}"' in pp, f'PBR companion: {pp}')
    sizes = {}
    for root, _, fs in os.walk(f'{CONTENT}/materials/rh_tone'):
        for f in fs:
            sizes[os.path.relpath(f'{root}/{f}', CONTENT).replace('\\', '/')] = os.path.getsize(f'{root}/{f}')
    print(json.dumps(sizes, indent=1))
    st = ed.call(cmd='tone', op='info')
    check(st['variants'] == 6, f'six variants on the map: {st}')

    # a slider dragged by hand is one undo step
    pick(ed, PIL[1])
    ed.settle(6)
    r = ed.wait_rect('tone:light')
    y = (r[1] + r[3]) / 2
    ed.inp({'move': [r[0] + 8, y]}, {'press': 'left'}, {'move': [r[0] + 30, y]}, {'wait': 3}, {'move': [r[0] + 60, y]}, {'wait': 3}, {'move': [r[0] + 90, y]}, {'wait': 3}, {'release': 'left'}, frames=8)
    dragged = mat_of(ed, PIL[1])
    check(dragged != f'rh_tone/l40/{BRICK}' and dragged.endswith(BRICK), f'the drag changed the tone: {dragged}')
    ed.ctrl('z', frames=10)
    check(mat_of(ed, PIL[1]) == f'rh_tone/l40/{BRICK}', f'one undo takes the whole drag back: {mat_of(ed, PIL[1])}')

    # the «Теплее» button through the card
    pick(ed, PIL[0])
    ed.settle(6)
    ed.click('tone:warm', frames=8)
    check(mat_of(ed, PIL[0]) == f'rh_tone/l-40t30x25/{BRICK}', f'«Теплее» adds a warm tint: {mat_of(ed, PIL[0])}')
    ed.ctrl('z', frames=10)
    check(mat_of(ed, PIL[0]) == f'rh_tone/l-40/{BRICK}', 'undo of «Теплее»')

    # «Как было»
    pick(ed, PIL[4])
    ed.call(cmd='tone', op='reset')
    check(mat_of(ed, PIL[4]) == PBR, f'«Как было» gives the original: {mat_of(ed, PIL[4])}')
    ed.ctrl('z', frames=10)
    check(mat_of(ed, PIL[4]) == f'rh_tone/l40/{PBR}', 'and undo brings the variant back')

    # «Так везде» from the dark pillar: every brick face, one step
    pick(ed, PIL[0])
    r = ed.call(cmd='tone', op='everywhere')
    check(r['faces'] == 12, f'«Так везде» changed the other brick pillars: {r}')
    check(all(mat_of(ed, PIL[k]) == f'rh_tone/l-40/{BRICK}' for k in range(3)), 'every brick face is the dark variant')
    view(ed, '3_everywhere')
    ed.ctrl('z', frames=10)
    check([mat_of(ed, PIL[k]) for k in range(3)] == [f'rh_tone/l-40/{BRICK}', f'rh_tone/l40/{BRICK}', f'rh_tone/l20t210x40/{BRICK}'], 'one undo takes «Так везде» back')

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
finally:
    ed.stop()

text = open(VMF, encoding='utf-8').read().upper()
check(f'RH_TONE/L-40/{BRICK.upper()}' in text and f'RH_TONE/L20T210X40/{PBR.upper()}' in text, 'the map file names the variants')

ed = Ed(tag + 'r', args=[VMF])
try:
    ed.wait_loaded()
    ed.key('g', frames=6)
    check(mat_of(ed, PIL[3]) == f'rh_tone/l-40/{PBR}', 'after opening again the faces keep their variants')
    view(ed, '4_reopened')
    r = ed.call(cmd='tone', op='bake')
    check(r['variants'] == 6, f'bake before a build: {r}')
finally:
    ed.stop()
finish()
