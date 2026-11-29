"""Review #1 and the replay insertion point: class change survives record + replay; remove-last + add keeps the add."""
import sys, tempfile, os, json
sys.path.insert(0, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
sys.path.insert(0, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen')
import edits as E
import owner_edits as OE

WORLD = 'versioninfo\n{\n\t"editorversion" "400"\n}\nworld\n{\n\t"id" "1"\n\t"classname" "worldspawn"\n}\n'


def ent(i, cls, model, origin):
    return f'entity\n{{\n\t"id" "{i}"\n\t"classname" "{cls}"\n\t"model" "{model}"\n\t"origin" "{origin}"\n\t"angles" "0 0 0"\n}}\n'


BASE = WORLD + ent(2, 'prop_static', 'models/a.mdl', '0 0 0') + ent(3, 'prop_static', 'models/b.mdl', '100 0 0')
fails = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg)
    if not c:
        fails.append(msg)


def record(own):
    d = tempfile.mkdtemp()
    a, b = os.path.join(d, 's.vmf'), os.path.join(d, 'o.vmf')
    open(a, 'w').write(BASE)
    open(b, 'w').write(own)
    data = dict(edits=[])
    rep = E.diff(a, b, {}, data)
    return data, rep


def classes(text):
    import re
    return re.findall(r'"classname" "(\w+)"[^}]*?"model" "([^"]+)"', text)


# class change on an unmarked generated prop
own = WORLD + ent(2, 'prop_static', 'models/a.mdl', '0 0 0') + ent(3, 'prop_dynamic', 'models/wagon.mdl', '100 0 0')
data, rep = record(own)
ops = [r['op'] for r in data['edits']]
check(ops == ['change'], f'class change recorded as one change: {ops}')
out, r = OE.apply_text(BASE, data['edits'])
check(('prop_dynamic', 'models/wagon.mdl') in classes(out) and not r['stale'], f'replay keeps the converted prop: {classes(out)}')

# remove the last original entity and add a new one
own = WORLD + ent(2, 'prop_static', 'models/a.mdl', '0 0 0') + ent(9, 'prop_static', 'models/c.mdl', '5 5 5')
data, rep = record(own)
ops = sorted(r['op'] for r in data['edits'])
check(ops == ['add', 'remove'], f'remove + add recorded: {ops}')
out, r = OE.apply_text(BASE, data['edits'])
cl = classes(out)
check(('prop_static', 'models/c.mdl') in cl and ('prop_static', 'models/b.mdl') not in cl, f'replay keeps the addition after removing the last entity: {cl}')
print('ALL OK' if not fails else f'FAILS {fails}')
