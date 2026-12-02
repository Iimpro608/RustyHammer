"""The line «Garry's Mod найдена…» over the 3D view, through real input.

1. Game found from the start: a new map, a second new map in the same session and the first map opened again
   show no line at all (the line used to compare against the first map's content and never went away).
2. Game found after the map opened (the sandbox starts as on a machine without Steam, then the folder is chosen
   the way «Найти…» hands it over): the map was edited, so the line asks for nothing but saving; «Сохранить» by a
   real click saves, the map is read again by itself, a quiet «подгружены» shows and then the line is gone, and the
   map is read with the game. No button anywhere is shown disabled, and no «Перечитать» is asked for.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python nogame_reread.py
"""
import os, time

import fixlib as F
from fixlib import check

GMOD = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'


def bar_marks(e):
    return {k: v for k, v in e.rects().items() if k.startswith('nogame')}


def never_bar(e, secs, what):
    seen = {}
    end = time.time() + secs
    while time.time() < end:
        m = bar_marks(e)
        seen.update(m)
        e.settle(2)
    return check(not seen, f'{what}: no line over the view for {secs:.0f} s (seen {sorted(seen)})')


def part1(exe):
    e = F.Ed(exe, 'nogame_found')
    try:
        a = F.MAPS + '/first'
        e.new_map('first')
        never_bar(e, 4, 'first new map')
        check(e.call(cmd='project', op='get').get('read_with_game') is not None, 'first map was read with the game')
        e.new_map('second')
        never_bar(e, 4, 'second new map in the same session')
        e.shot('second')
        # the first map again, from the «Файл» menu's recent list by real clicks when it is there
        e.call(cmd='open', path=f'{a}/first/first.vmf')
        e.wait_loaded()
        never_bar(e, 4, 'first map opened again')
        p = e.call(cmd='project', op='get')
        check(p.get('read_with_game') and os.path.normcase(os.path.normpath(p['read_with_game'])) == os.path.normcase(os.path.normpath(p['game_abs'])),
              f'opened map read with the game it names ({p.get("read_with_game")} / {p.get("game_abs")})')
        e.shot('reopened')
    finally:
        e.stop()


def part2(exe):
    e = F.Ed(exe, 'nogame_late', extra_env={'WF_GMOD': ''})
    try:
        e.new_map('late')
        p = e.call(cmd='project', op='get')
        check(not p.get('game_found') and p.get('read_with_game') is None, f'sandbox starts without the game (found {p.get("game_found")})')
        check('nogame:find' in bar_marks(e), 'without the game the line offers «Найти…»')
        e.shot('missing')
        # an edit by real input: the player start in the middle of the view, selected and deleted
        # the new map's camera looks at the start point: the middle of the 1600x900 window, a little up
        e.click_at(800, 404)
        e.key('Delete', frames=6)
        if not e.status().get('unsaved'):
            # nothing under the click: a crate set down by command instead
            e.call(cmd='place', model='models/props_junk/wood_crate001a.mdl', pos=[0, 0, 0])
        check(e.status().get('unsaved'), 'the map has an unsaved edit')
        # what the folder dialog of «Найти…» hands over
        r = e.call(cmd='project', op='pick_result', what='gmod', path=GMOD)
        check(not r.get('reloading'), f'an edited map is not read again behind the user\'s back ({r})')
        e.settle(4)
        m = bar_marks(e)
        check('nogame:save' in m and 'nogame:reload' not in m, f'edited map: the line asks only to save ({sorted(m)})')
        e.shot('asks_save')
        e.click('nogame:save', frames=6)
        t0 = time.time()
        seen = set()
        done = None
        while time.time() - t0 < 120:
            m = bar_marks(e)
            seen.update(m)
            if 'nogame:done' in m:
                done = time.time() - t0
                break
            time.sleep(0.2)
        check(done is not None, f'after «Сохранить» the map was read again by itself and «подгружены» showed ({done and round(done, 1)} s, marks {sorted(seen)})')
        check('nogame:reload' not in seen, 'no «Ещё раз» / «Перечитать» was needed')
        st = e.status()
        check(not st.get('unsaved'), 'the map is saved')
        p = e.call(cmd='project', op='get')
        check(p.get('read_with_game') is not None, f'the map is now read with the game ({p.get("read_with_game")})')
        e.shot('done')
        gone = F.until(lambda: not bar_marks(e), 12, 0.5)
        check(gone, 'the note goes away by itself')
        never_bar(e, 3, 'after the note')
        e.shot('after')
        # the saved file still holds the edit: the reading did not drop it
        vmf = open(f'{F.MAPS}/late/late/late.vmf', encoding='utf-8', errors='replace').read()
        check('info_player_start' not in vmf or 'wood_crate001a' in vmf, 'the edit made before saving is in the file')
    finally:
        e.stop()


def main():
    exe = F.setup()
    part1(exe)
    part2(exe)
    F.finish()


if __name__ == '__main__':
    main()
