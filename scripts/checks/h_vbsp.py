"""Compiles a map saved by the build-tool checks with vbsp++ into the sandbox and reports problems:
leaks, invalid or bad brushes, any line naming an rh_ key, warnings and model loading. The editor-only
keys (rh_part, rh_leaf) are looked for separately in the compile input, built the way the real build
front end builds it (buildmodes.compile_text when present), and in the BSP's entity lump.
Also counts brushes and sides per built part (the engine-limits cost). Exits 1 on any problem.
With HV_TJUNC set it also prints «tjunc edges N»: how many edges vbsp added to mend t-junctions.
usage: h_vbsp.py <saved vmf>"""
import os, re, shutil, struct, subprocess, sys
from pathlib import Path

sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen')
import hcommon as H
import buildmodes as B


def compile_text(text):
    if hasattr(B, 'compile_text'):
        return B.compile_text(text)
    # what buildmodes.build does to the source before vbsp
    return re.sub(r'^\s*"wf_edit" "[^"]*"\n', '', text, flags=re.M)


def entity_lump(bsp):
    b = bsp.read_bytes()
    ofs, ln = struct.unpack('<ii', b[8:16])
    return b[ofs:ofs + ln].decode('latin1')


src = Path(sys.argv[1])
SB = Path(r'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse/vbsp')
SB.mkdir(parents=True, exist_ok=True)
out = SB / src.name
shutil.copy2(src, out)
for old in SB.glob(out.stem + '.*'):
    if old.suffix != '.vmf':
        old.unlink()
text = out.read_text(encoding='utf-8', errors='replace')
bad = 0
ctext = compile_text(text)
out.write_text(ctext, encoding='utf-8')
keys = sorted(set(re.findall(r'"(rh_\w+)"', ctext)))
print('compile input:', 'buildmodes.compile_text' if hasattr(B, 'compile_text') else 'wf_edit stripped as in buildmodes.build', '; editor keys left:', keys or 'none')
if keys:
    bad += 1

# cost per built part
for m in re.finditer(r'entity\s*\{\s*"id" "(\d+)"(.*?)\n\}', text, re.S):
    body = m.group(2)
    part = re.search(r'"rh_part" "(\w+)', body)
    if part:
        print(f'part {m.group(1)} {part.group(1)}: {body.count(chr(9) + "solid")} brushes, {body.count("side" + chr(10)) or body.count("side")} sides')

# below normal, 6 threads: the owner's PC must stay usable
r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-threads', '6', '-game', str(H.HAMMER_GAME), str(out)], creationflags=0x4000, capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
(SB / (out.stem + '.vbsp.txt')).write_text(log, encoding='utf-8')
print('vbsp++ exit', r.returncode)
if r.returncode:
    bad += 1
for pat in ['LEAK', 'leaked', r'Brush \d+: ', 'invalid', 'Bad ', 'mixed face', 'duplicate plane', 'MAX_MAP', 'outside world', 'Coplanar', 'tiny', 'Error',
            'rh_', '[Ww]arning', 'unknown', 'not a static prop', 'Unable to load', "can't load", 'missing']:
    for line in log.splitlines():
        if re.search(pat, line):
            print('  !', line.strip())
            bad += 1
if r.returncode == 0 and os.environ.get('HV_TJUNC'):
    # vbsp prints how many edges it added to mend t-junctions only when verbose; that log is too chatty for
    # the scan above, so it is a second compile
    rv = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-v', '-threads', '6', '-game', str(H.HAMMER_GAME), str(out)], creationflags=0x4000, capture_output=True, text=True, errors='replace')
    (SB / (out.stem + '.vbsp_v.txt')).write_text(rv.stdout + rv.stderr, encoding='utf-8')
    print('tjunc edges', sum(int(n) for n in re.findall(r'(\d+) edges added by tjunctions', rv.stdout)))
bsp = out.with_suffix('.bsp')
if bsp.exists():
    ents = entity_lump(bsp)
    found = sorted(set(re.findall(r'"(rh_\w+)"', ents)))
    print('bsp', bsp.stat().st_size, 'bytes; entity lump', len(ents), 'chars; editor keys in it:', found or 'none', '; func_detail entities:', ents.count('"func_detail"'))
    if found:
        bad += 1
else:
    print('no bsp')
    bad += 1
print('PROBLEMS', bad)
sys.exit(1 if bad else 0)
