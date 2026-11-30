"""hcommon.py (argv[1], rewritten in place): the generator's pipeline is imported on first use of hcommon.SP,
not by every tool that only needs the paths. It pulls in scipy, half a second of each `edits.py save`.
Whoever reads SP (assets, content_roots, edits.py build/plan, regen.py) still gets the Div set added first."""
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()


def rep(a, b):
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)


rep('''import content as C                                 # noqa: E402  (gen/content.py)
import sites.pipeline as SP                         # noqa: E402
''', '''import content as C                                 # noqa: E402  (gen/content.py)
''')
rep('''# run.py adds the Div set on top of the pipeline's list
if CAND / '3319892423' not in SP.EXTRA_DIRS:
    SP.EXTRA_DIRS.append(CAND / '3319892423')
''', '''def _sp():
    import sites.pipeline as SP
    # run.py adds the Div set on top of the pipeline's list
    if CAND / '3319892423' not in SP.EXTRA_DIRS:
        SP.EXTRA_DIRS.append(CAND / '3319892423')
    return SP


def __getattr__(name):
    # `from hcommon import SP` and hcommon.SP import the pipeline (and scipy with it) only when asked for
    if name == 'SP':
        return _sp()
    raise AttributeError(f'module {__name__!r} has no attribute {name!r}')
''')
rep('''    for p in SP.search_dirs() + sorted(''', '''    for p in _sp().search_dirs() + sorted(''')
open(p, 'w', encoding='utf-8', newline='').write(s)
print('patched', p)
