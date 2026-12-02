"""Zone kinds, through input, on a map from «Новая карта»: three zones drawn with «Блок» become «наносит урон»,
«выталкивает» (sideways along the green axis) and «переносит» (an arrival point beside it; back to «сообщает»
takes the point away, «переносит» again makes a new one). One undo takes a kind back. Save: the file only gains;
the VMF holds exactly trigger_hurt / trigger_push / trigger_teleport with their keys and no keys of other kinds,
one info_teleport_destination the teleport aims at; names unique, targets resolve; reopen reads the same; a draft
build has the three zones and the arrival point in the BSP entity lump. Usage: mech_zones.py [scale]."""
import os, sys, traceback

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_zones', scale)
ed = R.ed
XS = (0, 264, 528)


def draw_zone(x):
    if not ed.rect('tool:Блок'):
        ed.click('group:build', frames=6)
    if not ed.rect('tool:Блок') and ed.rect('group:more:build'):
        ed.click('group:more:build', frames=6)
    ed.click('tool:Блок', frames=6)
    ed.click('block:zone', frames=4)
    R.cam([x, -520, g + 300], [35, 90])
    a, b = R.px((x - 64, -200, g)), R.px((x + 64, -120, g))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    zs = R.picked()
    z = R.owner(zs[0]) if zs else {}
    ed.click('block:zone', frames=4)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    return z.get('id')


def pick(x):
    ed.key('Escape')
    R.cam([x, -520, g + 300], [35, 90])
    R.click3((x, -160, g + 30))


try:
    R.new_map('Зоны')
    g = round(max(R.ground_z(x, y) for x in XS for y in (-200, -120)))
    zones = [draw_zone(x) for x in XS]
    check(all(zones) and all(R.head(z).get('classname') == 'trigger_multiple' for z in zones), f'three zones drawn: {zones}')
    hurt, push, carry = zones

    pick(XS[0])
    check(ed.rect('mech:zone:kind:hurt') is not None, 'the zone card offers «Что делает»')
    R.cclick('mech:zone:kind:hurt', frames=10)
    k = R.head(hurt)
    check(k.get('classname') == 'trigger_hurt' and k.get('damage') == '20' and 'wait' not in k, f'«наносит урон»: {k}')
    check(ed.rect('mech:num:damage') is not None, 'damage per second is shown')
    R.ctrl('z')
    check(R.head(hurt).get('classname') == 'trigger_multiple' and R.head(hurt).get('wait') == '1', 'one undo: tells again')
    R.ctrl('y')
    check(R.head(hurt).get('classname') == 'trigger_hurt', 'redo')
    print(ed.shot('1_hurt'))

    pick(XS[1])
    R.cclick('mech:zone:kind:push', frames=10)
    R.cclick('mech:zone:dir:y', frames=8)
    k = R.head(push)
    check(k.get('classname') == 'trigger_push' and k.get('pushdir') == '0 90 0' and k.get('speed') == '400', f'«выталкивает» along green: {k}')
    print(ed.shot('2_push'))

    pick(XS[2])
    R.cclick('mech:zone:kind:carry', frames=10)
    k = R.head(carry)
    dests = ed.call(cmd='list', **{'class': 'info_teleport_destination'}, limit=10)['entities']
    check(k.get('classname') == 'trigger_teleport' and k.get('target') and len(dests) == 1, f'«переносит» with one arrival point: {k} {dests}')
    R.cclick('mech:zone:kind:tell', frames=10)
    dests = ed.call(cmd='list', **{'class': 'info_teleport_destination'}, limit=10)['entities']
    k = R.head(carry)
    check(k.get('classname') == 'trigger_multiple' and not k.get('target') and not dests, f'back to «сообщает»: the point goes: {k} {dests}')
    R.cclick('mech:zone:kind:carry', frames=10)
    check(ed.rect('mech:zone:dest') is not None, 'the card shows the arrival point')
    print(ed.shot('3_carry'))
    R.cclick('mech:zone:dest', frames=10)
    print(ed.shot('3_dest_picked'))

    # an arrival point under the ground is a problem with «Показать»
    dest = ed.call(cmd='list', **{'class': 'info_teleport_destination'}, limit=10)['entities'][0]['id']
    good = R.head(dest).get('origin')
    x, y, _ = good.split()
    ed.call(cmd='io', op='set', ent=dest, kv={'origin': f'{x} {y} {g - 64}'})
    ed.settle(30)

    def arrival_problem():
        r = ed.call(cmd='problems')
        items = r.get('items', r.get('problems', [])) if isinstance(r, dict) else r
        return [p for p in items if p.get('id') == dest]
    probs = arrival_problem()
    check(probs and 'точка прибытия' in str(probs[0]), f'an arrival point under the ground is in the problem list: {probs}')
    ed.call(cmd='io', op='set', ent=dest, kv={'origin': good})
    ed.settle(30)
    check(not arrival_problem(), 'back on the ground: no problem')

    R.save()
    R.kept_as_written()
    ents = vmf_ents(open(R.path, encoding='utf-8').read())
    h = by_class(ents, 'trigger_hurt')
    p = by_class(ents, 'trigger_push')
    t = by_class(ents, 'trigger_teleport')
    d = by_class(ents, 'info_teleport_destination')
    other = ('wait', 'speed', 'pushdir', 'target', 'damage')
    check(len(h) == 1 and h[0]['kv'].get('damage') == '20' and h[0]['kv'].get('damagecap') == '20' and h[0]['kv'].get('damagetype') == '0'
          and h[0]['kv'].get('spawnflags') == '1' and h[0]['solids'] == 1 and not any(x in h[0]['kv'] for x in other if x != 'damage'), f'VMF hurt: {h and h[0]["kv"]}')
    check(len(p) == 1 and p[0]['kv'].get('speed') == '400' and p[0]['kv'].get('pushdir') == '0 90 0' and p[0]['kv'].get('spawnflags') == '1'
          and not any(x in p[0]['kv'] for x in ('wait', 'damage', 'target')), f'VMF push: {p and p[0]["kv"]}')
    check(len(t) == 1 and len(d) == 1 and t[0]['kv'].get('target') == d[0]['kv'].get('targetname') and t[0]['kv'].get('spawnflags') == '1'
          and not any(x in t[0]['kv'] for x in ('wait', 'damage', 'speed')), f'VMF teleport and its point: {t and t[0]["kv"]} {d and d[0]["kv"]}')
    check(not by_class(ents, 'trigger_multiple'), 'no zone left telling')
    names, dangling = names_ok(ents)
    tn = {e['kv'].get('targetname') for e in ents if e['kv'].get('targetname')}
    check(not dangling and all(len(v) == 1 for v in names.values()) and t and t[0]['kv'].get('target') in tn, f'names unique, the target resolves: {dangling}')

    R.reopen()
    ed.settle(20)
    pick(XS[2])
    check(R.picked() and R.owner(R.picked()[0]).get('id') == carry, f'reopened: a click picks the carrying zone: {R.picked()}')
    check(ed.rect('mech:zone:kind:carry') is not None and ed.rect('mech:zone:dest') is not None, 'reopened: its card opens with the arrival point')
    print(ed.shot('4_reopened_zone'))
    ks = [R.head(z) for z in zones]
    check([k.get('classname') for k in ks] == ['trigger_hurt', 'trigger_push', 'trigger_teleport'], f'reopened: the three kinds: {[k.get("classname") for k in ks]}')
    check(ks[2].get('target') == t[0]['kv'].get('target') and ks[1].get('pushdir') == '0 90 0', f'reopened: target and direction kept: {ks[2]}')
    print(ed.shot('4_reopened'))

    # a map with many zones keeps them out of the view until «Игровое»
    for i in range(40):
        ed.call(cmd='mech', op='zone', lo=[-2000 + i * 96, 3000, g], hi=[-1936 + i * 96, 3064, g + 64], once=False)
    R.save()
    R.reopen()
    ed.settle(20)
    ed.key('Escape')
    pick(XS[2])
    check(not R.picked(), f'many zones, mode «Всё»: the zone is not picked: {R.picked()}')
    check(ed.rect('mech:zones:quiet') is not None, 'the view says where the zones are')
    print(ed.shot('5_many_quiet'))
    ed.click('top:workmode', frames=6)
    ed.click('workmode:game', frames=10)
    pick(XS[2])
    check(R.picked() and R.owner(R.picked()[0]).get('id') == carry and ed.rect('mech:zone:dest') is not None, f'«Игровое»: picked, card open: {R.picked()}')
    print(ed.shot('5_many_game'))

    bents = R.draft()
    if bents:
        for cls in ('trigger_hurt', 'trigger_push', 'trigger_teleport'):
            e = by_class(bents, cls)
            check(len(e) == 1 and e[0]['kv'].get('model', '').startswith('*'), f'BSP: {cls} with its brush model')
        bt, bd = by_class(bents, 'trigger_teleport'), by_class(bents, 'info_teleport_destination')
        check(bt and bd and bt[0]['kv'].get('target') == bd[0]['kv'].get('targetname'), 'BSP: the teleport aims at its point')
        bp = by_class(bents, 'trigger_push')
        check(bp and bp[0]['kv'].get('pushdir') == '0 90 0' and bp[0]['kv'].get('speed') == '400', 'BSP: push keys')
except Exception:
    traceback.print_exc()
    check(False, 'the check itself failed')
finally:
    R.done()
