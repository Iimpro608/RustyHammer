"""Game objects with a world model are drawn as that model: 300 weapons, ammo, kits, chargers and people on a
small map. Each of them is picked by its model (the click box is the model's, not a marker's); a sound and a
teleport exit stay markers. What a frame costs (drawn all the time, no vsync, no frame limit) with all 300 in view as
models, as plain markers, and with none of them, back to back on the same scene. Usage: assets_gamemodels.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'gamemodels_{str(scale).replace(".", "")}'
install_copy()
CLASSES = ['weapon_smg1', 'weapon_shotgun', 'weapon_crowbar', 'item_ammo_smg1', 'item_box_buckshot', 'item_healthkit',
           'item_healthvial', 'item_battery', 'npc_citizen', 'npc_zombie', 'npc_combine_s', 'npc_metropolice']


def ents(cls_of):
    out = []
    for i in range(300):
        x, y = 24 + (i % 20) * 23, 24 + (i // 20) * 30
        out.append(f'entity\n{{\n\t"id" "{1000 + i}"\n\t"classname" "{cls_of(i)}"\n\t"angles" "0 {i * 37 % 360} 0"\n\t"origin" "{x} {y} 0"\n}}\n')
    out.append('entity\n{\n\t"id" "1400"\n\t"classname" "ambient_generic"\n\t"message" "ambient/fire/fire_small_loop1.wav"\n\t"origin" "480 480 32"\n}\n')
    out.append('entity\n{\n\t"id" "1401"\n\t"classname" "info_teleport_destination"\n\t"targetname" "exit1"\n\t"origin" "40 480 0"\n}\n')
    return ''.join(out)


def frame_ms(ed, seconds=8):
    """Median frame time over wall-clock seconds, the camera still, frames drawn all the time."""
    ed.call(cmd='perf', reset=True)
    time.sleep(seconds)
    p = ed.call(cmd='perf', reset=True)
    # all threads' processor time per frame: what a frame costs even when the frames come at a fixed pace
    cpu = p.get('cpu_core_pct', 0) / 100 * p.get('seconds', 0) * 1000 / max(1, p.get('frames', 1))
    return p.get('ms_p50'), p.get('frames'), round(cpu, 2)


FAST = {'WF_CONTINUOUS': '1'}
sp = W + '/settings.json'
s0 = json.load(open(sp, encoding='utf-8')) if os.path.exists(sp) else {}
s0.update({'vsync': False, 'fps_limit': 0, 'background_fps': 0})
json.dump(s0, open(sp, 'w', encoding='utf-8'))

results = {}
cpu = {}
for label, cls_of in (('none', None), ('markers', lambda i: 'info_target'), ('models', lambda i: CLASSES[i % len(CLASSES)])):
    vmf = make_map(f'rhgm_{label}', ents(cls_of) if cls_of else '', roof=False)
    ed = Ed(f'{tag}_{label}', args=[vmf], scale=scale, extra_env=FAST)
    try:
        ed.wait_loaded()
        ed.call(cmd='camera', pos=[256, 60, 520], ang=[62, 90])
        ed.settle(30)
        results[label], frames, cpu[label] = frame_ms(ed)
        print(label, results[label], 'ms median over', frames, 'frames,', cpu[label], 'ms of processor time a frame', flush=True)
        ed.shot('view')
        if label == 'models':
            ui = ed.call(cmd='ui')
            picked = {}
            for i in (0, 3, 5, 7, 8, 9):
                # through the middle of the drawn box: a gun's origin is at its grip, beside the model
                e = [x for x in ed.call(cmd='list', **{'class': CLASSES[i % len(CLASSES)]}, limit=400)['entities'] if x['id'] == 1000 + i][0]
                b = e.get('box') or [e['origin'], e['origin']]
                r = ed.call(cmd='raycast', **{'from': [(b[0][0] + b[1][0]) / 2, (b[0][1] + b[1][1]) / 2, 200], 'dir': [0, 0, -1]})
                picked[CLASSES[i % len(CLASSES)]] = r
            print('raycasts', json.dumps(picked, ensure_ascii=False)[:600], flush=True)
            for c, r in picked.items():
                e = (r or {}).get('entity') or {}
                z = ((r or {}).get('point') or [0, 0, 0])[2]
                check(e.get('class') == c, f'{c}: a ray from above hits it: {e.get("class")} at z {z:.1f}')
                if c.startswith('npc_'):
                    check(z > 40, f'{c}: the ray stops on the head of the model, not on a marker: z {z:.1f}')
            ed.call(cmd='camera', pos=[110, 2, 64], ang=[18, 90])
            ed.settle(20)
            ed.shot('close')
    finally:
        ed.stop()
print('frame ms', results, flush=True)
none, mk, md = (results.get(k) or 99 for k in ('none', 'markers', 'models'))
print(f'300 objects: {md} ms a frame as models, {mk} ms as markers, {none} ms without them; processor time a frame {cpu}', flush=True)
check(md - none <= 1.0, f'300 game objects as models cost at most 1 ms of the frame: {md} against {none} ms')
check(mk - none <= 1.0, f'300 markers cost at most 1 ms of the frame: {mk} against {none} ms')
finish()
if not FAILS:
    for n in ('none', 'markers', 'models'):
        shutil.rmtree(f'{MAPS}/rhgm_{n}', ignore_errors=True)
