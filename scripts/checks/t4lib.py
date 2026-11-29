"""Shared by the water checks."""
import re, time


def water_boxes(text):
    out = {}
    for m in re.finditer(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"\n.*?\n\t\}(?=\n)', text, re.S):
        s = m.group(0)
        if 'WATER' not in s.upper() or 'dispinfo' in s:
            continue
        pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', s)))]
        mats = re.findall(r'"material" "([^"]*)"', s)
        out[int(m.group(1))] = ([min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)], mats)
    return out


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return s
        time.sleep(0.3)
