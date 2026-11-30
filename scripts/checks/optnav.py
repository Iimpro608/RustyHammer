"""Getting to «Что тяжёлое» the way a person does: «Ещё», the wheel along the list, then the item. A click on an
item scrolled out of view would land on whatever lies under it, so the item is brought inside the list's visible
band first, wherever in the list it sits."""
import time


def _wheel_until_still(e, mark, step):
    last = None
    for _ in range(12):
        p = e.rect(mark)
        if p == last:
            return p
        last = p
        e.inp({'move': e.more_point}, {'wheel': step}, frames=6)
        time.sleep(0.2)
    return e.rect(mark)


def open_heavy(e):
    if e.rect('opt:win'):
        return True
    if not e.rect('more:view.heavy'):
        e.click('tool:Ещё', frames=6)
        e.wait_rect('more:view.heavy')
    # the list stays where it is on screen: the first tile's top on the first opening is the band's top, the last
    # tile's bottom with the list scrolled to the end is its bottom
    if not hasattr(e, 'more_point'):
        a = e.rect('more:tool.light')
        e.more_point = [(a[0] + a[2]) / 2, (a[1] + a[3]) / 2]
        e.more_top = a[1]
    end = _wheel_until_still(e, 'more:view.palette', -10)
    bottom = end[3]
    for _ in range(40):
        h = e.rect('more:view.heavy')
        if h[1] >= e.more_top - 1 and h[3] <= bottom + 1:
            break
        e.inp({'move': e.more_point}, {'wheel': 2 if h[1] < e.more_top else -2}, frames=6)
        time.sleep(0.15)
    e.click('more:view.heavy', frames=8)
    for _ in range(40):
        if e.rect('opt:win'):
            return True
        time.sleep(0.25)
    return False
