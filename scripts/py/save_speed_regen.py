"""regen.py (argv[1], rewritten in place): asks hcommon for the pipeline, so the Div set is still added before
generating now that hcommon imports the pipeline only on use (save_speed_hcommon.py)."""
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()
a = '''import hcommon  # noqa: F401  (gen on sys.path)
import build_map, owner_edits as OE
import sites.pipeline as SP
'''
b = '''import hcommon  # gen on sys.path
import build_map, owner_edits as OE
SP = hcommon.SP     # the pipeline with the Div set added
'''
assert s.count(a) == 1, a
s = s.replace(a, b)
open(p, 'w', encoding='utf-8', newline='').write(s)
print('patched', p)
