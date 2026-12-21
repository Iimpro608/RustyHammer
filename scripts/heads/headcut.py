"""Head-only cut: keep the part of the base mesh the default rig gives to the head, close the opening with a rounded cap.

Everything is decided on the base-mesh topology (vertex indices), so every head has the same vertex set and the
same cap; the cap is an affine function of the boundary, so every shape key (face shape, expressions) moves it too.
"""
import json, math, os

import bmesh
import bpy
import numpy as np

import bl_ext.user_default.mpfb as _mpfb
from bl_ext.user_default.mpfb.entities.clothes.mhclo import Mhclo
from bl_ext.user_default.mpfb.services.clothesservice import ClothesService

_WEIGHTS = os.path.join(os.path.dirname(_mpfb.__file__), "data", "rigs", "standard", "weights.default.json")
_BODY_BONES = ("neck", "spine", "clavicle", "shoulder", "upperarm", "breast", "pectoral", "pelvis", "root")

THRESHOLD = 0.5     # head share a face needs to stay
RINGS = 6           # cap rings between the rim and the centre
SMOOTH_DEPTH = 3    # edge rings above the rim that get relaxed
SMOOTH_ITERS = 10
TANGENT = 1.0       # how far the cap keeps going the way the skin went at the rim

_plan_cache = {}


def head_share(n):
    """Per base-mesh vertex: share of skin weight on head-side bones (head, jaw, eyes, tongue...)."""
    with open(_WEIGHTS, encoding="utf-8") as f:
        w = json.load(f)["weights"]
    tot = np.zeros(n)
    body = np.zeros(n)
    for bone, lst in w.items():
        if not lst:
            continue
        a = np.array(lst)
        idx = a[:, 0].astype(int)
        ok = idx < n
        np.add.at(tot, idx[ok], a[ok, 1])
        if bone.lower().startswith(_BODY_BONES):
            np.add.at(body, idx[ok], a[ok, 1])
    share = np.zeros(n)
    m = tot > 0
    share[m] = 1.0 - body[m] / tot[m]
    return share


def _faces(me):
    nl = np.empty(len(me.polygons), int)
    me.polygons.foreach_get("loop_total", nl)
    vs = np.empty(len(me.loops), int)
    me.polygons.foreach_get("vertices", vs)
    return np.split(vs, np.cumsum(nl)[:-1])


def plan(me, threshold=THRESHOLD):
    n = len(me.vertices)
    key = (n, len(me.polygons), threshold)
    if key in _plan_cache:
        return _plan_cache[key]
    hw = head_share(n)
    faces = _faces(me)
    co = np.empty(n * 3)
    me.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
    # the 'body' group marks real skin; everything else is helper geometry
    ob = next(o for o in bpy.data.objects if o.type == "MESH" and o.data == me)
    g = ob.vertex_groups["body"].index
    skin = np.zeros(n, bool)
    for v in me.vertices:
        for e in v.groups:
            if e.group == g:
                skin[v.index] = True
    keepf = np.array([skin[f].all() and hw[f].mean() >= threshold for f in faces])

    # largest face-connected piece only
    parent = np.arange(n)

    def find(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a
    for fi in np.nonzero(keepf)[0]:
        f = faces[fi]
        r0 = find(f[0])
        for v in f[1:]:
            r = find(v)
            if r != r0:
                parent[r] = r0
    roots = {}
    for fi in np.nonzero(keepf)[0]:
        r = find(faces[fi][0])
        roots[r] = roots.get(r, 0) + 1
    main = max(roots, key=roots.get)
    for fi in np.nonzero(keepf)[0]:
        if find(faces[fi][0]) != main:
            keepf[fi] = False

    # boundary edges, directed as they run in their kept face
    edges = {}
    for fi in np.nonzero(keepf)[0]:
        f = faces[fi]
        for a, b in zip(f, np.roll(f, -1)):
            k = (min(a, b), max(a, b))
            edges.setdefault(k, []).append((int(a), int(b)))
    nxt = {}
    for k, lst in edges.items():
        if len(lst) == 1:
            a, b = lst[0]
            nxt.setdefault(a, []).append(b)
    bad = [a for a, l in nxt.items() if len(l) != 1]
    loops = []
    seen = set()
    for s in nxt:
        if s in seen or len(nxt[s]) != 1:
            continue
        lp = [s]
        seen.add(s)
        cur = nxt[s][0]
        while cur != s and cur not in seen and len(nxt.get(cur, [])) == 1:
            lp.append(cur)
            seen.add(cur)
            cur = nxt[cur][0]
        loops.append(lp)
    loops.sort(key=lambda lp: co[lp, 2].mean())
    rim = loops[0]
    print("HEADCUT loops", [(len(lp), round(float(co[lp, 2].mean()), 3)) for lp in loops], "bad", len(bad))

    keepv = np.zeros(n, bool)
    for fi in np.nonzero(keepf)[0]:
        keepv[faces[fi]] = True
    nbr = [set() for _ in range(n)]
    for fi in np.nonzero(keepf)[0]:
        f = faces[fi]
        for a, b in zip(f, np.roll(f, -1)):
            nbr[a].add(int(b))
            nbr[b].add(int(a))
    rimset = set(rim)
    inner = [sorted(nbr[v] - rimset) for v in rim]
    # relax zone: rim + a couple of rings above it
    depth = {v: 0 for v in rim}
    front = list(rim)
    for d in range(1, SMOOTH_DEPTH + 1):
        nf = []
        for v in front:
            for u in nbr[v]:
                if u not in depth:
                    depth[u] = d
                    nf.append(u)
        front = nf
    p = {"keepf": keepf, "keepv": keepv, "rim": rim, "inner": inner, "hw": hw, "depth": depth, "nbr": nbr}
    # rim vertices relax along the rim only, so the outline stays a curve
    L = len(rim)
    p["rim_nb"] = {rim[i]: (rim[i - 1], rim[(i + 1) % L]) for i in range(L)}
    _plan_cache[key] = p
    return p


def _relax(co, p, old2new):
    """Linear smoothing of the rim and the rings above it (same operator for every shape key)."""
    depth = p["depth"]
    items = []
    for v, d in depth.items():
        if d >= SMOOTH_DEPTH:
            continue
        if d == 0:
            nb = p["rim_nb"][v]
        else:
            nb = sorted(p["nbr"][v])
        items.append((old2new[v], old2new[list(nb)]))
    for _ in range(SMOOTH_ITERS):
        new = co.copy()
        for v, nb in items:
            new[v] = co[v] + 0.5 * (co[nb].mean(0) - co[v])
        co = new
    return co


def cap_operator(B, P, K=None):
    """Linear map [ghost ring; rim] -> cap rings + centre: thin-plate (bi-Laplacian) fill of the opening.

    The ghost ring is the skin one edge above the rim, so the fill leaves the rim in the direction the skin was
    already going: no crease, and the bottom rounds off by itself. The weights come from the rim of this head
    laid flat on its best-fit plane and are reused for every shape key, so expressions move the cap linearly.
    """
    K = K or RINGS
    N = len(B)
    c = B.mean(0)
    _, _, vt = np.linalg.svd(B - c)
    u, v = vt[0], vt[1]
    b2 = np.stack([(B - c) @ u, (B - c) @ v], 1)
    rad = np.linalg.norm(b2, axis=1)[:, None]
    # ghost laid out radially outside the rim, as far as the real skin step (scaled by TANGENT)
    g2 = b2 * (1 + np.linalg.norm(B - P, axis=1)[:, None] / (rad * TANGENT))
    pts = [g2, b2] + [b2 * (1 - k / (K + 1)) for k in range(1, K + 1)] + [np.zeros((1, 2))]
    X = np.concatenate(pts)
    nring = K + 2
    nn = len(X)
    centre = nn - 1

    def idx(r, i):
        return r * N + i % N
    tris = []
    for r in range(nring - 1):
        for i in range(N):
            a, b, cc, d = idx(r, i), idx(r, i + 1), idx(r + 1, i + 1), idx(r + 1, i)
            tris += [(a, b, cc), (a, cc, d)]
    for i in range(N):
        tris.append((idx(nring - 1, i), idx(nring - 1, i + 1), centre))
    W = np.zeros((nn, nn))
    area = np.zeros(nn)
    for t in tris:
        for k in range(3):
            i, j, o = t[k], t[(k + 1) % 3], t[(k + 2) % 3]
            e1, e2 = X[i] - X[o], X[j] - X[o]
            cr = abs(e1[0] * e2[1] - e1[1] * e2[0])
            cot = (e1 @ e2) / max(cr, 1e-12)
            W[i, j] += 0.5 * cot
            W[j, i] += 0.5 * cot
        e1, e2 = X[t[1]] - X[t[0]], X[t[2]] - X[t[0]]
        area[list(t)] += abs(e1[0] * e2[1] - e1[1] * e2[0]) / 6
    L = W - np.diag(W.sum(1))
    rows = np.arange(N, nn)  # the ghost ring has no full neighbourhood
    Lr = L[rows]
    Q = Lr.T @ (Lr / area[rows, None])
    fixed = np.arange(0, 2 * N)
    unk = np.arange(2 * N, nn)
    return -np.linalg.solve(Q[np.ix_(unk, unk)], Q[np.ix_(unk, fixed)])


def _blur(a, same):
    """[1 2 1]/4 along the rim, not across UV seams."""
    prev_ok = np.roll(same, 1)
    prv = np.where(prev_ok[:, None], np.roll(a, 1, 0), a)
    nxt = np.where(same[:, None], np.roll(a, -1, 0), a)
    return (prv + 2 * a + nxt) / 4


def _key_arrays(ob):
    me = ob.data
    n = len(me.vertices)
    if not me.shape_keys:
        a = np.empty(n * 3)
        me.vertices.foreach_get("co", a)
        return [None], [a.reshape(-1, 3)]
    keys = list(me.shape_keys.key_blocks)
    arrs = []
    for k in keys:
        a = np.empty(n * 3)
        k.data.foreach_get("co", a)
        arrs.append(a.reshape(-1, 3))
    return keys, arrs


def cut_children(bm, p, threshold=THRESHOLD):
    hw = p["hw"]
    for ch in [o for o in bpy.data.objects if o.parent == bm and o.type == "MESH"]:
        path = ClothesService.find_clothes_absolute_path(ch)
        if not path:
            continue
        m = Mhclo()
        m.load(path)
        n = len(ch.data.vertices)
        keep = np.ones(n, bool)
        for vi, mp in m.verts.items():
            if vi < n:
                keep[vi] = float(np.dot(hw[list(mp["verts"])], mp["weights"])) >= threshold
        if keep.all():
            continue
        b = bmesh.new()
        b.from_mesh(ch.data)
        b.verts.ensure_lookup_table()
        bmesh.ops.delete(b, geom=[b.verts[i] for i in np.nonzero(~keep)[0]], context="VERTS")
        b.to_mesh(ch.data)
        b.free()
        ch.data.update()


def cut_head(bm, threshold=THRESHOLD):
    me = bm.data
    p = plan(me, threshold)
    cut_children(bm, p, threshold)
    n0 = len(me.vertices)
    keepf, keepv, rim, inner = p["keepf"], p["keepv"], p["rim"], p["inner"]
    old2new = np.cumsum(keepv) - 1
    N = len(rim)

    b = bmesh.new()
    b.from_mesh(me)
    b.faces.ensure_lookup_table()
    b.verts.ensure_lookup_table()
    bmesh.ops.delete(b, geom=[b.faces[i] for i in np.nonzero(~keepf)[0]], context="FACES_ONLY")
    bmesh.ops.delete(b, geom=[b.verts[i] for i in np.nonzero(~keepv)[0]], context="VERTS")
    # reload: new verts would otherwise reuse the freed slots and land between the old ones in vertex order
    b.to_mesh(me)
    b.free()
    b = bmesh.new()
    b.from_mesh(me)
    b.verts.ensure_lookup_table()
    uvl = b.loops.layers.uv.active
    rv = [b.verts[old2new[v]] for v in rim]
    # rim UVs and material, taken from the kept face along each rim edge
    uva, uvb, mats = [], [], []
    for i in range(N):
        a, c = rv[i], rv[(i + 1) % N]
        e = next(e for e in a.link_edges if e.other_vert(a) is c)
        f = e.link_faces[0]
        la = next(l for l in f.loops if l.vert is a)
        lb = next(l for l in f.loops if l.vert is c)
        if len(f.loops) == 4:
            # sample one row above the rim: the rim itself lies on the edge of a UV island
            if la.link_loop_next is lb:
                la, lb = la.link_loop_prev, lb.link_loop_next
            else:
                la, lb = la.link_loop_next, lb.link_loop_prev
        uva.append(la[uvl].uv.copy() if uvl else None)
        uvb.append(lb[uvl].uv.copy() if uvl else None)
        mats.append(f.material_index)
    rings = [rv]
    for k in range(RINGS):
        rings.append([b.verts.new(rv[i].co) for i in range(N)])
    centre = b.verts.new(rv[0].co)
    newf = []
    for k in range(RINGS):
        r0, r1 = rings[k], rings[k + 1]
        for i in range(N):
            j = (i + 1) % N
            newf.append((b.faces.new((r0[j], r0[i], r1[i], r1[j])), i, ((k, 1), (k, 0), (k + 1, 0), (k + 1, 1))))
    for i in range(N):
        j = (i + 1) % N
        newf.append((b.faces.new((rings[-1][j], rings[-1][i], centre)), i, ((RINGS, 1), (RINGS, 0), (RINGS + 1, 2))))
    if uvl:
        ua = np.array([u[:] for u in uva])
        ub = np.array([u[:] for u in uvb])
        # Each cap column repeats the skin just above its rim edge; deeper rings blur the UVs along the rim,
        # within one UV island only, so the stretched skin shows no radial streaks.
        same = np.linalg.norm(ub - np.roll(ua, -1, 0), axis=1) < 0.04   # rim edges i and i+1 in one island
        levels = [(ua, ub)]
        for k in range(1, RINGS + 2):
            pa, pb = levels[-1]
            for _ in range(4):
                pa, pb = _blur(pa, same), _blur(pb, same)
            levels.append((pa, pb))
    for f, i, corners in newf:
        f.smooth = True
        f.material_index = mats[i]
        if uvl:
            for l, (lev, sd) in zip(f.loops, corners):
                pa, pb = levels[lev]
                l[uvl].uv = (pa[i], pb[i], (pa[i] + pb[i]) / 2)[sd]
    b.to_mesh(me)
    b.free()

    nkeep = int(keepv.sum())
    rim_new = old2new[rim]
    # Ghost ring: the skin row just above the rim, averaged over three rim neighbours, because staircase
    # corners of the rim have no inner neighbour of their own.
    inner3 = [old2new[sorted(set(inner[i - 1]) | set(inner[i]) | set(inner[(i + 1) % N]))] for i in range(N)]
    keys, arrs = _key_arrays(bm)

    def ghost(co, B):
        Bm = (np.roll(B, 1, 0) + B + np.roll(B, -1, 0)) / 3
        return np.array([co[x].mean(0) for x in inner3]) - Bm + B

    op = []

    def build(co):
        co = co.copy()
        co[:nkeep] = _relax(co[:nkeep], p, old2new)
        B = co[rim_new]
        P = ghost(co, B)
        if not op:
            op.append(cap_operator(B, P))
        co[nkeep:] = op[0] @ np.concatenate([P, B])
        return co

    outs = [build(a) for a in arrs]
    nb = outs[0]
    if os.environ.get("HEADCUT_DEBUG"):
        B = nb[rim_new]
        P = ghost(nb, B)
        R1 = nb[nkeep:nkeep + N]
        t0 = (B - P) / np.linalg.norm(B - P, axis=1)[:, None]
        t1 = (R1 - B) / np.linalg.norm(R1 - B, axis=1)[:, None]
        ang = np.degrees(np.arccos(np.clip((t0 * t1).sum(1), -1, 1)))
        print("DBG |B-P|", np.round(np.linalg.norm(B - P, axis=1), 4).tolist())
        print("DBG |R1-B|", np.round(np.linalg.norm(R1 - B, axis=1), 4).tolist())
        print("DBG angle", np.round(ang).astype(int).tolist())
        print("DBG ninner", [len(x) for x in inner])
        cen = B.mean(0)
        for col in (0, 12, 24, 36):
            pts = [P[col], B[col]] + [nb[nkeep + k * N + col] for k in range(RINGS)] + [nb[-1]]
            print("DBG col", col, [(round(float(np.linalg.norm((q - cen)[:2])), 4), round(float((q - cen)[2]), 4)) for q in pts])
        me.vertices.foreach_set("co", nb.ravel())
        bb = bmesh.new()
        bb.from_mesh(me)
        rs = set(rim_new.tolist())
        res = []
        for e in bb.edges:
            if len(e.link_faces) == 2:
                ids = [v.index for v in e.verts]
                zone = "cap" if min(ids) >= nkeep else ("rim" if any(i in rs for i in ids) or max(ids) >= nkeep else "head")
                res.append((math.degrees(e.calc_face_angle()), zone, ids))
            elif len(e.link_faces) != 2:
                res.append((999, "open", [v.index for v in e.verts]))
        res.sort(reverse=True)
        for z in ("cap", "rim", "head", "open"):
            print("DBG top", z, [(round(a), i) for a, zz, i in res if zz == z][:6])
        nflip = 0
        for f in bb.faces:
            if f.verts[0].index >= nkeep - 0 and all(v.index >= nkeep or v.index in rs for v in f.verts):
                c = f.calc_center_median()
                ctr = nb[:nkeep].mean(0)
                if np.dot(np.array(f.normal), np.array(c) - ctr) < 0:
                    nflip += 1
        print("DBG cap faces pointing inward", nflip)
        bb.free()
    if keys[0] is None:
        me.vertices.foreach_set("co", nb.ravel())
    else:
        for k, a in zip(keys, outs):
            k.data.foreach_set("co", a.ravel())
        me.vertices.foreach_set("co", nb.ravel())
    me.update()
    for m in list(bm.modifiers):
        if m.type == "MASK":
            bm.modifiers.remove(m)
    return {"rim": N, "verts": len(me.vertices), "cap_faces": len(newf)}
