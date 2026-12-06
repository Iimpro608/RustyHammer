"""«Обучение» → «Собрать карту и открыть в игре» by real input: Ctrl+S, «Собрать», «Черновик», «Собрать», and the
last step only tells about «Положить в игру» and «Открыть в игре» (its «Понятно»). The game is never started:
neither box is ticked. Asserts the result: the map file is saved and the draft build left a BSP; it is the last lesson, its end
card has no «Дальше».

usage: ux_lesson_game.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, os, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('game')
e = L.e
L.start()
L.aim([0, -900, L.ground(0, 0) + 600], [35, 90])

e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
L.done(0, 'saved', wait=80)
L.click('tool:Собрать', frames=10)
L.done(1, 'the build window is open')
L.click('build:mode:draft', frames=4)
L.click('build:go', frames=10)
job = {}
for _ in range(900):
    job = e.call(cmd='compile', op='status').get('job') or {}
    if job and not job.get('running', True):
        break
    time.sleep(1)
print('build:', {x: job.get(x) for x in ('mode', 'exit', 'why')})
e.check(job.get('exit') == 0, f'the lesson map builds ({job.get("exit")})')
L.done(2, 'built', wait=20)
e.shot('game_built')
e.check(L.wait_mark('lesson:ack', tries=20) is not None, 'the last step tells and has «Понятно»')
e.shot('game_tell')
L.click('lesson:ack', frames=10)
L.done(3, '«Понятно»')
out = os.path.join(os.path.dirname(os.environ.get('WF_SHOTS', '.').rstrip('/\\')), 'out')
e.check(bool(glob.glob(out + '/**/*.bsp', recursive=True)), f'a BSP in {out}')
L.end_card()
e.check(L.rects().get('lesson:next') is None, 'the last lesson has no «Дальше»')
sys.exit(L.finish())
