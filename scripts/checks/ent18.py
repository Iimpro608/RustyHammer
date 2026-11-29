"""Review #18: a new brush entity of several solids, with an output, is recorded by edits.py save and replayed by
owner_edits.apply_text as one entity; a solid added to it in a later save joins it. Scratch copy only."""
import json, os, re, shutil, subprocess, sys
SB = r'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
T = SB + '/pyt18'
GEN = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
sys.path[:0] = [GEN, TOOLS]
os.environ.update(WF_EDIT_DIR=T + '/edit', WF_OUT_DIR=T + '/out', WF_OWNER_EDITS=T + '/oe.json', WF_EDIT_BASE=T + '/base')
import owner_edits as OE

fails = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        fails.append(msg)


def edits(*a):
    r = subprocess.run([sys.executable, TOOLS + '/edits.py', *a], capture_output=True, text=True, encoding='utf-8', env=os.environ)
    print('  edits.py', *a, '->', r.returncode, (r.stdout + r.stderr).strip()[-300:].replace('\n', '\n    '))
    return r


def box(x, sid):
    lo, hi = x, x + 64
    planes = (f'({lo} 64 64) ({hi} 64 64) ({hi} 0 64)', f'({lo} 0 0) ({hi} 0 0) ({hi} 64 0)', f'({lo} 64 64) ({lo} 0 64) ({lo} 0 0)',
              f'({hi} 64 0) ({hi} 0 0) ({hi} 0 64)', f'({hi} 64 64) ({lo} 64 64) ({lo} 64 0)', f'({hi} 0 0) ({lo} 0 0) ({lo} 0 64)')
    return OE.solid_text(dict(sides=[dict(plane=p, material='DEV/DEV_MEASUREGENERIC01B', uaxis='[1 0 0 0] 0.25', vaxis='[0 -1 0 0] 0.25',
                                          rotation='0', lightmapscale='16', smoothing_groups='0') for p in planes]), sid, range(sid + 1, sid + 7))


def doors(text):
    out = []
    for name, raw in OE.split_top(text):
        if name == 'entity' and '"classname" "func_door"' in raw and '"targetname" "t18_door"' in raw:
            out.append((len(OE.solid_spans(raw)), 'OnFullyOpen' in raw))
    return out


if os.path.exists(T):
    shutil.rmtree(T)
os.makedirs(T + '/base')
shutil.copyfile(r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf', T + '/base/rp_widowsfield_a1.gen.vmf')
edits('open', '--no-launch')
EDIT = T + '/edit/rp_widowsfield_a1.vmf'
base_text = open(T + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
text = open(EDIT, encoding='utf-8').read()

ent = ('entity\n{\n\t"id" "9100000"\n\t"classname" "func_door"\n\t"targetname" "t18_door"\n\t"speed" "100"\n'
       + box(0, 9100001) + box(64, 9100011)
       + '\tconnections\n\t{\n\t\t"OnFullyOpen" "t18_lamp,TurnOn,,0,-1"\n\t}\n}\n')
cam = text.index('\ncameras\n') + 1 if '\ncameras\n' in text else len(text)
new = text[:cam] + ent + text[cam:]
open(EDIT, 'w', encoding='utf-8', newline='\n').write(new)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
adds = [x for x in data['edits'] if x['op'] == 'add_solid']
print('  add records', [(x['id'], x.get('entity_ref')) for x in adds])
check(len(adds) == 2 and adds[1].get('entity_ref') == adds[0]['id'], 'two solids of one new entity: the second refers to the first')
out = OE.apply_text(base_text, data['edits'])[0]
check(doors(out) == [(2, True)], f'replayed as one func_door with both solids and its output: {doors(out)}')

# a later save adds a third solid to the same entity
text = open(EDIT, encoding='utf-8').read()
i = text.index('\tconnections', text.index('"t18_door"'))
text = text[:i] + box(128, 9100021) + text[i:]
open(EDIT, 'w', encoding='utf-8', newline='\n').write(text)
edits('save')
data = json.load(open(T + '/oe.json', encoding='utf-8'))
adds = [x for x in data['edits'] if x['op'] == 'add_solid']
print('  add records', [(x['id'], x.get('entity_ref')) for x in adds])
out = OE.apply_text(base_text, data['edits'])[0]
check(doors(out) == [(3, True)], f'after a second save still one func_door, now with three solids: {doors(out)}')
print('ALL OK' if not fails else f'{len(fails)} FAILS: {fails}')
