"""The start screen keeps every piece of text apart and inside the window: with and without the no-game line,
with no recent maps and with six (long names), at the given UI scale. A shot of each for a look.
Usage: newmap_startlayout.py [scale]. Exits nonzero on any failure."""
import json, os, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmsl{int(scale * 10)}'
NAMES = ['Замок на холме у старой дороги', 'Деревня рыбаков', 'Лес', 'Пещеры под северным перевалом и рудник', 'Порт', 'Проба']


def size(png):
    with open(png, 'rb') as f:
        h = f.read(24)
    w, hh = struct.unpack('>II', h[16:24])
    # marks are in window pixels, as the shot
    return w, hh


def overlap(a, b):
    return min(a[2], b[2]) - max(a[0], b[0]) > 1 and min(a[3], b[3]) - max(a[1], b[1]) > 1


def until(f, timeout):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(0.3)
    return None


install_copy()
for game in (False, True):
    for recent in (0, 6):
        what = f'{"no game" if not game else "game"}, {recent} recent'
        shutil.rmtree(W + '/lad', ignore_errors=True)
        for f in ('gmod.txt', 'settings.json'):
            if os.path.exists(f'{W}/{f}'):
                os.remove(f'{W}/{f}')
        os.makedirs(W + '/lad/RustyHammer', exist_ok=True)
        os.makedirs(W + '/recent_maps', exist_ok=True)
        entries = []
        for k, n in enumerate(NAMES[:recent]):
            p = f'{W}/recent_maps/{n}.vmf'
            open(p, 'w', encoding='utf-8').write('world\n{\n"id" "1"\n"classname" "worldspawn"\n}\n')
            entries.append({'path': p, 'opened': 1796030000 - k * 3600, 'points': 10 * k, 'brushes': 70, 'bytes': 300000, 'mode': 'plain'})
        json.dump(entries, open(W + '/lad/RustyHammer/recent.json', 'w', encoding='utf-8'), ensure_ascii=False)
        e = Ed(f'{tag}{"g" if game else "n"}{recent}', scale=scale, extra_env=None if game else {'WF_GMOD': ''})
        try:
            until(lambda: e.rect('start:about'), 60)
            e.settle(10)
            shot = e.shot('start')
            print(shot)
            rs = e.rects()
            check(('nogame:start' in rs) != game, f'{what}: the no-game line is there only without the game')
            check(('start:recent:head' in rs) == (recent > 0) and ('start:first:head' in rs) == (recent == 0), f'{what}: recent list or first steps')
            w, h = size(shot)
            top = {k: r for k, r in rs.items() if (k.startswith('start:') or k == 'nogame:start') and not k.startswith('start:first:lessons')}
            for k, r in top.items():
                check(r[0] >= -1 and r[1] >= -1 and r[2] <= w + 1 and r[3] <= h + 1, f'{what}: «{k}» inside the window {w}x{h}: {r}')
            keys = sorted(top)
            bad = [(a, b) for i, a in enumerate(keys) for b in keys[i + 1:] if overlap(top[a], top[b])]
            cards = {k: r for k, r in rs.items() if k.startswith('recent:') and k.count(':') == 1}
            bad += [(a, b) for a in keys for b in cards if overlap(top[a], cards[b])]
            check(not bad, f'{what}: no two pieces overlap: {[(a, b, top[a], top.get(b, cards.get(b))) for a, b in bad]}')
        finally:
            e.stop()
finish()
