"""Commands right after opening and after saving do not wait for the start screen's picture of the map,
and the picture is still taken. Big foreign map and a new map, through the control port."""
import glob, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from nmlib import Ed, W, install_copy, check, finish

BIG = 'C:/Users/user/Desktop/gmod-server/maps_src/bremergard/release_duskfall/rp_duskfall.vmf'
scale = float(os.environ.get('NM_SCALE', '1.0'))


def pictures():
    return {f: os.path.getmtime(f) for f in glob.glob(W + '/lad/**/map_thumbs/*.png', recursive=True)}


def next_command(e):
    t = time.time()
    e.call(cmd='input', steps=[{'wait': 2}])
    return time.time() - t


def picture_after(before, since, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        new = [f for f, m in pictures().items() if m >= since and before.get(f) != m]
        if new:
            return new[0]
        e.settle(3)
    return None


install_copy()
e = Ed('nmpace', scale=scale)
try:
    e.settle(10)
    d = W + '/pace'
    os.makedirs(d, exist_ok=True)
    big = d + '/' + os.path.basename(BIG)
    shutil.copyfile(BIG, big)

    before, since = pictures(), time.time()
    e.call(cmd='new_map', name='темп', size='small', ground='grass', time='day', dir=d, force=True)
    e.wait_loaded()
    dt = next_command(e)
    check(dt < 1.0, f'new map: the next command answered in {dt:.2f} s')
    p = picture_after(before, since)
    check(p is not None, f'new map: its picture is taken ({p})')

    t0 = time.time()
    e.call(cmd='app', op='open', path=big, force=True)
    print(f'opened in {time.time() - t0:.1f} s', flush=True)
    dt = next_command(e)
    check(dt < 1.0, f'after opening rp_duskfall the next command answered in {dt:.2f} s')

    e.call(cmd='camera', pos=[0, 0, 600], ang=[20, 45])
    before, since = pictures(), time.time()
    e.call(cmd='save_as', path=big)
    dt = next_command(e)
    check(dt < 1.0, f'after saving the next command answered in {dt:.2f} s')
    p = picture_after(before, since)
    check(p is not None, f'after saving its picture is taken ({p})')
finally:
    e.stop()
finish()
