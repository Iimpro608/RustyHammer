"""buildmodes.py (argv[1], rewritten in place): the reuse of a previous build also depends on the files the build
reads, not only on the map text.

Before: the state held hashes of the map text alone. The same map built again was «не менялась» even when a model
file had appeared, been rebuilt or gone, or when the search folders had changed (the project's content folder
added) — the old BSP came back, with the copies vbsp had dropped still missing.

After, the state also holds
  models  the search folders in order, and for every model an entity names the loose .mdl/.vvd/.dx90.vtx/.phy it
          resolves to with size and time. A change puts the models in again (vbsp -onlyents) and repacks; a full
          build relights as for moved props.
  mats    the loose .vmt each brush material resolves to. A change rebuilds everything: the material decides
          surface flags and texture size.
  packed  size and time of every file the last pack took from disk. A change repacks even when no stage runs.
A state written before this has none of the three, so the first build after the patch runs in full once.

Not covered: files inside VPKs, textures and includes behind a .vmt, materials of models that the last pack did
not take from disk."""
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()
if 'def resources(' in s:
    sys.exit(f'{p}: already has resources()')
todo = []


def rep(a, b):
    todo.append((a, b))


rep('''# ---------------------------------------------------------------- area cut
''', '''MODEL_FILES = ('.mdl', '.vvd', '.dx90.vtx', '.phy')


def search_dirs():
    """Folders the compilers and the packer read loose files from, first wins: the list every build sets up."""
    import assets
    assets.widen_build_path()
    from sites.pipeline import search_dirs as dirs
    return [str(d) for d in dirs()] + [str(C.GAME)]


def file_stamp(dirs, rel):
    """The loose file a name resolves to with its size and time; '' when it is in a VPK or nowhere."""
    for d in dirs:
        try:
            st = os.stat(os.path.join(d, rel))
        except OSError:
            continue
        return f'{d}|{st.st_size}|{st.st_mtime_ns}'
    return ''


def resources(text):
    """Hashes of the files the build reads for this map: models (with the search folders) and brush materials."""
    dirs = search_dirs()
    names = lambda key, tail: sorted({m.lower().replace('\\\\', '/') for m in re.findall(r'^\\s*"%s"\\s+"([^"]+%s)"' % (key, tail), text, re.M | re.I)})
    models = list(dirs)
    for m in names('model', r'\\.mdl'):
        models += [f'{m}{ext}={file_stamp(dirs, m[:-4] + ext)}' for ext in MODEL_FILES]
    mats = [f'{m}={file_stamp(dirs, "materials/" + m + ".vmt")}' for m in names('material', '')]
    return dict(models=digest(*models), mats=digest(*mats))


def packed_state(final):
    """Size and time of every file the last pack took from disk, its own extracts aside (pack rewrites those)."""
    final = Path(final)
    try:
        lines = (final / 'pack_list.txt').read_text(encoding='utf-8').splitlines()
    except OSError:
        return ''
    parts = []
    for name, disk in zip(lines[0::2], lines[1::2]):
        if final in Path(disk).parents:
            continue
        try:
            st = os.stat(disk)
            parts.append(f'{name}|{st.st_size}|{st.st_mtime_ns}')
        except OSError:
            parts.append(f'{name}|missing')
    return digest(*parts)


# ---------------------------------------------------------------- area cut
''')

rep('''    reusable = (mode != 'area' and prev.get('ok') and prev.get('geom') == fp['geom'] and Path(base_bsp).exists()
''', '''    reusable = (mode != 'area' and prev.get('ok') and prev.get('geom') == fp['geom'] and prev.get('mats') == fp.get('mats')
                and Path(base_bsp).exists()
''')

rep('''    if prev.get('ents') == fp['ents']:
''', '''    files_same = prev.get('models') == fp.get('models')
    if prev.get('ents') == fp['ents'] and files_same:
''')

rep('''    props_moved = prev.get('props') != fp['props']
''', '''    props_moved = prev.get('props') != fp['props'] or not files_same
''')

rep('''    return 'onlyents', None, (quality if need_rad else None), why
''', '''    if prev.get('ents') == fp['ents']:
        why = 'карта та же, но изменились файлы моделей или папки ресурсов: модели ставятся заново' + ('; свет пересчитывается' if need_rad else '; свет прежний')
    return 'onlyents', None, (quality if need_rad else None), why
''')

rep('''    fp = fingerprint(text)
    prev = load_json(Path(out_dir) / STATE, {})
''', '''    fp = fingerprint(text)
    fp.update(resources(text))
    prev = load_json(Path(out_dir) / STATE, {})
''')

rep('''    fp = fingerprint(text)
    state_p = work / STATE
''', '''    fp = fingerprint(text)
    fp.update(resources(text))
    state_p = work / STATE
''')

rep('''    if not (vbsp_mode or vis_q or rad_q) and (work / 'final' / f'{test_name}.bsp').exists() and prev.get('pack') == mode:
''', '''    if (not (vbsp_mode or vis_q or rad_q) and (work / 'final' / f'{test_name}.bsp').exists() and prev.get('pack') == mode
            and prev.get('packed') == packed_state(work / 'final')):
''')

rep('''        state['pack'] = mode
''', '''        state['pack'] = mode
        state['packed'] = packed_state(final)
''')

missing = [a for a, _ in todo if s.count(a) != 1]
if missing:
    sys.exit(f'{p}: not patched, {len(missing)} of {len(todo)} anchors not found exactly once:\n' + '\n'.join('  ' + a.strip().splitlines()[0] for a in missing))
for a, b in todo:
    s = s.replace(a, b)
open(p, 'w', encoding='utf-8', newline='').write(s)
print('patched', p)
