"""Shared steps of the mechanism checks (mech_lever, mech_acts, mech_swap, mech_restore): a small new map in an
own sandbox, clicks in the view and the card, the saved VMF read back as entities with their outputs, and a
draft build whose BSP entity lump is read the same way."""
import difflib, glob, json, os, re, shutil, time

import nmlib
import newmap_bsp as B
from nmlib import Ed, check

SB = nmlib.SB
SKIP = ('versioninfo', 'viewsettings', 'cameras', 'cordons', 'cordon')


class Run:
    def __init__(self, name, scale=1.0):
        self.W = nmlib.W = SB + '/' + name
        nmlib.SHOTS = self.W + '/shots'
        nmlib.MAPS = self.W + '/maps'
        nmlib.EXE = self.W + f'/bin/wf{name}.exe'
        built = os.environ.get('WF_EXE', SB + '/mechtarget/release/rusty-hammer.exe')
        for d in ('maps', 'lad', 'autosave', 'out', 'edit'):
            shutil.rmtree(f'{self.W}/{d}', ignore_errors=True)
        for f in ('settings.json', 'prefs.json'):
            if os.path.exists(f'{self.W}/{f}'):
                os.remove(f'{self.W}/{f}')
        nmlib.install_copy(built)
        json.dump({'tour_done': True}, open(self.W + '/settings.json', 'w', encoding='utf-8'))
        self.ed = Ed(f'{name}{int(scale * 100)}', scale=scale)
        self.path = None

    # ---------------------------------------------------------------- input
    def wait(self, cond, limit=20, step=0.3):
        t0 = time.time()
        while time.time() - t0 < limit:
            v = cond()
            if v:
                return v
            time.sleep(step)
        return None

    def px(self, p):
        return self.ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]

    def click3(self, p, frames=8, shift=False):
        steps = [{'move': self.px(p)}, {'wait': 4}]
        if shift:
            steps += [{'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}]
        else:
            steps += [{'click': 'left'}]
        self.ed.inp(*steps, frames=frames)

    def cam(self, pos, ang):
        self.ed.call(cmd='camera', pos=pos, ang=ang)
        self.ed.settle(8)

    def ctrl(self, k):
        self.ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)

    def ground_z(self, x, y):
        r = self.ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
        return r['point'][2] if r.get('hit') else 0

    def new_box(self, lo, hi):
        self.ed.call(cmd='brush', op='box', lo=lo, hi=hi)
        ids = self.ed.call(cmd='brush', op='info')['ids']
        self.ed.key('Escape', frames=4)
        return ids[0]

    def head(self, i):
        return {k: v for k, v in self.ed.call(cmd='io', op='get', ent=i)['kv']}

    def picked(self):
        return self.ed.call(cmd='brush', op='info')['ids']

    def owner(self, brush):
        return self.ed.call(cmd='mech', op='owner', brush=brush)

    def links(self, ent):
        return self.ed.call(cmd='mech', op='links', ent=ent)

    def cclick(self, name, frames=8):
        """A card widget, scrolled into the card's view first."""
        ed = self.ed
        ed.wait_rect(name)
        for _ in range(24):
            rs = ed.rects()
            r, w = rs.get(name), rs.get('card:view')
            if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
                break
            up = r is not None and r[1] < w[1] + 2
            ed.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': 2 if up else -2}, frames=6)
        ed.click(name, frames)

    def place(self, cls, pos):
        before = {e['id'] for e in self.ed.call(cmd='list', **{'class': cls}, limit=500)['entities']}
        self.ed.call(cmd='place', **{'class': cls}, pos=pos, ground=False)
        self.ed.key('Escape')
        after = [e['id'] for e in self.ed.call(cmd='list', **{'class': cls}, limit=500)['entities'] if e['id'] not in before]
        return after[0] if after else None

    # ---------------------------------------------------------------- map
    def new_map(self, name='Механизм'):
        ed = self.ed
        ed.settle(10)
        ed.click('start:new', frames=6)
        ed.click('newmap:name')
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': name}, frames=4)
        ed.click('newmap:size:small')
        ed.click('newmap:create', frames=6)
        ed.wait_loaded()
        time.sleep(2)
        self.path = ed.app().get('map')
        check(bool(self.path), f'map open: {self.path}')
        ed.key('Escape')
        if ed.rect('daylight:hint_ok'):
            ed.click('daylight:hint_ok')
        for s in ed.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
            ed.call(cmd='move', ids=[s['id']], to=[-600, -600, self.ground_z(-600, -600) + 8])
        ed.key('Escape')
        self.save()
        self.before = open(self.path, encoding='utf-8').read()

    def save(self):
        self.ed.key('Escape')
        self.ctrl('s')
        check(self.wait(lambda: not self.ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')

    def kept_as_written(self):
        after = open(self.path, encoding='utf-8').read()
        bb = [b for n, b in blocks(self.before) if n not in SKIP]
        ab = [b for n, b in blocks(after) if n not in SKIP]
        lost = []
        for b in bb:
            name = b.split('{', 1)[0].strip()
            cands = [x for x in ab if x.split('{', 1)[0].strip() == name]
            if not any(all(op[0] in ('equal', 'insert') for op in difflib.SequenceMatcher(None, b.splitlines(), x.splitlines(), autojunk=False).get_opcodes()) for x in cands):
                lost.append(b[:100])
        check(not lost, f'everything of the map before is still there as written: {lost}')

    def reopen(self):
        self.ed.call(cmd='open', path=self.path, force=True)
        self.ed.wait_loaded()
        time.sleep(1)

    def draft(self, around=None):
        """A draft build, or with `around` ('selection' / 'camera') a build of the piece around it; the BSP's
        entities, or [] when none came out. The job is kept in self.job."""
        ed = self.ed
        ed.click('tool:Собрать', frames=10)
        self.wait(lambda: ed.rect('build:go'), 20)
        ed.click('build:mode:area' if around else 'build:mode:draft')
        if around:
            self.wait(lambda: ed.rect(f'build:around:{around}'), 10)
            ed.click(f'build:around:{around}')
        ed.click('build:go', frames=8)
        job, t0 = None, time.time()
        while time.time() - t0 < 400:
            job = ed.call(cmd='compile', op='status')['job']
            if job and not job['running']:
                break
            time.sleep(1)
        check(job and job['exit'] == 0 and not job['error'], f'draft build finished: {job and (job.get("exit"), job.get("error"))}')
        self.job = job
        bsps = sorted(glob.glob(self.W + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
        check(bool(bsps), 'a BSP came out')
        if not bsps:
            return []
        logs = sorted(glob.glob(self.W + '/out/**/*.log', recursive=True), key=os.path.getmtime)
        self.build_log = ''.join(open(x, encoding='utf-8', errors='replace').read() for x in logs[-3:])
        return bsp_ents(B.lump(open(bsps[-1], 'rb').read(), 0).decode('latin1', errors='replace'))

    def done(self):
        self.ed.stop()
        if not nmlib.FAILS:
            for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'bin', 'base'):
                shutil.rmtree(f'{self.W}/{d}', ignore_errors=True)
        nmlib.finish()


# -------------------------------------------------------------------- reading files

def blocks(text):
    out, i, n = [], 0, len(text)
    while i < n:
        m = re.compile(r'\s*([A-Za-z_]+)\s*\{').match(text, i)
        if not m:
            break
        depth, j = 0, m.end() - 1
        while j < n:
            if text[j] == '{':
                depth += 1
            elif text[j] == '}':
                depth -= 1
                if depth == 0:
                    break
            j += 1
        out.append((m.group(1), text[m.start():j + 1]))
        i = j + 1
    return out


def vmf_ents(text):
    """Entities of a VMF: {'kv': {key: value}, 'out': [(event, target, input, param, delay, times)], 'solids': n}."""
    out = []
    for name, b in blocks(text):
        if name not in ('entity', 'world'):
            continue
        body = b[b.index('{') + 1:b.rindex('}')]
        kv, rows, solids = {}, [], 0
        depth = 0
        section = None
        for line in body.splitlines():
            t = line.strip()
            if t == '{':
                depth += 1
                continue
            if t == '}':
                depth -= 1
                if depth == 0:
                    section = None
                continue
            if depth == 0 and re.fullmatch(r'[A-Za-z_]+', t):
                section = t
                if t == 'solid':
                    solids += 1
                continue
            m = re.fullmatch(r'"([^"]*)"\s+"([^"]*)"', t)
            if not m:
                continue
            if depth == 0:
                kv[m.group(1)] = m.group(2)
            elif depth == 1 and section == 'connections':
                rows.append(tuple([m.group(1)] + split_row(m.group(2))))
        out.append({'kv': kv, 'out': rows, 'solids': solids})
    return out


def split_row(v):
    sep = '\x1b' if '\x1b' in v else ','
    p = v.split(sep)
    return [p[0], p[1], sep.join(p[2:-2]), p[-2], p[-1]]


def bsp_ents(text):
    """Entities of a BSP entity lump: (kv, rows) with every output row kept (a key may repeat)."""
    out = []
    for b in re.findall(r'\{[^{}]*\}', text):
        kv, rows = {}, []
        for k, v in re.findall(r'"([^"]+)" "([^"]*)"', b):
            if k.startswith('On') and (',' in v or '\x1b' in v) and len(re.split('[,\x1b]', v)) >= 5:
                rows.append(tuple([k] + split_row(v)))
            else:
                kv[k] = v
        out.append({'kv': kv, 'out': rows})
    return out


def by_class(ents, cls):
    return [e for e in ents if e['kv'].get('classname', '').lower() == cls]


def names_ok(ents):
    """Every row aims at a name some entity carries; the editor's names are unique per thing unless shared on purpose."""
    names = {}
    for e in ents:
        n = e['kv'].get('targetname')
        if n:
            names.setdefault(n.lower(), []).append(e['kv'].get('classname'))
    dangling = [(e['kv'].get('classname'), r) for e in ents for r in e['out'] if not r[1].startswith('!') and r[1].lower() not in names]
    return names, dangling
