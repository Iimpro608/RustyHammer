"""Getting to «Что тяжёлое» the way a person does: «Ещё», the wheel down the list, then the item. It sits in the
last section, two rows above the end, so with the list scrolled to the bottom it is always in view; a click on
an item scrolled out of view would land on whatever lies under it."""
import time


def open_heavy(e):
    if e.rect('opt:win'):
        return True
    if not e.rect('more:view.heavy'):
        e.click('tool:Ещё', frames=6)
        e.wait_rect('more:view.heavy')
    # the first tile of a list opened for the first time is in view; the list stays where it is on screen, so the
    # same point is inside it on every later opening, whatever it was scrolled to
    if not hasattr(e, 'more_point'):
        a = e.rect('more:tool.light')
        e.more_point = [(a[0] + a[2]) / 2, (a[1] + a[3]) / 2]
    last = None
    for _ in range(10):
        p = e.rect('more:view.palette')
        if p == last:
            break
        last = p
        e.inp({'move': e.more_point}, {'wheel': -10}, frames=6)
        time.sleep(0.2)
    e.click('more:view.heavy', frames=8)
    for _ in range(40):
        if e.rect('opt:win'):
            return True
        time.sleep(0.25)
    return False
