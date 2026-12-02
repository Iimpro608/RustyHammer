"""«Собрать только часть карты»: a cordon drawn in the view, resized by a handle, saved, reopened, built.

Through real input on a small map of its own:
- «Оптимизация» (Alt+7), «Нарисовать область» starts the cordon; a drag on the ground draws it around one marker and not the other;
- the handle on its east side drags that side out; Esc stops editing;
- the panel's switch shows it on; Ctrl+S writes a `cordons` block with that box;
- reopened, the same cordon is back; another change saved leaves that block byte for byte;
- a draft build keeps the markers inside and drops the one outside, sealed with sky walls as Hammer seals
  a cordon, the player starting inside.

usage: cordon.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

e = Ed()
e.wait_loaded()
e.settle(20)
d = new_map(e, 'cordon')
e.settle(30)
e.call(cmd='settings', set={'simple': False})
path = e.call(cmd='status').get('map')
e.check(bool(path), f'map open: {path}')
g = 0.0
IN, OUT = [0, 0], [1100, 900]
for name, p in (('inside', IN), ('outside', OUT)):
    e.call(cmd='place', **{'class': 'info_target'}, pos=[p[0], p[1], g + 16], ground=False)
e.settle(10)


def cord():
    return e.ui().get('cordon') or {}


def targets_in(text):
    return [b for b in re.findall(r'\{[^{}]*\}', text) if '"classname" "info_target"' in b]


# ---------------------------------------------------------------- draw it
e.call(cmd='camera', pos=[300, -900, 1900], ang=[62, 90])
e.settle(10)
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
ed_btn = e.mark('cordon:edit', timeout=5)
if ed_btn is None:
    # further down the panel
    tools = e.mark('opt:tools')
    if tools:
        e.inp({'move': centre(tools)}, *[{'wheel': -3.0} for _ in range(4)], frames=6)
    ed_btn = e.mark('cordon:edit', timeout=5)
if e.check(ed_btn is not None, '«Оптимизация» has «Нарисовать область»'):
    e.click(centre(ed_btn), frames=8)
e.check(until(lambda: cord().get('edit'), 5), 'it starts drawing the cordon')
vr = e.ui()['view_rect']

# a drag across the middle of the view, around the inside marker only
cx, cy = (vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2
a, b = [cx - 170, cy - 90], [cx + 120, cy + 130]
e.drag(a, b, frames=20)
c = until(lambda: cord().get('list'), 5)
e.check(bool(c), f'a drag on the ground draws a cordon ({cord()})')
k = c[0] if c else {'lo': [0, 0, 0], 'hi': [0, 0, 0]}
inside = lambda p, k: all(k['lo'][i] < p[i] < k['hi'][i] for i in range(2))
e.check(inside(IN, k) and not inside(OUT, k), f'it holds the inside marker and not the other ({k["lo"]} .. {k["hi"]})')
e.check(cord().get('active') is True, 'a new cordon is switched on')
e.shot('cordon_drawn')

# ---------------------------------------------------------------- resize by a handle
gx = until(lambda: e.ui().get('rects', {}).get('cordon:grip:0:0:x+'), 5)
if e.check(gx is not None, 'the handle on the east side is on show'):
    was = k['hi'][0]
    p = centre(gx)
    e.drag(p, [p[0] + 60, p[1]], frames=20)
    k2 = until(lambda: (cord().get('list') or [k])[0] if (cord().get('list') or [k])[0]['hi'][0] != was else None, 5)
    e.check(k2 is not None and k2['hi'][0] > was + 16 and k2['lo'] == k['lo'], f'dragging it moves only that side out ({was} -> {k2 and k2["hi"][0]})')
    k = k2 or k
    e.shot('cordon_resized')
e.key('Escape', frames=6)
e.check(not cord().get('edit'), 'Esc stops editing it')

# ---------------------------------------------------------------- the panel and the save
on = e.mark('cordon:on')
e.check(on is not None, 'the panel shows «Собирать только отмеченные области»')
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
e.check(until(lambda: not e.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
text = open(path, encoding='utf-8', errors='replace').read()
m = re.search(r'cordons\s*\{.*?\n\}\r?\n', text, re.S)
block = m.group(0) if m else ''
lo = '(%s)' % ' '.join(str(int(v)) for v in k['lo'])
hi = '(%s)' % ' '.join(str(int(v)) for v in k['hi'])
e.check('"active" "1"' in block and lo in block and hi in block, f'the file has the cordons block with that box: {block[:300]!r}')
e.check(text.count('cordons') == 1 and not re.search(r'^cordon\s*$', text, re.M), 'one cordons block, no stray old one')

# ---------------------------------------------------------------- reopened, and untouched text kept
e.call(cmd='open', path=path, force=True)
e.wait_loaded()
e.settle(20)
r = until(lambda: cord().get('list'), 10)
e.check(bool(r) and r[0]['lo'] == k['lo'] and r[0]['hi'] == k['hi'] and cord().get('active'), f'reopened: the same cordon, switched on ({r})')
e.call(cmd='place', **{'class': 'info_target'}, pos=[IN[0] + 64, IN[1], g + 16], ground=False)
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
text2 = open(path, encoding='utf-8', errors='replace').read()
m2 = re.search(r'cordons\s*\{.*?\n\}\r?\n', text2, re.S)
e.check(len(targets_in(text2)) == 3 and m2 and m2.group(0) == block, 'another change saved: the cordons block byte for byte as before')

# ---------------------------------------------------------------- a draft build of the inside
t0 = time.time()
e.call(cmd='compile', op='dialog')
go = until(lambda: e.ui().get('rects', {}).get('build:go'), 10)
dm = e.ui().get('rects', {}).get('build:mode:draft')
if dm:
    e.click(centre(dm), frames=6)
if go:
    e.shot('cordon_build')
    e.click(centre(e.ui()['rects']['build:go']), frames=8)
else:
    e.call(cmd='compile', op='start', mode='draft')
job = None
while time.time() - t0 < 400:
    job = e.call(cmd='compile', op='status').get('job')
    if job and not job.get('running'):
        break
    time.sleep(1)
e.check(job and job.get('exit') == 0 and not job.get('error'), f'the build finished: {job and (job.get("mode"), job.get("exit"), job.get("error"))}')
import uxlib
root = os.path.dirname(os.path.abspath(uxlib.SHOTS))
bsps = [p for p in glob.glob(root + '/**/*.bsp', recursive=True) if os.path.getmtime(p) > t0]
e.check(bool(bsps), f'a BSP came out ({bsps})')
if bsps:
    data = open(max(bsps, key=os.path.getmtime), 'rb').read()

    def lump(i):
        ofs, ln = struct.unpack_from('<ii', data, 8 + i * 16)
        return data[ofs:ofs + ln]
    ents = [dict(re.findall(r'"([^"]+)" "([^"]*)"', x)) for x in re.findall(r'\{[^{}]*\}', lump(0).decode('latin1', 'replace'))]
    ts = [tuple(float(v) for v in x['origin'].split()) for x in ents if x.get('classname') == 'info_target']
    e.check(len(ts) == 2 and all(inside(p, k) for p in ts), f'BSP: the two markers inside, not the one outside ({ts})')
    names = lump(43).decode('latin1', 'replace').upper()
    e.check('TOOLS/TOOLSSKYBOX' in names, 'BSP: the cordon is sealed with sky walls')
    sp = [tuple(float(v) for v in x['origin'].split()) for x in ents if x.get('classname') == 'info_player_start']
    e.check(len(sp) == 1 and inside(sp[0], k), f'BSP: the player starts inside it ({sp})')

sys.exit(1 if e.done() else 0)
