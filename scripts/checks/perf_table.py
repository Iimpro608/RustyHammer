"""perf_table.py A.json [B.json]: the measurements of perf.py side by side (before / after)."""
import json, sys

runs = [json.load(open(p, encoding='utf-8')) for p in sys.argv[1:]]


def g(d, *path):
    for k in path:
        if not isinstance(d, dict):
            return None
        d = d.get(k)
    return d


def fmt(v):
    if v is None:
        return '-'
    if isinstance(v, float):
        return f'{v:.1f}' if abs(v) < 1000 else f'{v:.0f}'
    return str(v)


rows = [
    ('start screen, cold (s)', ('start_cold', 'start_screen_s')),
    ('start screen, warm (s)', ('start_warm', 'start_screen_s')),
    ('open map cold → usable (s)', ('open_cold', 'usable_s')),
    ('open map cold → settled (s)', ('open_cold', 'settled_s')),
    ('open map warm → usable (s)', ('open_warm', 'usable_s')),
    ('open map warm → settled (s)', ('open_warm', 'settled_s')),
    ('idle fps', ('idle', 'fps')),
    ('idle CPU % of one core', ('idle', 'cpu_core_pct')),
    ('idle RAM MB', ('idle', 'ram_mb')),
    ('idle GPU MB allocated', ('idle', 'gpu_mem', 'allocated_mb')),
]
for mode in ('fly', 'fly_fast', 'fly_baked'):
    for place in ('forest', 'hamlet', 'above'):
        rows.append((f'{mode} {place}: fps / 1% / 0.1% / max ms', ('@fly', mode, place)))
rows += [
    ('«Небо карты» on: worst frame ms (4 s)', ('sky', 'after_on_4s', 'ms_max')),
    ('minimap render ms', ('minimap', 'info', 'render_ms')),
    ('select all: command ms', ('select_all', 'cmd_ms')),
    ('select all: fps after', ('select_all', 'frames_after', 'fps')),
    ('99 brushes move: command ms', ('brushes99', 'move_ms')),
    ('99 brushes move: worst frame ms', ('brushes99', 'max_frame_move')),
    ('99 brushes undo: worst frame ms', ('brushes99', 'max_frame_undo')),
    ('99 brushes redo: worst frame ms', ('brushes99', 'max_frame_redo')),
    ('terrain stroke: fps', ('stroke', 'frames', 'fps')),
    ('terrain stroke: worst frame ms', ('stroke', 'frames', 'ms_max')),
    ('terrain stroke undo ms', ('stroke', 'undo_ms')),
    ('save ms', ('save', 'ms')),
]
w = max(len(r[0]) for r in rows)
for name, path in rows:
    cells = []
    for r in runs:
        if path[0] == '@fly':
            f = g(r, path[1], path[2], 'fly')
            cells.append('-' if not f else f"{fmt(f.get('fps'))} / {fmt(f.get('low1_fps'))} / {fmt(f.get('low01_fps'))} / {fmt(f.get('ms_max'))}")
        else:
            cells.append(fmt(g(r, *path)))
    print(f'{name:{w}s}  ' + '  |  '.join(f'{c:>24s}' for c in cells))
for r in runs:
    for mode in ('fly_fast', 'fly_baked'):
        if g(r, mode, 'light'):
            print(mode, 'light:', g(r, mode, 'light'))
