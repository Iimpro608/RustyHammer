"""Patch for build_hammer/tools/edits.py: the model check at save parses each game VPK directory once.

assets.mount_fs() and assets.build_fs() both open the same 8 game VPKs, so a save that placed or switched a
model parsed every directory twice (0.35 s each time). The patch builds each VPKFileSystem once per process
and keeps the parsed directory on disk between saves, keyed by the file's size and time stamp and by the
srctools version. Results of the check are unchanged: the same objects answer the same lookups.

usage: python vpk_index_edits.py <edits.py>   (asserts on its anchors, writes in place)"""
import sys

p = sys.argv[1]
s = open(p, encoding='utf-8', newline='').read()
nl = '\r\n' if '\r\n' in s else '\n'
s = s.replace('\r\n', '\n')

old_call = '''    import assets
    from wf_palette import model_header, ban_label
    fa, fb = assets.mount_fs(), assets.build_fs()
'''
new_call = '''    import assets
    from wf_palette import model_header, ban_label
    with shared_vpks():
        fa, fb = assets.mount_fs(), assets.build_fs()
'''
anchor = '''def model_warnings(placed):
'''
helper = '''class shared_vpks:
    """While open, every VPKFileSystem check_mounts and the pipeline make is built once per VPK and read from
    a disk copy of its parsed directory when the file has not changed since."""
    _made = {}

    def __enter__(self):
        import check_mounts
        from hcommon import SP
        self.mods = [m for m in (check_mounts, SP) if hasattr(m, 'VPKFileSystem')]
        self.orig = [m.VPKFileSystem for m in self.mods]
        for m in self.mods:
            m.VPKFileSystem = self.vpk
        return self

    def __exit__(self, *exc):
        for m, f in zip(self.mods, self.orig):
            m.VPKFileSystem = f
        return False

    def vpk(self, path):
        import pickle, tempfile
        from importlib.metadata import version
        from srctools.filesys import VPKFileSystem
        path = Path(path)
        st = path.stat()
        key = (str(path.resolve()).lower(), st.st_size, st.st_mtime_ns, version('srctools'))
        if key in self._made:
            return self._made[key]
        root = Path(os.environ.get('WF_VPK_CACHE') or Path(tempfile.gettempdir()) / 'wf_vpk_index')
        name = re.sub(r'[^a-z0-9]+', '_', key[0])[-80:] + '.pickle'
        fs = None
        try:
            with open(root / name, 'rb') as f:
                saved_key, fs = pickle.load(f)
            if saved_key != key:
                fs = None
        except Exception:
            fs = None
        if fs is None:
            fs = VPKFileSystem(path)
            try:
                root.mkdir(parents=True, exist_ok=True)
                tmp = root / (name + f'.{os.getpid()}.tmp')
                with open(tmp, 'wb') as f:
                    pickle.dump((key, fs), f, protocol=pickle.HIGHEST_PROTOCOL)
                os.replace(tmp, root / name)
            except Exception:
                pass
        self._made[key] = fs
        return fs


'''
assert s.count(old_call) == 1, 'model_warnings call anchor'
assert s.count(anchor) == 1, 'model_warnings def anchor'
assert 'class shared_vpks' not in s, 'already patched'
s = s.replace(old_call, new_call)
s = s.replace(anchor, helper + anchor)
open(p, 'w', encoding='utf-8', newline='').write(s.replace('\n', nl))
print('patched', p)
