"""Compiles a map saved by the build-tool checks with vbsp++ into the sandbox and reports problems:
leaks, invalid or bad brushes, any line naming an rh_ key, warnings and model loading, and whether the
editor-only rh_part / rh_leaf keys reach the BSP.
Also counts brushes and sides per built part (the engine-limits cost).
usage: h_vbsp.py <saved vmf>"""
import re, shutil, subprocess, sys
from pathlib import Path

sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H

src = Path(sys.argv[1])
SB = Path(r'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse/vbsp')
SB.mkdir(parents=True, exist_ok=True)
out = SB / src.name
shutil.copy2(src, out)
for old in SB.glob(out.stem + '.*'):
    if old.suffix != '.vmf':
        old.unlink()
text = out.read_text(encoding='utf-8', errors='replace')

# cost per built part
for m in re.finditer(r'entity\s*\{\s*"id" "(\d+)"(.*?)\n\}', text, re.S):
    body = m.group(2)
    part = re.search(r'"rh_part" "(\w+)', body)
    if part:
        print(f'part {m.group(1)} {part.group(1)}: {body.count(chr(9) + "solid")} brushes, {body.count("side" + chr(10)) or body.count("side")} sides')

r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-game', str(H.HAMMER_GAME), str(out)], capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
(SB / (out.stem + '.vbsp.txt')).write_text(log, encoding='utf-8')
print('vbsp++ exit', r.returncode)
bad = 0
for pat in ['LEAK', 'leaked', r'Brush \d+: ', 'invalid', 'Bad ', 'mixed face', 'duplicate plane', 'MAX_MAP', 'outside world', 'Coplanar', 'tiny', 'Error',
            'rh_', '[Ww]arning', 'unknown', 'not a static prop', 'Unable to load', "can't load", 'missing']:
    for line in log.splitlines():
        if re.search(pat, line):
            print('  !', line.strip())
            bad += 1
bsp = out.with_suffix('.bsp')
if bsp.exists():
    data = bsp.read_bytes()
    print('bsp', len(data), 'bytes; rh_part in entity lump:', b'rh_part' in data, '; rh_leaf:', b'rh_leaf' in data, '; func_detail entities:', data.count(b'"func_detail"'))
    if b'rh_' in data:
        bad += 1
else:
    print('no bsp')
    bad += 1
print('PROBLEMS', bad)
